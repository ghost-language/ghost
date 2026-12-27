//! Web sockets (RFC 6455), as either side has them.
//!
//! One thread reads what comes and answers what only the protocol asks. Another writes what the
//! program sends, and asks now and then whether anybody is still there.

use super::flow::{Flow, Found, Want};
use super::message::{Headers, has, values};
use super::wire::Wire;
use crate::library::base64;
use crate::machine::wait::Ticket;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, BufRead, Read, Write};
use std::net::Shutdown;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// How often to look whether the server has closed.
const LOOK: Duration = Duration::from_secs(1);
/// How often to ask whether the other side is there. What stands in between would think that
/// a connection without a word is over.
const QUIET: Duration = Duration::from_secs(15);
/// How long it may say nothing at all, though it was asked.
const LOST: Duration = Duration::from_secs(40);
/// How long it may leave a message unread.
const PATIENCE: Duration = Duration::from_secs(30);
/// How long it may take to say goodbye as well.
const GOODBYE: Duration = Duration::from_secs(5);
/// The most bytes a reason can have.
pub(super) const MOST_REASON: usize = 123;

// What a connection has ended with (§7.4).
pub(super) const NORMAL: u16 = 1000;
/// Whoever ends it goes away, such as a server that stops.
const AWAY: u16 = 1001;
const WRONG: u16 = 1002;
const UNSAID: u16 = 1005;
/// It has ended without a word.
const BROKEN: u16 = 1006;
const NOT_TEXT: u16 = 1007;
const TOO_LONG: u16 = 1009;

const REST: u8 = 0;
const TEXT: u8 = 1;
const BYTES: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Something that is sent as a whole.
#[derive(Debug, PartialEq)]
pub(super) struct Message {
    pub is_text: bool,
    pub bytes: Vec<u8>,
}

/// How a connection has ended, if it has.
#[derive(Default)]
struct Ending {
    state: Mutex<End>,
}

#[derive(Default)]
struct End {
    /// The status and the reason. Whoever was first to end it says which.
    why: Option<(u16, String)>,
    /// Whether both sides know.
    is_over: bool,
    waiting: Vec<Ticket>,
}

impl Ending {
    fn begin(&self, status: u16, reason: &str) {
        lock(&self.state).why.get_or_insert_with(|| (status, reason.to_owned()));
    }

    fn finish(&self) {
        let mut state = lock(&self.state);
        state.is_over = true;
        state.why.get_or_insert_with(|| (BROKEN, String::new()));
        state.waiting.drain(..).for_each(|ticket| ticket.answer(true));
    }

    fn is_begun(&self) -> bool {
        lock(&self.state).why.is_some()
    }
}

/// What the program has of a connection.
pub(super) struct Line {
    inbox: Arc<Flow>,
    ending: Arc<Ending>,
    outbox: Sender<Order>,
}

/// What is to be written.
enum Order {
    Message(Message, Ticket),
    Close(u16, String),
}

/// The other end of a [`Line`], for the threads.
pub(super) struct Talk {
    inbox: Arc<Flow>,
    ending: Arc<Ending>,
    orders: Receiver<Order>,
}

impl Line {
    pub fn new() -> (Line, Talk) {
        let (sender, orders) = channel();
        let (inbox, ending) = <(Arc<Flow>, Arc<Ending>)>::default();
        let talk = Talk { inbox: inbox.clone(), ending: ending.clone(), orders };
        (Line { inbox, ending, outbox: sender }, talk)
    }

    /// The status and the reason with which it has ended.
    pub fn why(&self) -> Option<(u16, String)> {
        lock(&self.ending.state).why.clone()
    }

    pub fn is_open(&self) -> bool {
        !self.ending.is_begun()
    }

    /// Sends a message. The ticket gets whether it is on its way.
    pub fn send(&self, message: Message, ticket: Ticket) {
        // If nobody writes any more the ticket comes back, and says so.
        let _ = self.outbox.send(Order::Message(message, ticket));
    }

    /// The next message, if it is there already.
    pub fn take(&self) -> Option<Found> {
        self.inbox.take(Want::Message)
    }

