//! The part of the server that knows nothing of the program.
//!
//! Each connection has a thread that only reads requests and writes answers. The program
//! runs on the machine's own thread and on no other, one function after another. While one
//! waits for a promise the others go on.

use super::certificate::Certificate;
use super::files::{self, Found};
use super::gzip::Packer;
use super::message::{
    self, BAD, Headers, MAX_HEAD, Trouble, has, is_token, read_headers, read_line, read_pieces,
    title, values,
};
use super::socket::{self, Side, Talk};
use super::wire::Wire;
use crate::date::{Civil, Date};
use crate::machine::wait::{Arrival, Ticket};
use std::fmt::Write as _;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How long an acceptor rests that can do nothing.
const NAP: Duration = Duration::from_millis(20);
/// The same while others have to end first. More than a moment, and those who wait at the door
/// are turned away by the system.
const MOMENT: Duration = Duration::from_millis(1);
/// How often to look whether whoever gets an answer in pieces is still there.
const LOOK: Duration = Duration::from_secs(1);
/// How long an idle connection may take to notice that the server has stopped.
const IDLE: Duration = Duration::from_millis(250);
/// How long a client may leave a request unfinished, or an answer unread.
const PATIENCE: Duration = Duration::from_secs(30);
/// How many connections are served at once. Others wait their turn.
const MAX_CONNECTIONS: usize = 512;
/// How many more there may be whose answers come in pieces, and which mostly do nothing.
const MAX_STREAMS: usize = 4096;
/// How long an answer has to be before packing it is worth anything, and up to where a file is
/// packed, as all of it is in memory for that.
const WORTH: u64 = 1024;
const MOST_PACKED: u64 = 8 << 20;
/// How long nothing may happen on one that sends events. What stands in between would think that
/// it is over.
const QUIET: Duration = Duration::from_secs(15);

/// What somebody gets who doesn't ask for `https` where that is spoken.
const NOT_SECRET: &[u8] = b"HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain\r\n\
    Content-Length: 43\r\nConnection: close\r\n\r\nThis server wants to be asked for https://\n";

/// A request, and where its answer goes.
pub(crate) struct Job {
    pub(super) request: Request,
    pub(super) reply: Reply,
}

