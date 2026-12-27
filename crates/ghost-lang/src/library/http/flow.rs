//! A body that comes in pieces, between whoever brings them and whoever reads them.

use super::socket::Message;
use crate::machine::wait::Ticket;
use crate::ops::MAX_TEXT;
use std::collections::VecDeque;
use std::net::{Shutdown, TcpStream};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// How much is kept that nobody has asked for yet. Then the other side has to wait.
const KEPT: usize = 1 << 20;

/// What a reader can ask for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Want {
    /// Whatever is there, and only whole characters of it.
    Text,
    Bytes,
    Line,
    Event,
    /// What a socket has got, whole.
    Message,
    /// Everything there is to come.
    Rest,
}

/// Something that a server has sent on its own (as in the HTML standard, "Server-sent events").
#[derive(Debug, Default, PartialEq)]
pub(super) struct Event {
    pub event: String,
    pub data: String,
    pub id: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Found {
    Bytes(Vec<u8>),
    Text(String),
    Event(Event),
    Message(Message),
    /// There is nothing more to come.
    End,
    /// It has ended before its end, and why.
    Trouble(String),
}

#[derive(Default)]
pub(super) struct Flow {
    state: Mutex<State>,
    /// Told when there is room again, or nobody reads any more.
    changed: Condvar,
    /// The connection it comes from, to hang up in the middle.
    line: Mutex<Option<TcpStream>>,
}

#[derive(Default)]
struct State {
    bytes: Vec<u8>,
    /// Where what has not been read begins.
    start: usize,
    /// How far it has been searched for the end of what is wanted, and what that was.
    seen: Option<(Want, usize)>,
    is_over: bool,
    trouble: Option<String>,
    /// Whether nobody is going to read any more.
    is_left: bool,
    waiting: VecDeque<(Want, Ticket)>,
}

/// Goes on where another thread has failed, because whatever is in there is whole.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Flow {
    /// Puts something in, and waits until there is room for more. It answers whether anybody
    /// still wants it.
    pub fn push(&self, bytes: &[u8]) -> bool {
        let mut state = lock(&self.state);
        if state.is_left {
            return false;
        }
        state.push(bytes);
        while state.len() >= KEPT && state.waiting.is_empty() && !state.is_over {
            state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        !state.is_left
    }

    /// The same without waiting.
    pub fn push_now(&self, bytes: &[u8]) {
        lock(&self.state).push(bytes);
    }

    /// Says that this was all, or why there is no more.
    pub fn end(&self, trouble: Option<String>) {
        let mut state = lock(&self.state);
        if !state.is_over {
            state.is_over = true;
            state.trouble = trouble;
            state.serve();
        }
        drop(state);
        self.changed.notify_all();
    }

    /// What is wanted, if it is there already.
    pub fn take(&self, want: Want) -> Option<Found> {
        let found = lock(&self.state).take(want);
        self.changed.notify_all();
        found
    }

    /// Gets what is wanted to somebody as soon as it is there.
    pub fn wait(&self, want: Want, ticket: Ticket) {
        let mut state = lock(&self.state);
        if state.is_left {
            return ticket.answer(Found::End);
        }
        state.waiting.push_back((want, ticket));
        state.serve();
        drop(state);
        self.changed.notify_all();
    }

    pub fn is_empty(&self) -> bool {
        lock(&self.state).len() == 0
    }

    /// Says that nobody is going to read any more.
    pub fn leave(&self) {
        let mut state = lock(&self.state);
        state.is_left = true;
        state.is_over = true;
        state.bytes = Vec::new();
        state.start = 0;
        for (_, ticket) in state.waiting.drain(..) {
            ticket.answer(Found::End);
        }
        drop(state);
        self.changed.notify_all();
        if let Some(line) = &*lock(&self.line) {
            let _ = line.shutdown(Shutdown::Both);
        }
    }

    /// Says which connection it comes from. After `None` that can be used for something else.
    pub fn comes_from(&self, line: Option<TcpStream>) {
        *lock(&self.line) = line;
    }
}

impl State {
    fn len(&self) -> usize {
        self.bytes.len() - self.start
    }