    pub fn wait(&self, ticket: Ticket) {
        self.inbox.wait(Want::Message, ticket);
    }

    /// Says goodbye. Nothing that is still to come is wanted.
    pub fn close(&self, status: u16, reason: &str) {
        if !self.is_open() {
            return;
        }
        self.ending.begin(status, reason);
        self.inbox.leave();
        let _ = self.outbox.send(Order::Close(status, reason.into()));
    }

    /// Answers a ticket once it is over on both sides.
    pub fn until_over(&self, ticket: Ticket) {
        let mut state = lock(&self.ending.state);
        if state.is_over { ticket.answer(true) } else { state.waiting.push(ticket) }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.close(AWAY, "");
    }
}

impl Message {
    /// As it stands in a flow: what it is, how long, and then itself.
    pub fn packed(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.bytes.len() + 5);
        out.push(self.is_text.into());
        out.extend_from_slice(&(self.bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.bytes);
        out
    }

    /// The first of some bytes, if all of it is there, and how much of them it is.
    pub fn first(bytes: &[u8]) -> Option<(Message, usize)> {
        let (&[is_text, ref length @ ..], rest) = bytes.split_first_chunk::<5>()?;
        let length = u32::from_le_bytes(*length) as usize;
        let bytes = rest.get(..length)?.to_vec();
        Some((Message { is_text: is_text != 0, bytes }, length + 5))
    }
}

/// How a side behaves.
pub(super) struct Side {
    /// Whether it is that of the server, as only clients make unreadable what they send.
    pub is_server: bool,
    /// The most bytes a message may have.
    pub most: usize,
    /// Whether the server takes no more requests.
    pub closing: Option<Arc<AtomicBool>>,
}

/// Talks until it is over.
pub(super) fn run(reader: &mut impl BufRead, wire: Wire, talk: Talk, side: Side) {
    let Talk { inbox, ending, orders } = talk;
    let _ = wire.socket().set_read_timeout(Some(LOST));
    let _ = wire.socket().set_write_timeout(Some(PATIENCE));
    let socket = wire.socket().try_clone();
    let mouth = Mouth { wire, masks: !side.is_server, is_done: false };
    let mouth = Arc::new(Mutex::new(mouth));
    let (done, over) = channel::<()>();
    let speaking = {
        let (mouth, ending) = (mouth.clone(), ending.clone());
        move || {
            speak(&mouth, orders, &ending, side.closing.as_deref());
            // Nobody waits for ever for an answer to a goodbye.
            let _ = over.recv_timeout(GOODBYE);
            if let Ok(socket) = socket {
                let _ = socket.shutdown(Shutdown::Both);
            }
        }
    };
    if thread::Builder::new().spawn(speaking).is_ok() {
        let (status, reason, is_whole) = hear(reader, &mouth, &inbox, side.is_server, side.most);
        ending.begin(status, &reason);
        lock(&mouth).close(status, &reason);
        if !is_whole {
            // Hanging up on what it still sends would lose it the reason.
            let _ = lock(&mouth).wire.finish();
            let _ = io::copy(reader, &mut io::sink());
        }
        // The other thread has it too, and only looks now and then.
        let mut mouth = lock(&mouth);
        let _ = mouth.wire.finish();
        let _ = mouth.wire.socket().shutdown(Shutdown::Both);
    }
    inbox.end(None);
    ending.finish();
    drop(done);
}

/// Writes what the program sends, until one side ends it.
fn speak(
    mouth: &Mutex<Mouth>,
    orders: Receiver<Order>,
    ending: &Ending,
    closing: Option<&AtomicBool>,
) {
    let mut last = Instant::now();
    let (status, reason) = loop {
        match orders.recv_timeout(LOOK) {
            Ok(Order::Message(message, ticket)) => {
                let kind = if message.is_text { TEXT } else { BYTES };
                let is_sent = lock(mouth).say(kind, message.bytes).is_ok();
                ticket.answer(is_sent);
                if !is_sent {
                    return;
                }
            }
            Ok(Order::Close(status, reason)) => break (status, reason),
            Err(RecvTimeoutError::Disconnected) => break (AWAY, String::new()),
            Err(RecvTimeoutError::Timeout) => {}
        }
        if ending.is_begun() && lock(mouth).is_done {
            return;
        }
        if closing.is_some_and(|closing| closing.load(Ordering::Relaxed)) {
            break (AWAY, String::new());
        }
        if last.elapsed() >= QUIET {
            last = Instant::now();
            if lock(mouth).say(PING, Vec::new()).is_err() {
                return;
            }
        }
    };
    ending.begin(status, &reason);
    lock(mouth).close(status, &reason);
}