/// Where the answer to a request goes.
pub(super) struct Reply {
    pub to: SyncSender<Answer>,
    /// Whether the server takes no more requests.
    pub closing: Arc<AtomicBool>,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Request {
    pub method: String,
    /// The path and the query, as they were sent.
    pub target: String,
    pub host: String,
    pub is_secure: bool,
    pub headers: Headers,
    pub body: Vec<u8>,
    /// Who asks.
    pub ip: String,
    /// The second half of the version, which begins with 1.
    minor: u8,
    /// Whether another may come on this connection.
    stays: bool,
}

pub(super) struct Answer {
    pub status: u16,
    pub headers: Headers,
    pub body: Body,
}

pub(super) enum Body {
    Bytes(Vec<u8>),
    File(PathBuf),
    /// Nothing, as both sides go on with messages after it.
    Talk(Talk),
    /// One that is made while it is sent.
    Pieces(Pieces),
    /// One that is not sent, as only its headers were asked for.
    Unsaid,
}

/// Where the pieces of an answer come from.
pub(super) struct Pieces {
    pub pieces: Receiver<Piece>,
    /// Told `true` if the client leaves before the end.
    pub left: Ticket,
    /// Whether these are events, which have no end of their own.
    pub are_events: bool,
}

pub(super) enum Piece {
    /// The ticket is told `true` once it is on its way.
    Bytes(Vec<u8>, Ticket),
    /// There are no more. If the sender is gone without this, something went wrong.
    End,
}

impl Answer {
    /// The answer to something that is not a request.
    fn refusal(status: u16) -> Answer {
        let text = format!("{status} {}\n", title(status));
        let kind = ("content-type".into(), "text/plain; charset=utf-8".into());
        Answer { status, headers: vec![kind], body: Body::Bytes(text.into_bytes()) }
    }
}

/// What has to be known of a request to write its answer.
#[derive(Default)]
struct Asked {
    method: String,
    minor: u8,
    stays: bool,
    headers: Headers,
    /// Whether it can unpack an answer.
    unpacks: bool,
}

impl Answer {
    /// Writes it as one, so that no part has to wait for another. It answers whether another
    /// request may follow.
    fn write(
        mut self,
        asked: &Asked,
        stays: bool,
        out: &mut Wire,
        seat: &Seat,
    ) -> io::Result<bool> {
        let mut found = None;
        let mut bytes = Vec::new();
        let mut pieces = None;
        let mut is_unsaid = false;
        let can_pack = seat.server.packs && self.can_be_packed();
        let mut packs = can_pack && asked.unpacks;
        match std::mem::replace(&mut self.body, Body::Bytes(Vec::new())) {
            Body::Bytes(body) => bytes = body,
            Body::Pieces(body) => pieces = Some(body),
            Body::Unsaid => is_unsaid = true,
            // Whoever writes this has it already.
            Body::Talk(_) => {}
            // It may have gone since the program looked.
            Body::File(path) => match files::open(&path, &asked.headers, &mut self.headers) {
                Some(Found::Same) => self.status = 304,
                Some(Found::Beyond) => self.status = 416,
                Some(Found::Whole(mut file, length)) => {
                    packs &= (WORTH..=MOST_PACKED).contains(&length);
                    if packs {
                        file.read_to_end(&mut bytes)?;
                    } else {
                        found = Some((file, length));
                    }
                }
                Some(Found::Part(file, length)) => {
                    self.status = 206;
                    found = Some((file, length));
                }
                None => {
                    self = Answer::refusal(404);
                    if let Body::Bytes(body) = &mut self.body {
                        bytes = std::mem::take(body);
                    }
                }
            },
        }
        let has_body = !matches!(self.status, 100..=199 | 204 | 304);
        packs &= has_body && self.status != 206 && found.is_none();
        match &pieces {
            Some(pieces) => packs &= !pieces.are_events,
            None => packs &= bytes.len() as u64 >= WORTH,
        }
        // What is too short for everybody needs no word about it.
        let is_short = has_body && pieces.is_none() && found.is_none() && !is_unsaid;
        let varies = can_pack && !(is_short && (bytes.len() as u64) < WORTH);
        if packs {
            if pieces.is_none() {
                bytes = Packer::default().pack(&bytes, true);
            }
            self.is_packed();
        }
        if varies {
            // Whatever keeps it in between has to keep both.
            self.headers.push(("vary".into(), "Accept-Encoding".into()));
        }
        let length = found.as_ref().map_or(bytes.len() as u64, |found| found.1);
        let mut head = String::with_capacity(512);
        let (minor, status, date) = (asked.minor, self.status, now());
        let _ = write!(head, "HTTP/1.{minor} {status} {}\r\nDate: {date}\r\n", title(status));
        // Whoever is of the first version only knows that it is over when nothing is left.
        let stays = stays && (pieces.is_none() || asked.minor > 0);
        if !has_body || is_unsaid {
        } else if pieces.is_none() {
            let _ = write!(head, "Content-Length: {length}\r\n");
        } else if asked.minor > 0 {
            head += "Transfer-Encoding: chunked\r\n";
        }
        for (name, value) in &self.headers {
            // These are not the program's to say.
            if matches!(
                name.as_str(),
                "content-length" | "transfer-encoding" | "connection" | "date"
            ) {
                continue;
            }
            head.extend([&capital(name), ": ", value, "\r\n"]);
        }
        // Each version has the other for its custom.
        match (asked.minor, stays) {
            _ if values(&self.headers, "upgrade").next().is_some() => {
                head += "Connection: Upgrade\r\n";
            }
            (0, true) => head += "Connection: keep-alive\r\n",
            (1.., false) => head += "Connection: close\r\n",
            _ => {}
        }
        head += "\r\n";
        let is_shown = has_body && asked.method != "HEAD";
        let mut whole = head.into_bytes();
        if let Some(pieces) = pieces.filter(|_| is_shown) {
            out.write_all(&whole)?;
            let is_whole = pieces.write(asked.minor > 0, packs, out, seat)?;
            return Ok(is_whole && stays);
        }
        if !is_shown {
            found = None;
        } else if found.is_none() {
            whole.append(&mut bytes);
        }
        out.write_all(&whole)?;
        if let Some((mut file, length)) = found {
            // One that has become shorter would leave the client waiting for the rest.
            let sent = out.send_file(&mut file, length)?;
            return Ok(stays && sent == length);
        }
        Ok(stays)
    }
}

impl Answer {
    /// Whether it gets smaller when it is packed, and nobody minds.
    fn can_be_packed(&self) -> bool {
        let kind = values(&self.headers, "content-type").next().unwrap_or_default();
        let kind = kind.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        let is_text = kind.starts_with("text/")
            || kind.ends_with("+xml")
            || kind.ends_with("+json")
            || matches!(
                kind.as_str(),
                "application/json"
                    | "application/javascript"
                    | "application/xml"
                    | "application/wasm"
            );
        is_text
            && values(&self.headers, "content-encoding").next().is_none()
            && !has(&self.headers, "cache-control", "no-transform")
    }