    fn push(&mut self, bytes: &[u8]) {
        if self.is_over {
            return;
        }
        if self.len() + bytes.len() > MAX_TEXT {
            self.is_over = true;
            self.trouble = Some("it is too long".into());
        } else {
            self.bytes.extend_from_slice(bytes);
        }
        self.serve();
    }

    /// Gives those that wait what they want, in turn.
    fn serve(&mut self) {
        while let Some((want, _)) = self.waiting.front() {
            let Some(found) = self.take(*want) else { return };
            let (_, ticket) = self.waiting.pop_front().expect("it was there just now");
            ticket.answer(found);
        }
    }

    fn take(&mut self, want: Want) -> Option<Found> {
        let mut from = match self.seen.take() {
            Some((seen, from)) if seen == want => from,
            _ => 0,
        };
        // One that is not whole at the end is none.
        while want == Want::Event
            && let Some((end, next)) = end_of_event(&self.bytes[self.start..], from)
        {
            let event = read_event(&self.bytes[self.start..][..end]);
            self.skip(next);
            if let Some(event) = event {
                return Some(Found::Event(event));
            }
            from = 0;
        }
        if want == Want::Message {
            let first = Message::first(&self.bytes[self.start..]);
            return match first {
                Some((message, next)) => {
                    self.skip(next);
                    Some(Found::Message(message))
                }
                None => self.is_over.then_some(Found::End),
            };
        }
        let all = &self.bytes[self.start..];
        // How much of it is what is wanted, and how much is taken for that.
        let found = match want {
            Want::Bytes => (!all.is_empty()).then_some((all.len(), all.len())),
            Want::Text => {
                let end = all.len() - if self.is_over { 0 } else { unfinished(all) };
                (end > 0).then_some((end, end))
            }
            Want::Line => match all[from..].iter().position(|byte| *byte == b'\n') {
                Some(end) => Some((from + end, from + end + 1)),
                None => (self.is_over && !all.is_empty()).then_some((all.len(), all.len())),
            },
            Want::Event | Want::Message => None,
            Want::Rest => {
                (self.is_over && self.trouble.is_none()).then_some((all.len(), all.len()))
            }
        };
        let Some((end, next)) = found else {
            if self.is_over {
                return Some(match &self.trouble {
                    Some(why) => Found::Trouble(why.clone()),
                    None => Found::End,
                });
            }
            // An empty line has an end of the one before it in front.
            self.seen = Some((want, all.len().saturating_sub(3)));
            return None;
        };
        let taken = &all[..end];
        let found = match want {
            Want::Bytes | Want::Rest => Found::Bytes(taken.to_vec()),
            Want::Line => Found::Text(text(taken.strip_suffix(b"\r").unwrap_or(taken))),
            _ => Found::Text(text(taken)),
        };
        self.skip(next);
        Some(found)
    }