/// Hands on what comes, until one side ends it. It answers the status and the reason, and
/// whether the other side has nothing more to say.
fn hear(
    reader: &mut impl BufRead,
    mouth: &Mutex<Mouth>,
    inbox: &Flow,
    is_server: bool,
    most: usize,
) -> (u16, String, bool) {
    // The beginning of a message whose end is still to come.
    let mut begun: Option<Message> = None;
    loop {
        let had = begun.as_ref().map_or(0, |begun| begun.bytes.len());
        let frame = match read_frame(reader, is_server, most - had) {
            Ok(frame) => frame,
            Err(Trouble::Lost) => return (BROKEN, String::new(), true),
            Err(Trouble::Wrong(status, why)) => return (status, why.into(), false),
        };
        match (frame.kind, &mut begun) {
            (CLOSE, _) => {
                return match read_close(&frame.bytes) {
                    Ok((status, reason)) => (status, reason, true),
                    Err((status, why)) => (status, why.into(), false),
                };
            }
            // If it can't be answered, the thread that writes finds out as well.
            (PING, _) => drop(lock(mouth).say(PONG, frame.bytes)),
            (PONG, _) => {}
            (TEXT | BYTES, None) => {
                begun = Some(Message { is_text: frame.kind == TEXT, bytes: frame.bytes });
            }
            (REST, Some(begun)) => begun.bytes.extend_from_slice(&frame.bytes),
            _ => return (WRONG, "a part of a message is out of place".into(), false),
        }
        if frame.kind >= CLOSE || !frame.is_last {
            continue;
        }
        let Some(message) = begun.take() else { continue };
        if message.is_text && std::str::from_utf8(&message.bytes).is_err() {
            return (NOT_TEXT, "a text is not UTF-8".into(), false);
        }
        // Whoever has said goodbye wants nothing more, but the answer to that is still to come.
        inbox.push(&message.packed());
    }
}

/// What writes, one after another.
struct Mouth {
    wire: Wire,
    masks: bool,
    /// Whether it has said goodbye.
    is_done: bool,
}

impl Mouth {
    fn say(&mut self, kind: u8, bytes: Vec<u8>) -> io::Result<()> {
        if self.is_done {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let mask = self.masks.then(|| (random() as u32).to_le_bytes());
        let sent = self.wire.write_all(&frame(kind, &bytes, mask));
        // Half of one can't be followed by anything.
        self.is_done |= sent.is_err();
        sent
    }

    fn close(&mut self, status: u16, reason: &str) {
        let bytes = match status {
            UNSAID | BROKEN => Vec::new(),
            _ => [&status.to_be_bytes()[..], reason.as_bytes()].concat(),
        };
        if status != BROKEN {
            let _ = self.say(CLOSE, bytes);
        }
        self.is_done = true;
    }
}

/// A number that nobody else can guess.
fn random() -> u64 {
    RandomState::new().build_hasher().finish()
}

/// A whole message as it is sent.
fn frame(kind: u8, bytes: &[u8], mask: Option<[u8; 4]>) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 14);
    out.push(0x80 | kind);
    let masked = if mask.is_some() { 0x80 } else { 0 };
    match bytes.len() {
        length @ 0..=125 => out.push(masked | length as u8),
        length @ 126..=0xffff => {
            out.push(masked | 126);
            out.extend_from_slice(&(length as u16).to_be_bytes());
        }
        length => {
            out.push(masked | 127);
            out.extend_from_slice(&(length as u64).to_be_bytes());
        }
    }
    let start = out.len() + if mask.is_some() { 4 } else { 0 };
    out.extend(mask.iter().flatten());
    out.extend_from_slice(bytes);
    if let Some(mask) = mask {
        apply(mask, &mut out[start..]);
    }
    out
}