    /// Says so in the headers.
    fn is_packed(&mut self) {
        self.headers.push(("content-encoding".into(), "gzip".into()));
        // Parts of it would be parts of something else.
        self.headers.retain(|(name, _)| name != "accept-ranges");
        for (name, value) in &mut self.headers {
            // It is the same page, but not the same bytes.
            if name == "etag" && !value.starts_with("W/") {
                value.insert_str(0, "W/");
            }
        }
    }
}

/// Whether a client can unpack an answer.
fn unpacks(headers: &Headers) -> bool {
    let all = values(headers, "accept-encoding").flat_map(|value| value.split(','));
    all.map(|part| part.split_once(';').unwrap_or((part, ""))).any(|(name, weight)| {
        let weight = weight.trim().strip_prefix("q=").map(str::parse::<f64>);
        name.trim().eq_ignore_ascii_case("gzip") && weight != Some(Ok(0.0))
    })
}

impl Pieces {
    /// Writes them as they come, and answers whether that was all of them.
    fn write(
        self,
        are_marked: bool,
        are_packed: bool,
        out: &mut Wire,
        seat: &Seat,
    ) -> io::Result<bool> {
        let mut packer = are_packed.then(Packer::default);
        let _outside = seat.leave();
        let mut last = Instant::now();
        let mut whole = Vec::new();
        let outcome = loop {
            let (bytes, ticket) = match self.pieces.recv_timeout(LOOK) {
                Ok(Piece::Bytes(bytes, ticket)) => (bytes, Some(ticket)),
                Ok(Piece::End) => {
                    self.left.answer(false);
                    whole.clear();
                    if let Some(packer) = &mut packer {
                        put_piece(&mut whole, &packer.pack(&[], true), are_marked);
                    }
                    if are_marked {
                        whole.extend_from_slice(b"0\r\n\r\n");
                    }
                    out.write_all(&whole)?;
                    return Ok(true);
                }
                // The function that makes them has failed, or the server closes. The client sees
                // that it is not whole.
                Err(RecvTimeoutError::Disconnected) => break Ok(false),
                Err(RecvTimeoutError::Timeout) if out.has_left() => break Ok(false),
                Err(RecvTimeoutError::Timeout) if !self.are_events => continue,
                Err(RecvTimeoutError::Timeout) => {
                    if seat.server.closing.load(Ordering::Relaxed) {
                        break Ok(false);
                    }
                    if last.elapsed() < QUIET {
                        continue;
                    }
                    (b":\n\n".to_vec(), None)
                }
            };
            last = Instant::now();
            // One with nothing in it would mean the end.
            if !bytes.is_empty() {
                whole.clear();
                match &mut packer {
                    Some(packer) => put_piece(&mut whole, &packer.pack(&bytes, false), are_marked),
                    None => put_piece(&mut whole, &bytes, are_marked),
                }
                if let Err(why) = out.write_all(&whole) {
                    break Err(why);
                }
            }
            if let Some(ticket) = ticket {
                ticket.answer(true);
            }
        };
        self.left.answer(true);
        outcome
    }
}

/// Puts a piece behind others, with marks around it if there are any.
fn put_piece(whole: &mut Vec<u8>, bytes: &[u8], is_marked: bool) {
    if is_marked {
        whole.extend_from_slice(format!("{:x}\r\n", bytes.len()).as_bytes());
    }
    whole.extend_from_slice(bytes);
    if is_marked {
        whole.extend_from_slice(b"\r\n");
    }
}

/// A name as people write it, such as `Content-Type`.
fn capital(name: &str) -> String {
    let mut starts = true;
    let letter = |letter: char| {
        let letter = if starts { letter.to_ascii_uppercase() } else { letter };
        starts = letter == '-';
        letter
    };
    name.chars().map(letter).collect()
}

/// The time as HTTP writes it.
fn now() -> String {
    Date::now().map(|date| written(&date)).unwrap_or_default()
}

/// A time as HTTP writes it. It has to be in the zone of Greenwich.
pub(super) fn written(date: &Date) -> String {
    let Civil { year, month, day, hour, minute, second } = date.read();
    let weekday = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][date.weekday() as usize];
    let month = &"JanFebMarAprMayJunJulAugSepOctNovDec"[month as usize * 3 - 3..][..3];
    format!("{weekday}, {day:02} {month} {year} {hour:02}:{minute:02}:{second:02} GMT")
}

