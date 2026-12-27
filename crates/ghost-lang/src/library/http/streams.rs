//! What `streams.gs` calls: answers that are made while they are sent, and read while they come.

use super::flow::{Flow, Found, Want};
use super::server::{Answer, Body, Piece, Pieces};
use super::socket::Message;
use super::{Args, Outgoing, PAGE, content, header_value, headers_of, json, map_of, whole_status};
use crate::fault::{Fault, Kind};
use crate::host::{HostClass, HostObject};
use crate::html;
use crate::library::Functions;
use crate::library::options::Options;
use crate::machine::Machine;
use crate::ops::fault;
use crate::value::{Arity, Outcome, Value};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::channel;

/// How much of what a generator gives is sent at once.
const MUCH: usize = 1 << 14;

pub(super) const FUNCTIONS: Functions = &[
    // Reading
    ("newFlow", "new Response()", Arity(0, 0), |machine, _| {
        Ok(machine.kept(Reader(Arc::default())))
    }),
    ("pushFlow", "write()", Arity(2, 2), |machine, args| {
        let bytes = super::bytes_in(machine.argument(args, 1));
        machine.flow(args).push_now(&bytes);
        Ok(Value::Null)
    }),
    ("endFlow", "write()", Arity(2, 2), |machine, args| {
        let why = match machine.argument(args, 1) {
            Value::String(why) => Some(why.to_string()),
            _ => None,
        };
        machine.flow(args).end(why);
        Ok(Value::Null)
    }),
    ("leaveFlow", "stop()", Arity(1, 1), |machine, args| {
        machine.flow(args).leave();
        Ok(Value::Null)
    }),
    ("isEmpty", "write()", Arity(1, 1), |machine, args| {
        Ok(Value::Bool(machine.flow(args).is_empty()))
    }),
    // What is there, in a list, or null if that is still to come.
    ("takeNow", "read()", Arity(2, 2), |machine, args| {
        let (want, name) = wanted(machine, args)?;
        let Some(found) = machine.flow(args).take(want) else { return Ok(Value::Null) };
        let found = value_of(machine, name, found)?;
        Ok(machine.heap.list(vec![found]))
    }),
    // The same, or a promise of it.
    ("take", "read()", Arity(2, 2), |machine, args| {
        let (want, name) = wanted(machine, args)?;
        let flow = machine.flow(args);
        if let Some(found) = flow.take(want) {
            return value_of(machine, name, found);
        }
        let (promise, ticket) = machine.ticket(move |machine, found| {
            let found = found.downcast::<Found>().map_or(Found::End, |found| *found);
            value_of(machine, name, found)
        });
        flow.wait(want, ticket);
        Ok(promise)
    }),
    // Sending
    ("sourceOf", "a request", Arity(1, 1), |machine, args| {
        let Value::Instance(response) = machine.argument(args, 0) else {
            unreachable!("the class passes itself")
        };
        // The first field of every `Message` is what is in it.
        Ok(match response.get(0) {
            source @ Value::Instance(_) => source,
            _ => Value::Null,
        })
    }),
    // Begins to answer a request, and answers a promise that is `true` once the client leaves.
    ("begin", "a request", Arity(4, 4), |machine, args| {
        let number = machine.integer(args, 0)? as u64;
        let status = whole_status(machine.argument(args, 1)).unwrap_or(500);
        let headers = headers_of(machine.map(args, 2)?);
        let are_events = machine.boolean(args, 3)?;
        let (promise, left) = machine
            .ticket(|_, found| Ok(Value::Bool(!matches!(found.downcast_ref(), Some(false)))));
        if let Some(reply) = machine.serving.open.remove(&number) {
            let (sender, pieces) = channel();
            let closing = are_events.then_some(reply.closing);
            let body = Body::Pieces(Pieces { pieces, left, are_events });
            // If this fails the client has left, which the ticket says.
            if reply.to.send(Answer { status, headers, body }).is_ok() {
                machine.serving.streams.insert(number, Outgoing { pieces: sender, closing });
            }
        }
        Ok(promise)
    }),
    // Answers a request for nothing but the headers.
    ("sendHead", "a request", Arity(3, 3), |machine, args| {
        let number = machine.integer(args, 0)? as u64;
        let status = whole_status(machine.argument(args, 1)).unwrap_or(500);
        let headers = headers_of(machine.map(args, 2)?);
        if let Some(reply) = machine.serving.open.remove(&number) {
            let _ = reply.to.send(Answer { status, headers, body: Body::Unsaid });
        }
        Ok(Value::Null)
    }),
    // A promise of whether it is on its way.
    ("sendPiece", "write()", Arity(2, 2), |machine, args| {
        let number = machine.integer(args, 0)? as u64;
        let bytes = super::bytes_in(machine.argument(args, 1));
        let Some(sender) = machine.serving.streams.get(&number).map(|it| it.pieces.clone()) else {
            return Ok(machine.nobody());
        };
        let (promise, ticket) =
            machine.ticket(|_, found| Ok(Value::Bool(matches!(found.downcast_ref(), Some(true)))));
        // If the client has left, the ticket comes back, and says so.
        let _ = sender.send(Piece::Bytes(bytes, ticket));
        Ok(promise)
    }),
    ("nobody", "write()", Arity(0, 0), |machine, _| Ok(machine.nobody())),
    ("endPieces", "a request", Arity(2, 2), |machine, args| {
        let number = machine.integer(args, 0)? as u64;
        let is_whole = machine.boolean(args, 1)?;
        if let Some(Outgoing { pieces: sender, .. }) = machine.serving.streams.remove(&number)
            && is_whole
        {
            let _ = sender.send(Piece::End);
        }
        Ok(Value::Null)
    }),
    // A piece as it is sent, after its type. What it is a piece of has one already, or null.
    ("pieceOf", "out.write()", Arity(2, 2), |machine, args| {
        let value = machine.argument(args, 0);
        let mut kind = kind_in(machine, args);
        if !is_piece(value) {
            return Err(args.refuse(0, "text, a tag or bytes", value));
        }
        let bytes = machine.piece(args, value, &mut kind)?;
        Ok(machine.typed(kind, bytes, None))
    }),
    // The same for what a generator has promised.
    ("promisedPiece", "a generator", Arity(2, 2), |machine, args| {
        let value = machine.argument(args, 0);
        let mut kind = kind_in(machine, args);
        if !is_piece(value) {
            return Err(no_piece(value));
        }
        let bytes = machine.piece(args, value, &mut kind)?;
        Ok(machine.typed(kind, bytes, None))
    }),
    // The same for the next values of a generator together, and the one after them if it is a
    // promise.
    ("gatherPieces", "a generator", Arity(2, 2), |machine, args| {
        let generator = machine.generator_in(machine.argument(args, 0)).expect("it was looked at");
        let (mut bytes, mut kind) = (Vec::new(), kind_in(machine, args));
        while bytes.len() < MUCH
            && let Some(value) = machine.next_of(args, generator)?
        {
            if machine.promise_in(value).is_some() {
                return Ok(machine.typed(kind, bytes, Some(value)));
            }
            if !is_piece(value) {
                let mut fault = no_piece(value);
                fault.position = generator.position();
                return Err(fault);
            }
            bytes.append(&mut machine.piece(args, value, &mut kind)?);
        }
        Ok(machine.typed(kind, bytes, None))
    }),
    ("eventText", "out.send()", Arity(2, 2), event_text),
    ("isWanted", "simulate()", Arity(1, 1), |machine, args| {
        let known = &["headers", "body", "form", "ip", "stream", "socket"];
        let options = Options::new(machine, args, 0, known)?;
        let (stream, socket) =
            (options.boolean(machine, "stream")?, options.boolean(machine, "socket")?);
        Ok(machine.heap.list(vec![Value::Bool(stream), Value::Bool(socket)]))
    }),
];