/// Makes bytes unreadable for what stands in between, or readable again.
fn apply(mask: [u8; 4], bytes: &mut [u8]) {
    let (words, rest) = bytes.as_chunks_mut::<4>();
    let whole = u32::from_ne_bytes(mask);
    for word in words {
        *word = (u32::from_ne_bytes(*word) ^ whole).to_ne_bytes();
    }
    for (byte, mask) in rest.iter_mut().zip(mask) {
        *byte ^= mask;
    }
}

/// Why no more can be read.
#[derive(Debug, PartialEq)]
enum Trouble {
    Lost,
    /// The other side has not kept to the rules: the status, and which.
    Wrong(u16, &'static str),
}

impl From<io::Error> for Trouble {
    fn from(_: io::Error) -> Trouble {
        Trouble::Lost
    }
}

/// A message, or a part of one.
#[derive(Debug, PartialEq)]
struct Frame {
    kind: u8,
    is_last: bool,
    bytes: Vec<u8>,
}

/// Reads one. `is_server` says that it comes from a client, and `most` how long it may be.
fn read_frame(reader: &mut impl BufRead, is_server: bool, most: usize) -> Result<Frame, Trouble> {
    let mut start = [0; 2];
    reader.read_exact(&mut start)?;
    let [first, second] = start;
    let (kind, is_last, is_masked) = (first & 15, first >= 0x80, second >= 0x80);
    if first & 0x70 != 0 || !matches!(kind, REST..=BYTES | CLOSE..=PONG) {
        return Err(Trouble::Wrong(WRONG, "that kind of message was not agreed on"));
    }
    if is_masked != is_server {
        return Err(Trouble::Wrong(WRONG, "only what a client sends is masked"));
    }
    let length = match second & 127 {
        126 => {
            let mut length = [0; 2];
            reader.read_exact(&mut length)?;
            u16::from_be_bytes(length).into()
        }
        127 => {
            let mut length = [0; 8];
            reader.read_exact(&mut length)?;
            u64::from_be_bytes(length)
        }
        length => length.into(),
    };
    if kind >= CLOSE && (length > 125 || !is_last) {
        return Err(Trouble::Wrong(WRONG, "that has to be short and in one part"));
    }
    if kind < CLOSE && length > most as u64 {
        return Err(Trouble::Wrong(TOO_LONG, "the message is too long"));
    }
    let mut mask = [0; 4];
    if is_masked {
        reader.read_exact(&mut mask)?;
    }
    // It says how long it is, and takes no memory for that before it has come.
    let mut bytes = Vec::new();
    reader.take(length).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != length {
        return Err(Trouble::Lost);
    }
    if is_masked {
        apply(mask, &mut bytes);
    }
    Ok(Frame { kind, is_last, bytes })
}

/// The status and the reason in a goodbye.
fn read_close(bytes: &[u8]) -> Result<(u16, String), (u16, &'static str)> {
    let (status, reason) = match bytes {
        [] => return Ok((UNSAID, String::new())),
        [_] => return Err((WRONG, "that is no status")),
        [first, second, reason @ ..] => (u16::from_be_bytes([*first, *second]), reason),
    };
    if !matches!(status, 1000..=1003 | 1007..=1014 | 3000..=4999) {
        return Err((WRONG, "that is no status"));
    }
    let reason = std::str::from_utf8(reason).map_err(|_| (NOT_TEXT, "a reason is not UTF-8"))?;
    Ok((status, reason.to_owned()))
}

// Agreeing on it (§4)

/// A key for a request, which only has to be new each time.
pub(super) fn key() -> String {
    let bytes = [random().to_le_bytes(), random().to_le_bytes()].concat();
    base64::usual(&bytes)
}

/// What a server says to a key, so that the client sees that it knows what this is about.
pub(super) fn answer_to(key: &str) -> String {
    let all = format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64::usual(&sha1(all.as_bytes()))
}

/// What speaks against a request for a socket, if anything does.
pub(super) fn refusal(headers: &Headers) -> Option<(u16, &'static str)> {
    if !has(headers, "upgrade", "websocket") || !has(headers, "connection", "upgrade") {
        return Some((426, "This address is for web sockets"));
    }
    if values(headers, "sec-websocket-version").next() != Some("13") {
        return Some((426, "Only version 13 of web sockets is known"));
    }
    let is_key = |key: &str| key.len() == 24 && key.ends_with("==");
    if !values(headers, "sec-websocket-key").next().is_some_and(is_key) {
        return Some((400, "The key of the web socket is damaged"));
    }
    None
}

/// Whether a page may talk to this server: one that is from here itself, or from one of `others`.
/// A browser says where a page is from, and sends the cookies of whoever sees it wherever that
/// asks, so nobody else can tell. What is no browser says nothing.
pub(super) fn is_welcome(headers: &Headers, others: &[String]) -> bool {
    let Some(origin) = values(headers, "origin").next() else { return true };
    let host = values(headers, "host").next().unwrap_or_default();
    let is_here = origin.split_once("://").is_some_and(|(scheme, from)| {
        let usual = if scheme == "https" { ":443" } else { ":80" };
        let plain = |host: &str| host.strip_suffix(usual).unwrap_or(host).to_ascii_lowercase();
        plain(from) == plain(host)
    });
    is_here || others.iter().any(|other| other == "*" || other.eq_ignore_ascii_case(origin))
}

/// The first of what a client offers to talk that is known here.
pub(super) fn protocol(headers: &Headers, known: &[String]) -> Option<String> {
    let offered = values(headers, "sec-websocket-protocol").flat_map(|value| value.split(','));
    offered
        .map(str::trim)
        .find(|offered| known.iter().any(|known| known == offered))
        .map(Into::into)
}

/// The sum that the protocol is made with (RFC 3174). It is no use for keeping secrets.
fn sha1(bytes: &[u8]) -> [u8; 20] {
    let mut state = [0x67452301_u32, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    let mut all = bytes.to_vec();
    all.push(0x80);
    all.resize(all.len().next_multiple_of(64), 0);
    if all.len() - bytes.len() < 9 {
        all.resize(all.len() + 64, 0);
    }
    let end = all.len() - 8;
    all[end..].copy_from_slice(&(bytes.len() as u64 * 8).to_be_bytes());
    for block in all.as_chunks::<64>().0 {
        let mut words = [0; 80];
        for (word, bytes) in words.iter_mut().zip(block.as_chunks().0) {
            *word = u32::from_be_bytes(*bytes);
        }
        for at in 16..80 {
            words[at] =
                (words[at - 3] ^ words[at - 8] ^ words[at - 14] ^ words[at - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (at, word) in words.into_iter().enumerate() {
            let (mix, constant) = match at / 20 {
                0 => (b & c | !b & d, 0x5a827999),
                1 => (b ^ c ^ d, 0x6ed9eba1),
                2 => (b & c | b & d | c & d, 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6_u32),
            };
            let next = [mix, e, constant, word];
            let next = next.into_iter().fold(a.rotate_left(5), u32::wrapping_add);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (part, more) in state.iter_mut().zip([a, b, c, d, e]) {
            *part = part.wrapping_add(more);
        }
    }
    let mut out = [0; 20];
    for (bytes, part) in out.as_chunks_mut().0.iter_mut().zip(state) {
        *bytes = part.to_be_bytes();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::message::tests::damage;
    use super::*;

    fn read(bytes: &[u8]) -> Result<Frame, Trouble> {
        read_frame(&mut &*bytes, true, 100_000)
    }

    #[test]
    fn what_is_written_can_be_read() {
        for length in [0, 1, 125, 126, 127, 65_535, 65_536, 99_999] {
            let bytes: Vec<u8> = (0..length).map(|byte| byte as u8).collect();
            let frame = frame(BYTES, &bytes, Some([1, 2, 3, 250]));
            assert_eq!(read(&frame), Ok(Frame { kind: BYTES, is_last: true, bytes }), "{length}");
        }
    }

    #[test]
    fn whoever_breaks_the_rules_is_told() {
        let status = |bytes: &[u8]| match read(bytes) {
            Err(Trouble::Wrong(status, _)) => status,
            Err(Trouble::Lost) => 0,
            Ok(_) => 1,
        };
        assert_eq!(status(b"\x81\x81abcd!"), 1);
        assert_eq!(status(b"\x81\x82abcd!"), 0, "it ends too early");
        assert_eq!(status(b"\x81\x01!"), WRONG, "it is not masked");
        assert_eq!(status(b"\xc1\x81abcd!"), WRONG, "it is packed");
        assert_eq!(status(b"\x83\x81abcd!"), WRONG, "there is no such kind");
        assert_eq!(status(b"\x09\x81abcd!"), WRONG, "a ping is in one part");
        assert_eq!(status(b"\x89\xfe\x01\x00"), WRONG, "a ping is short");
        assert_eq!(status(b"\x82\xff\xff\xff\xff\xff\xff\xff\xff\xff"), TOO_LONG);
    }

    #[test]
    fn a_goodbye_says_why() {
        assert_eq!(read_close(b""), Ok((UNSAID, String::new())));
        assert_eq!(read_close(b"\x03\xe8bye"), Ok((NORMAL, "bye".into())));
        assert_eq!(read_close(b"\x0f\xa0"), Ok((4000, String::new())));
        for (wrong, status) in [
            (&b"\x03"[..], WRONG),
            (b"\x03\xed", WRONG),
            (b"\x00\x00", WRONG),
            (b"\x13\x88", WRONG),
            (b"\x03\xe8\xff", NOT_TEXT),
        ] {
            assert_eq!(read_close(wrong).map_err(|it| it.0), Err(status), "{wrong:?}");
        }
    }

    #[test]
    fn damaged_messages_do_no_harm() {
        let mut bytes = frame(TEXT, "tower, tower, tower".as_bytes(), Some([7, 8, 9, 10]));
        bytes.extend(frame(PING, b"?", Some([1, 1, 1, 1])));
        bytes.extend(frame(CLOSE, b"\x03\xe8bye", Some([1, 1, 1, 1])));
        damage(&bytes, |mut bytes| {
            while let Ok(frame) = read_frame(&mut bytes, true, 1000) {
                assert!(frame.bytes.len() <= 1000);
                let _ = read_close(&frame.bytes);
            }
        });
    }

    #[test]
    fn a_key_gets_its_answer() {
        // The example of the RFC, §1.3.
        assert_eq!(answer_to("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        assert_ne!(key(), key());
        let hex = |bytes: &[u8]| sha1(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
        let sum: String = hex(b"");
        assert_eq!(sum, "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        // The end of a block is where it could go wrong.
        for (length, want) in [
            (55, "c1c8bbdc22796e28c0e15163d20899b65621d65a"),
            (56, "c2db330f6083854c99d4b5bfb6e8f29f201be699"),
            (64, "0098ba824b5c16427bd7a1122a5a442a25ec644d"),
        ] {
            let sum: String = hex(&vec![b'a'; length]);
            assert_eq!(sum, want, "{length}");
        }
    }

    #[test]
    fn only_pages_from_here_are_welcome() {
        for (origin, host, want) in [
            ("https://ghostlang.org", "ghostlang.org", true),
            ("https://ghostlang.org", "Ghostlang.org:443", true),
            ("http://localhost:3000", "localhost:3000", true),
            ("http://localhost:3000", "localhost:3001", false),
            ("https://evil.example", "ghostlang.org", false),
            ("null", "ghostlang.org", false),
            ("https://friend.example", "ghostlang.org", true),
        ] {
            let headers = vec![("origin".into(), origin.into()), ("host".into(), host.into())];
            let friends = ["https://friend.example".to_owned()];
            assert_eq!(is_welcome(&headers, &friends), want, "{origin} at {host}");
        }
        assert!(is_welcome(&vec![("host".into(), "ghostlang.org".into())], &[]));
    }
}