/// What the threads of one server share.
#[derive(Clone)]
struct Shared {
    /// The most bytes a body may have.
    most: usize,
    /// Whether answers are packed for those who can unpack them.
    packs: bool,
    /// What it needs to be asked for `https`.
    certificate: Option<Arc<Certificate>>,
    closing: Arc<AtomicBool>,
    /// How many requests have been begun and not yet answered.
    busy: Arc<AtomicUsize>,
    /// How many of those are answered in pieces.
    streams: Arc<AtomicUsize>,
    jobs: Sender<Arrival>,
}

/// The place of a connection among those that are served at once.
struct Seat {
    taken: Arc<AtomicUsize>,
    server: Shared,
}

impl Seat {
    fn new(taken: Arc<AtomicUsize>, server: Shared) -> Seat {
        taken.fetch_add(1, Ordering::Relaxed);
        Seat { taken, server }
    }

    /// Leaves it to somebody else for as long as the answer lasts, unless there are too many of
    /// those.
    fn leave(&self) -> Option<Outside<'_>> {
        let streams = &self.server.streams;
        if streams.fetch_add(1, Ordering::Relaxed) >= MAX_STREAMS {
            streams.fetch_sub(1, Ordering::Relaxed);
            return None;
        }
        self.taken.fetch_sub(1, Ordering::Relaxed);
        Some(Outside(self))
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.taken.fetch_sub(1, Ordering::Relaxed);
    }
}

struct Outside<'a>(&'a Seat);

impl Drop for Outside<'_> {
    fn drop(&mut self) {
        self.0.taken.fetch_add(1, Ordering::Relaxed);
        self.0.server.streams.fetch_sub(1, Ordering::Relaxed);
    }
}

/// A server that is open.
pub(super) struct Server {
    pub number: u64,
    port: u16,
    /// Where it can be reached from here.
    doors: Vec<IpAddr>,
    closing: Arc<AtomicBool>,
    busy: Arc<AtomicUsize>,
    threads: Vec<JoinHandle<()>>,
}

/// What `listen()` was told besides.
pub(super) struct Rules {
    /// The most bytes a body may have.
    pub most: usize,
    /// Whether answers are packed.
    pub packs: bool,
    pub certificate: Option<Arc<Certificate>>,
}