    fn skip(&mut self, count: usize) {
        self.start += count;
        if self.start == self.bytes.len() {
            self.bytes.clear();
            self.start = 0;
        } else if self.start > self.bytes.len() / 2 {
            // Moving the rest costs something, so it has to be worth it.
            self.bytes.drain(..self.start);
            self.start = 0;
        }
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// How many bytes at the end are the beginning of a character whose rest is not there yet.
fn unfinished(bytes: &[u8]) -> usize {
    let length = |byte: u8| match byte {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => 1,
    };
    let last = bytes.iter().rev().take(3).enumerate();
    let mut starts = last.map(|(place, byte)| (place + 1, *byte)).filter(|(_, byte)| *byte >= 0xc0);
    starts.next().filter(|(count, byte)| length(*byte) > *count).map_or(0, |found| found.0)
}

/// Where the first event ends, which is before an empty line, and where the next begins. It is
/// searched from a place on.
fn end_of_event(bytes: &[u8], from: usize) -> Option<(usize, usize)> {
    let mut at = from;
    // An empty line at the start belongs to nothing.
    if from == 0
        && let Some(count) = line_end(bytes)
    {
        return Some((0, count));
    }
    while let Some(end) = bytes[at..].iter().position(|byte| matches!(byte, b'\n' | b'\r')) {
        let end = at + end;
        let next = end + line_end(&bytes[end..])?;
        if let Some(count) = line_end(&bytes[next..]) {
            return Some((end, next + count));
        }
        at = next;
    }
    None
}

/// How long the end of a line is that some bytes begin with. A `\r` that is the last of them may
/// have its `\n` still to come.
fn line_end(bytes: &[u8]) -> Option<usize> {
    match bytes {
        [b'\n', ..] => Some(1),
        [b'\r', b'\n', ..] => Some(2),
        [b'\r', _, ..] => Some(1),
        _ => None,
    }
}

/// Reads the lines of an event, unless there is nothing in it.
fn read_event(bytes: &[u8]) -> Option<Event> {
    let text = text(bytes);
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut found = Event { event: "message".into(), ..Event::default() };
    let mut data: Option<String> = None;
    for line in text.split(['\n', '\r']) {
        let (name, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match name {
            "event" if !value.is_empty() => found.event = value.into(),
            "id" if !value.contains('\0') => found.id = Some(value.into()),
            "data" => match &mut data {
                Some(data) => data.extend(["\n", value]),
                None => data = Some(value.into()),
            },
            _ => {}
        }
    }
    found.data = data?;
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything of a kind that comes out if some bytes come in pieces.
    fn read(want: Want, whole: &[u8], size: usize) -> Vec<Found> {
        let flow = Flow::default();
        let mut found = Vec::new();
        for piece in whole.chunks(size) {
            flow.push_now(piece);
            while let Some(one) = flow.take(want) {
                found.push(one);
            }
        }
        flow.end(None);
        while let Some(one) = flow.take(want).filter(|one| *one != Found::End) {
            found.push(one);
        }
        found
    }

    #[test]
    fn it_does_not_matter_how_big_the_pieces_are() {
        let lines = "a\r\n\nbé\r\nlast".as_bytes();
        let events =
            "\u{feff}: hello\n\ndata: 1\ndata:2\nid: x\n\r\nevent: y\rdata\r\rretry: 3\n\n\
            data: é\r\n\r\nevent: none\n\ndata: cut"
                .as_bytes();
        let line = |text: &str| Found::Text(text.into());
        let event = |event: &str, data: &str, id: Option<&str>| {
            Found::Event(Event { event: event.into(), data: data.into(), id: id.map(Into::into) })
        };
        for size in 1..60 {
            let want = [line("a"), line(""), line("bé"), line("last")];
            assert_eq!(read(Want::Line, lines, size), want, "{size}");
            let want = [
                event("message", "1\n2", Some("x")),
                event("y", "", None),
                event("message", "é", None),
            ];
            assert_eq!(read(Want::Event, events, size), want, "{size}");
            let text: String = read(Want::Text, "aé€😀b".as_bytes(), size)
                .into_iter()
                .map(|found| match found {
                    Found::Text(text) if !text.is_empty() => text,
                    other => panic!("{other:?}"),
                })
                .collect();
            assert_eq!(text, "aé€😀b", "{size}");
        }
        assert_eq!(read(Want::Text, b"a\xf0\x9f", 1), [line("a"), line("\u{fffd}")]);
    }

    #[test]
    fn damaged_events_are_no_trouble() {
        let whole = "event: a\r\ndata: é\r\n\r\ndata: b\n\n: c\n\nid: 1\ndata: d\r\r".as_bytes();
        super::super::message::tests::damage(whole, |bytes| {
            for want in [Want::Event, Want::Line, Want::Text] {
                // What comes out is the same however it comes in, but for where a text is cut.
                let (one, all) = (read(want, bytes, 1), read(want, bytes, bytes.len().max(1)));
                assert!(want == Want::Text || one == all, "{want:?} {bytes:?}");
            }
        });
    }

    #[test]
    fn what_is_wrong_comes_after_what_was_right() {
        let flow = Flow::default();
        flow.push_now(b"ab");
        flow.end(Some("why".into()));
        assert_eq!(flow.take(Want::Rest), Some(Found::Trouble("why".into())));
        assert_eq!(flow.take(Want::Bytes), Some(Found::Bytes(b"ab".to_vec())));
        assert_eq!(flow.take(Want::Bytes), Some(Found::Trouble("why".into())));
        flow.leave();
        assert!(!flow.push(b"c") && flow.is_empty());
    }
}