impl Machine {
    /// Something of Rust's that `http.gs` keeps for a program, until nobody has it any more.
    pub(super) fn kept(&mut self, thing: impl std::any::Any) -> Value {
        let class = match self.serving.reader {
            Some(class) => class,
            None => *self.serving.reader.insert(self.heap.add_permanent(HostClass::hidden("Kept"))),
        };
        Value::Object(self.heap.add(HostObject::new(class, Rc::new(thing))))
    }

    /// A promise of `false` that takes a turn, so that a loop which waits for it lets others go on.
    pub(super) fn nobody(&mut self) -> Value {
        self.ticket(|_, _| Ok(Value::Bool(false))).0
    }

    /// The bytes of a piece. The first says what type they all are, and in a page text is only
    /// text, as it is in a tag.
    fn piece(&mut self, args: Args, value: Value, kind: &mut Option<Rc<str>>) -> Outcome<Vec<u8>> {
        let (own, piece) = content(self, args, value)?;
        if kind.is_none() {
            *kind = own.map(Into::into);
        }
        match value {
            Value::String(text) if kind.as_deref() == Some(PAGE) => {
                let mut out = String::with_capacity(text.len());
                html::escape(&mut out, &text);
                Ok(out.into_bytes())
            }
            _ => Ok(super::bytes_in(piece)),
        }
    }