impl Server {
    /// Begins to listen. Port 0 stands for any that is free.
    pub fn open(
        host: &str,
        port: u16,
        Rules { most, packs, certificate }: Rules,
        number: u64,
        jobs: Sender<Arrival>,
    ) -> io::Result<(Server, u16)> {
        let listeners = bind(host, port)?;
        let port = listeners[0].local_addr()?.port();
        let (closing, busy) = (Arc::default(), Arc::default());
        let shared =
            Shared { most, packs, certificate, closing, busy, streams: Arc::default(), jobs };
        let (closing, busy) = (shared.closing.clone(), shared.busy.clone());
        let mut doors = Vec::new();
        let mut threads = Vec::new();
        for listener in listeners {
            widen(&listener);
            doors.push(match listener.local_addr()?.ip() {
                IpAddr::V4(ip) if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
                IpAddr::V6(ip) if ip.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
                ip => ip,
            });
            let shared = shared.clone();
            threads.push(thread::Builder::new().spawn(move || accept(&listener, &shared))?);
        }
        Ok((Server { number, port, doors, closing, busy, threads }, port))
    }

    /// Takes no more connections. Requests that have been begun are still answered.
    pub fn close(&self) {
        self.closing.store(true, Ordering::Relaxed);
        // Each is waiting for one more connection.
        for ip in &self.doors {
            let _ = TcpStream::connect_timeout(&SocketAddr::new(*ip, self.port), IDLE);
        }
    }

    /// Waits until everyone has an answer. After this the port is free.
    pub fn wait(self) {
        for thread in self.threads {
            let _ = thread.join();
        }
        let start = Instant::now();
        while self.busy.load(Ordering::Relaxed) > 0 && start.elapsed() < PATIENCE {
            thread::sleep(NAP / 4);
        }
    }
}

/// Listens at an address. `localhost` is this computer alone, by both of its addresses, and
/// `0.0.0.0` everyone who can reach it.
fn bind(host: &str, port: u16) -> io::Result<Vec<TcpListener>> {
    match host {
        "localhost" => {
            if port > 0 && is_taken(port) {
                return Err(taken());
            }
            loop {
                let first = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
                // With port 0 both have to get the same one.
                let same = first.local_addr()?.port();
                match TcpListener::bind((Ipv6Addr::LOCALHOST, same)) {
                    Ok(second) => return Ok(vec![first, second]),
                    Err(why) if why.kind() != io::ErrorKind::AddrInUse => return Ok(vec![first]),
                    // Whoever asks for `localhost` would get the other one's answers.
                    Err(why) if port > 0 => return Err(why),
                    Err(_) => {}
                }
            }
        }
        "0.0.0.0" => Ok(vec![TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?]),
        _ => Ok(vec![TcpListener::bind((host.trim_matches(['[', ']']), port))?]),
    }
}

/// Lets more wait at the door than the 128 of the standard library. When a server begins again,
/// every page that listens to its events comes back in the same moment, and whoever finds no room
/// tries again only a second later.
#[cfg(unix)]
#[allow(unsafe_code)]
fn widen(listener: &TcpListener) {
    use std::ffi::c_int;
    use std::os::fd::AsRawFd;
    unsafe extern "C" {
        fn listen(socket: c_int, waiting: c_int) -> c_int;
    }
    // SAFETY: it is open, and takes nothing but numbers. If it fails, all stays as it was.
    unsafe { listen(listener.as_raw_fd(), 4096) };
}

#[cfg(not(unix))]
fn widen(_: &TcpListener) {}

/// Whether somebody answers at a port of this computer. Windows and macOS let a program have
/// one at `localhost` that another has for everyone, who then hears nothing from here.
fn is_taken(port: u16) -> bool {
    // Windows tries for two seconds where nobody answers.
    const MOMENT: Duration = Duration::from_millis(50);
    let answers = |ip: IpAddr| TcpStream::connect_timeout(&(ip, port).into(), MOMENT).is_ok();
    cfg!(any(windows, target_vendor = "apple"))
        && (answers(Ipv4Addr::LOCALHOST.into()) || answers(Ipv6Addr::LOCALHOST.into()))
}

fn taken() -> io::Error {
    // Said by its number, it has the words of the system.
    match cfg!(target_vendor = "apple") {
        true => io::Error::from_raw_os_error(48),
        false => io::ErrorKind::AddrInUse.into(),
    }
}