    fn typed(&mut self, kind: Option<Rc<str>>, bytes: Vec<u8>, later: Option<Value>) -> Value {
        let kind = kind.map_or(Value::Null, |kind| self.heap.string(&*kind));
        let bytes = self.heap.bytes(bytes);
        self.heap.list(vec![kind, bytes, later.unwrap_or(Value::Null)])
    }

    /// The flow of the first argument.
    fn flow(&self, args: Args) -> Arc<Flow> {
        let Value::Object(object) = self.argument(args, 0) else {
            unreachable!("only `streams.gs` calls this")
        };
        object.read::<Reader>().expect("it is one").0.clone()
    }
}

/// Whoever reads, until it is gone.
pub(super) struct Reader(pub Arc<Flow>);

impl Drop for Reader {
    fn drop(&mut self) {
        self.0.leave();
    }
}

/// What is asked for, by the name of the method that does.
fn wanted(machine: &mut Machine, args: Args) -> Outcome<(Want, &'static str)> {
    Ok(match &**machine.string(args, 1)? {
        "read" => (Want::Text, "response.read()"),
        "readBytes" => (Want::Bytes, "response.readBytes()"),
        "readLine" => (Want::Line, "response.readLine()"),
        "message" => (Want::Message, "socket.read()"),
        "readEvent" => (Want::Event, "response.readEvent()"),
        _ => (Want::Rest, "response.finish()"),
    })
}

pub(super) fn value_of(machine: &mut Machine, name: &str, found: Found) -> Outcome {
    Ok(match found {
        Found::Bytes(bytes) => machine.heap.bytes(bytes),
        Found::Text(text) => return machine.text(text),
        Found::Event(event) => {
            let id = event.id.map_or(Value::Null, |id| machine.heap.string(id));
            let pairs = vec![
                ("event".into(), machine.heap.string(event.event)),
                ("data".into(), machine.heap.string(event.data)),
                ("id".into(), id),
            ];
            map_of(machine, pairs)
        }
        Found::Message(Message { is_text: true, bytes }) => {
            return machine.text(String::from_utf8_lossy(&bytes).into_owned());
        }
        Found::Message(Message { bytes, .. }) => machine.heap.bytes(bytes),
        Found::End => Value::Null,
        Found::Trouble(why) => {
            return Err(fault(Kind::System, format!("`{name}` could not go on: {why}")));
        }
    })
}

fn is_piece(value: Value) -> bool {
    match value {
        Value::List(list) => super::has_tags(list),
        _ => matches!(value, Value::Null | Value::String(_) | Value::Html(_) | Value::Bytes(_)),
    }
}

/// What a generator can't give.
fn no_piece(value: Value) -> Box<Fault> {
    let message = format!("{} can't be a piece of an answer", value.described());
    let help = "yield text, a tag, `Bytes`, or a promise of one of them";
    Box::new(Fault::new(Kind::Type, message).with_help(help))
}

/// The second argument, which is the type of the pieces before.
fn kind_in(machine: &Machine, args: Args) -> Option<Rc<str>> {
    match machine.argument(args, 1) {
        Value::String(kind) => Some((&**kind).into()),
        _ => None,
    }
}

/// `out.send(data, options)`: an event as it is sent.
fn event_text(machine: &mut Machine, args: Args) -> Outcome {
    let options = Options::new(machine, args, 1, &["event", "id", "retry"])?;
    let mut out = String::new();
    for name in ["event", "id"] {
        let Some(value) = options.get(machine, name) else { continue };
        let text = match value {
            Value::String(_) | Value::Integer(_) => header_value(args, name, value).ok(),
            _ => None,
        };
        let Some(text) = text else {
            let is_text = matches!(value, Value::String(_));
            return Err(options.refuse(name, "text on one line", value, is_text));
        };
        out.extend([name, ": ", &text, "\n"]);
    }
    match options.get(machine, "retry") {
        None => {}
        Some(Value::Integer(time @ 0..)) => out += &format!("retry: {time}\n"),
        Some(other) => {
            let is_number = matches!(other, Value::Integer(_) | Value::Decimal(_));
            let wanted = "a whole number of milliseconds, 0 or more";
            return Err(options.refuse("retry", wanted, other, is_number));
        }
    }
    let data = match machine.argument(args, 0) {
        Value::String(text) | Value::Html(text) => text.to_string(),
        value => json::text(machine, args, value)?,
    };
    for line in data.replace("\r\n", "\n").split(['\n', '\r']) {
        out.extend(["data: ", line, "\n"]);
    }
    out.push('\n');
    machine.text(out)
}