/// Gives every connection a thread, until the server closes.
fn accept(listener: &TcpListener, server: &Shared) {
    let open = Arc::new(AtomicUsize::new(0));
    loop {
        let stream = listener.accept();
        if server.closing.load(Ordering::Relaxed) {
            return;
        }
        let Ok((stream, from)) = stream else {
            // Most likely there are too many files open. That passes.
            thread::sleep(NAP);
            continue;
        };
        while open.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
            if server.closing.load(Ordering::Relaxed) {
                return;
            }
            thread::sleep(MOMENT);
        }
        let seat = Seat::new(open.clone(), server.clone());
        // If there can be no more threads, the client is told by the connection that ends.
        let _ = thread::Builder::new().spawn(move || {
            // An error means the client has left.
            let _ = serve(stream, from.ip(), &seat);
        });
    }
}

/// Answers a client for as long as it asks.
fn serve(mut stream: TcpStream, from: IpAddr, seat: &Seat) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let mut wire = match &seat.server.certificate {
        None => Wire::plain(stream),
        Some(certificate) => {
            stream.set_read_timeout(Some(PATIENCE))?;
            let mut first = [0];
            if stream.peek(&mut first)? == 0 {
                return Ok(());
            }
            // Nothing that begins in secret has a letter there.
            if first[0].is_ascii_alphabetic() {
                return stream.write_all(NOT_SECRET);
            }
            certificate.secure(stream)?
        }
    };
    let outcome = converse(&mut wire, from, seat);
    let _ = wire.finish();
    outcome
}

/// Answers the requests of one connection, one after another.
fn converse(stream: &mut Wire, from: IpAddr, seat: &Seat) -> io::Result<()> {
    let server = &seat.server;
    let from = from.to_canonical().to_string();
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut is_first = true;
    loop {
        stream.socket().set_read_timeout(Some(IDLE))?;
        let start = Instant::now();
        let is_over = loop {
            match reader.fill_buf() {
                // Whoever asks again once it is closed gets no answer from it.
                Ok(bytes) => {
                    let is_late = !is_first && server.closing.load(Ordering::Relaxed);
                    break bytes.is_empty() || is_late;
                }
                Err(why) if matches!(why.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    // One that says nothing would keep others out.
                    if server.closing.load(Ordering::Relaxed) || start.elapsed() > 2 * PATIENCE {
                        break true;
                    }
                }
                Err(why) if why.kind() == ErrorKind::Interrupted => {}
                Err(why) => return Err(why),
            }
        };
        if is_over {
            return Ok(());
        }
        is_first = false;
        stream.socket().set_read_timeout(Some(PATIENCE))?;
        server.busy.fetch_add(1, Ordering::Relaxed);
        let stays = exchange(stream, &mut reader, &from, seat);
        server.busy.fetch_sub(1, Ordering::Relaxed);
        if !stays? {
            return Ok(());
        }
    }
}

/// Reads one request and answers it. Answers whether there may be another.
fn exchange(
    stream: &mut Wire,
    reader: &mut impl BufRead,
    from: &str,
    seat: &Seat,
) -> io::Result<bool> {
    let server = &seat.server;
    let go_on = || stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
    let mut request = match read_request(reader, server.most, go_on) {
        Ok(request) => request,
        Err(Trouble::Lost(why)) => return Err(why),
        Err(Trouble::Refused(status)) => {
            let asked = Asked { minor: 1, ..Asked::default() };
            Answer::refusal(status).write(&asked, false, stream, seat)?;
            // Hanging up on what it still sends would lose it the answer.
            let _ = stream.finish();
            let _ = io::copy(&mut reader.take(server.most as u64), &mut io::sink());
            return Ok(false);
        }
    };
    request.ip = from.into();
    request.is_secure = server.certificate.is_some();
    let headers = request.headers.iter();
    let headers = headers.filter(|header| files::looks_at(&header.0)).cloned().collect();
    let (method, minor, stays) = (request.method.clone(), request.minor, request.stays);
    let unpacks = unpacks(&request.headers);
    let asked = Asked { method, minor, stays, headers, unpacks };
    let mut answer = if request.target == "*" {
        // Asks about the server and not about a page.
        let status = if request.method == "OPTIONS" { 204 } else { 400 };
        Answer::refusal(status)
    } else {
        // There is only ever one, and the usual channel makes room for thirty.
        let (reply, answer) = sync_channel(1);
        let closing = server.closing.clone();
        let job = Job { request, reply: Reply { to: reply, closing } };
        let _ = server.jobs.send(Arrival::Request(job));
        // There is none if the program has ended.
        let Ok(answer) = answer.recv() else { return Ok(false) };
        answer
    };
    if let Body::Talk(talk) = answer.body {
        answer.body = Body::Bytes(Vec::new());
        answer.write(&asked, true, stream, seat)?;
        let _outside = seat.leave();
        let (most, closing) = (server.most, Some(server.closing.clone()));
        let side = Side { is_server: true, most, closing };
        socket::run(reader, stream.try_clone()?, talk, side);
        return Ok(false);
    }
    let stays = asked.stays && !server.closing.load(Ordering::Relaxed);
    answer.write(&asked, stays, stream, seat)
}

/// Reads a whole request. `go_on` tells a client that waits to be told to send the body.
fn read_request(
    reader: &mut impl BufRead,
    most: usize,
    go_on: impl FnOnce() -> io::Result<()>,
) -> Result<Request, Trouble> {
    let mut room = MAX_HEAD;
    let mut line = read_line(reader, &mut room)?;
    if line.is_empty() {
        // Some clients end a body with a line that does not belong to it.
        line = read_line(reader, &mut room)?;
    }
    let (method, rest) = line.split_once(' ').ok_or(BAD)?;
    let (target, version) = rest.split_once(' ').ok_or(BAD)?;
    if !is_token(method) || target.bytes().any(|byte| byte <= b' ' || byte == 0x7f) {
        return Err(BAD);
    }
    let minor = match version.strip_prefix("HTTP/").map(str::as_bytes) {
        Some([b'1', b'.', minor @ b'0'..=b'9']) => minor - b'0',
        Some([b'0'..=b'9', b'.', b'0'..=b'9']) => return Err(Trouble::Refused(505)),
        _ => return Err(BAD),
    };
    let headers = read_headers(reader, &mut room)?;
    let mut request = Request { method: method.into(), minor, ..Request::default() };
    request.stays = match minor {
        0 => has(&headers, "connection", "keep-alive"),
        _ => !has(&headers, "connection", "close"),
    };

    let (host, target) = match target.split_once("://") {
        Some((scheme, rest)) if is_token(scheme) => {
            let end = rest.find(['/', '?']).unwrap_or(rest.len());
            (Some(&rest[..end]), &rest[end..])
        }
        _ => (None, target),
    };
    let hosts: Vec<_> = values(&headers, "host").collect();
    if hosts.len() > 1 || (hosts.is_empty() && minor > 0) {
        return Err(BAD);
    }
    request.host = host.or(hosts.first().copied()).unwrap_or_default().to_owned();
    if !request.host.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-._:[]".contains(&byte)) {
        return Err(BAD);
    }
    request.target = match target {
        _ if target == "*" || target.starts_with('/') => target.to_owned(),
        _ if host.is_some() => format!("/{target}"),
        _ => return Err(BAD),
    };

    let mut pieces = values(&headers, "transfer-encoding");
    let is_pieces = match (pieces.next(), pieces.next()) {
        (None, _) => false,
        (Some(coding), None) if coding.eq_ignore_ascii_case("chunked") => true,
        (Some(_), None) => return Err(Trouble::Refused(501)),
        _ => return Err(BAD),
    };
    let length = message::length(&headers)?;
    // Two servers could disagree on where such a request ends.
    if is_pieces && length.is_some() {
        return Err(BAD);
    }
    let length = length.unwrap_or(0);
    if length > most as u64 {
        return Err(Trouble::Refused(413));
    }
    if (is_pieces || length > 0) && has(&headers, "expect", "100-continue") {
        go_on()?;
    }
    if is_pieces {
        request.body = read_pieces(reader, most)?;
    } else {
        reader.by_ref().take(length).read_to_end(&mut request.body)?;
        if request.body.len() as u64 != length {
            return Err(BAD);
        }
    }
    drop(pieces);
    request.headers = headers;
    Ok(request)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a request is read as, or the number it is refused with.
    fn read(text: &str) -> Result<Request, u16> {
        read_request(&mut text.as_bytes(), 1 << 20, || Ok(())).map_err(|trouble| match trouble {
            Trouble::Refused(status) => status,
            Trouble::Lost(why) => panic!("{why}"),
        })
    }

    #[test]
    fn a_client_says_whether_it_unpacks() {
        for (value, want) in [
            ("gzip, deflate, br", true),
            ("br;q=1.0, GZIP;q=0.8", true),
            ("gzip;q=0", false),
            ("gzip; q=0.000", false),
            ("br", false),
            ("", false),
        ] {
            let headers = vec![("accept-encoding".into(), value.into())];
            assert_eq!(unpacks(&headers), want, "{value}");
        }
    }

    #[test]
    fn requests_are_read_whole() {
        let request = read("GET /a%20b?c=%20 HTTP/1.1\r\nHOST: x:80\r\n\r\nmore").unwrap();
        let want = Request {
            method: "GET".into(),
            target: "/a%20b?c=%20".into(),
            host: "x:80".into(),
            headers: vec![("host".into(), "x:80".into())],
            minor: 1,
            stays: true,
            ..Request::default()
        };
        assert_eq!(request, want);
        let post = |headers: &str, body: &str| {
            read(&format!("POST / HTTP/1.1\nHost: x\n{headers}\n\n{body}"))
                .map(|request| String::from_utf8(request.body).unwrap())
        };
        assert_eq!(post("Content-Length: 3", "abcdef"), Ok("abc".into()));
        assert_eq!(post("Content-Length: 3", "ab"), Err(400));
        assert_eq!(post("Content-Length: +3", "abc"), Err(400));
        assert_eq!(post("Content-Length: 3\nContent-Length: 4", "abcd"), Err(400));
        assert_eq!(post("Content-Length: 9999999999", ""), Err(413));
        let pieces = "Transfer-Encoding: chunked";
        assert_eq!(
            post(pieces, "3;a=b\r\nabc\r\nA\n0123456789\n0\nX: y\n\n"),
            Ok("abc0123456789".into())
        );
        assert_eq!(post(pieces, "3\nabcd\n0\n\n"), Err(400));
        assert_eq!(post(pieces, "fffffffffffffffffff\n"), Err(413));
        assert_eq!(post(pieces, "-1\n"), Err(400));
        assert_eq!(post(&format!("{pieces}\nContent-Length: 3"), "abc"), Err(400));
        assert_eq!(post(&format!("{pieces}\n{pieces}"), "0\n\n"), Err(400));
        assert_eq!(post("Transfer-Encoding: gzip", ""), Err(501));
        let target = |line: &str| read(&format!("{line} HTTP/1.0\n\n")).map(|it| it.target);
        assert_eq!(target("GET http://a.b?c"), Ok("/?c".into()));
        assert_eq!(target("OPTIONS *"), Ok("*".into()));
    }

    #[test]
    fn what_is_not_a_request_is_refused() {
        for (text, status) in [
            ("", 400),
            ("GET\r\n\r\n", 400),
            ("GET /\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nHost: a/b\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nHost : a\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nHost: a\r\n", 400),
            ("GET a HTTP/1.1\r\nHost: a\r\n\r\n", 400),
            ("G@T / HTTP/1.1\r\nHost: a\r\n\r\n", 400),
            ("GET / HTTP/2.0\r\n\r\n", 505),
        ] {
            assert_eq!(read(text), Err(status), "{text:?}");
        }
        assert_eq!(read(&format!("GET /{} HTTP/1.1\r\n", "a".repeat(MAX_HEAD))), Err(431));
    }

    #[test]
    fn damaged_requests_are_no_trouble() {
        let whole = b"POST /a%20b?c HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\
            Transfer-Encoding: chunked\r\nExpect: 100-continue\r\n\r\n3\r\nabc\r\n0\r\n\r\n";
        super::super::message::tests::damage(whole, |mut request| {
            if let Ok(request) = read_request(&mut request, 100, || Ok(())) {
                assert!(request.body.len() <= 100);
                assert!(request.target.starts_with('/') || request.target == "*");
            }
        });
    }
}
