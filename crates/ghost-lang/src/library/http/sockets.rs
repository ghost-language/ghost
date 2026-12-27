//! What `sockets.gs` calls.

use super::client::{self, Question, Url};
use super::server::{Answer, Body};
use super::socket::{self, Line, MOST_REASON, Message, NORMAL};
use super::streams::value_of;
use super::{Args, content, headers_in, headers_of, patience_in, url_in};
use crate::fault::Kind;
use crate::library::Functions;
use crate::library::options::Options;
use crate::machine::Machine;
use crate::ops::fault;
use crate::value::{Arity, Outcome, Value};
use std::rc::Rc;
use std::sync::Arc;

pub(super) const FUNCTIONS: Functions = &[
    ("readSocket", "socket()", Arity(1, 1), |machine, args| {
        let options = Options::new(machine, args, 0, &["protocols", "origins"])?;
        let protocols = names_in(machine, &options, "protocols", "chat")?;
        let origins = names_in(machine, &options, "origins", "https://example.com")?;
        let both = [protocols, origins].map(|names| {
            let names = names.into_iter().map(|name| machine.heap.string(name)).collect();
            machine.heap.list(names)
        });
        Ok(machine.heap.list(both.into()))
    }),
    // What speaks against a request for a socket, as a status and why, or its protocol.
    ("greet", "a request", Arity(2, 2), |machine, args| {
        let headers = headers_of(machine.map(args, 0)?);
        let [protocols, origins] = given_names(machine.argument(args, 1));
        let refusal = match socket::refusal(&headers) {
            None if !socket::is_welcome(&headers, &origins) => {
                Some((403, "A page from somewhere else can't use this web socket"))
            }
            refusal => refusal,
        };
        let protocol = socket::protocol(&headers, &protocols);
        let (status, text) = match refusal {
            Some((status, why)) => (Value::Integer(status.into()), machine.heap.string(why)),
            None => (
                Value::Null,
                protocol.map_or(Value::Null, |protocol| machine.heap.string(protocol)),
            ),
        };
        Ok(machine.heap.list(vec![status, text]))
    }),
    // Answers a request with a socket, whose side here is the answer.
    ("welcome", "a request", Arity(4, 4), |machine, args| {
        let number = machine.integer(args, 0)? as u64;
        let asked = headers_of(machine.map(args, 1)?);
        let mut headers = headers_of(machine.map(args, 2)?);
        let mut put = |name: &str, value: String| {
            headers.retain(|header| header.0 != name);
            headers.push((name.into(), value));
        };
        let key = super::message::values(&asked, "sec-websocket-key").next().unwrap_or_default();
        put("upgrade", "websocket".into());
        put("sec-websocket-accept", socket::answer_to(key));
        if let Value::String(protocol) = machine.argument(args, 3) {
            put("sec-websocket-protocol", protocol.to_string());
        }
        let (line, talk) = Line::new();
        if let Some(reply) = machine.serving.open.remove(&number) {
            // If this fails the client has left, and nobody has the other end.
            let _ = reply.to.send(Answer { status: 101, headers, body: Body::Talk(talk) });
        }
        Ok(machine.kept(line))
    }),
    // Says in the headers of a request what a browser would.
    ("askForSocket", "simulate()", Arity(1, 1), |machine, args| {
        let headers = machine.map(args, 0)?;
        for (name, value) in [
            ("connection", "Upgrade"),
            ("upgrade", "websocket"),
            ("sec-websocket-version", "13"),
            ("sec-websocket-key", &socket::key()),
        ] {
            let (name, value) = (super::key_of(machine, name), machine.heap.string(value));
            headers.set(&mut machine.heap, name, value);
        }
        Ok(Value::Null)
    }),
    ("join", "connect()", Arity(2, 2), join),
    // Messages
    ("takeMessage", "socket.read()", Arity(1, 1), |machine, args| {
        let line = machine.line(args);
        if let Some(found) = line.take() {
            return value_of(machine, args.name, found);
        }
        let name = args.name;
        let (promise, ticket) = machine.ticket(move |machine, found| match found.downcast() {
            Ok(found) => value_of(machine, name, *found),
            Err(_) => Ok(Value::Null),
        });
        line.wait(ticket);
        Ok(promise)
    }),
    ("sendMessage", "socket.send()", Arity(2, 2), |machine, args| {
        let message = message_in(machine, args, 1)?;
        let line = machine.line(args);
        if !line.is_open() {
            return Ok(machine.nobody());
        }
        let (promise, ticket) =
            machine.ticket(|_, found| Ok(Value::Bool(matches!(found.downcast_ref(), Some(true)))));
        line.send(message, ticket);
        Ok(promise)
    }),
    // One as it stands in a flow.
    ("packMessage", "socket.send()", Arity(1, 1), |machine, args| {
        let message = message_in(machine, args, 0)?;
        Ok(machine.heap.bytes(message.packed()))
    }),
    ("somebody", "socket.send()", Arity(0, 0), |machine, _| {
        Ok(machine.ticket(|_, _| Ok(Value::Bool(true))).0)
    }),
    // The status and the reason, or null while it is open.
    ("endOf", "socket.status", Arity(1, 1), |machine, args| {
        let Some((status, reason)) = machine.line(args).why() else { return Ok(Value::Null) };
        let reason = machine.heap.string(reason);
        Ok(machine.heap.list(vec![Value::Integer(status.into()), reason]))
    }),
    ("untilOver", "socket.untilClosed()", Arity(1, 1), |machine, args| {
        let (promise, ticket) = machine.ticket(|_, _| Ok(Value::Null));
        machine.line(args).until_over(ticket);
        Ok(promise)
    }),
    // Whether a program may end one with this status and reason.
    ("checkEnd", "socket.stop()", Arity(2, 2), |machine, args| {
        let status = machine.integer(args, 0)?;
        if status != NORMAL.into() && !(3000..=4999).contains(&status) {
            let wanted = format!("{NORMAL} or a status from 3000 to 4999");
            let message = format!("`{}` expects {wanted}, got {status}", args.name);
            return Err(fault(Kind::Value, message));
        }
        if machine.string(args, 1)?.len() > MOST_REASON {
            let message =
                format!("`{}` can't give a reason of more than {MOST_REASON} bytes", args.name);
            return Err(fault(Kind::Value, message));
        }
        Ok(Value::Null)
    }),
    ("closeLine", "socket.stop()", Arity(3, 3), |machine, args| {
        let (status, reason) = (machine.integer(args, 1)?, machine.string(args, 2)?);
        machine.line(args).close(status as u16, &reason);
        Ok(Value::Null)
    }),
];

impl Machine {
    /// The connection of the first argument.
    fn line(&self, args: Args) -> Rc<Line> {
        let Value::Object(object) = self.argument(args, 0) else {
            unreachable!("only `sockets.gs` calls this")
        };
        object.read::<Line>().expect("it is one")
    }
}

/// What is sent as one message: text and bytes as they are, and anything else as JSON.
fn message_in(machine: &mut Machine, args: Args, place: usize) -> Outcome<Message> {
    let value = machine.argument(args, place);
    if matches!(value, Value::Null) {
        return Err(args.refuse(0, "a message", value));
    }
    let (_, piece) = content(machine, args, value)?;
    let is_text = !matches!(piece, Value::Bytes(_));
    Ok(Message { is_text, bytes: super::bytes_in(piece) })
}

/// The two lists that `readSocket` has made.
fn given_names(value: Value) -> [Vec<String>; 2] {
    let strings = |value: Option<Value>| match value {
        Some(Value::List(list)) => list.snapshot().into_iter().map(crate::display::text).collect(),
        _ => Vec::new(),
    };
    let Value::List(both) = value else { return Default::default() };
    let mut both = both.snapshot().into_iter();
    [strings(both.next()), strings(both.next())]
}

/// An option that is a list of words, such as `one`.
fn names_in(
    machine: &mut Machine,
    options: &Options,
    name: &'static str,
    one: &str,
) -> Outcome<Vec<String>> {
    let Some(value) = options.get(machine, name) else { return Ok(Vec::new()) };
    let wanted = format!("a list of strings, such as [\"{one}\"]");
    let refuse = |value| options.refuse(name, &wanted, value, false);
    let Value::List(list) = value else { return Err(refuse(value)) };
    let name = |value| match value {
        Value::String(text)
            if !text.is_empty() && !text.contains(|it: char| it.is_control() || it == ',') =>
        {
            Ok(text.to_string())
        }
        _ => Err(refuse(value)),
    };
    list.snapshot().into_iter().map(name).collect()
}

/// `connect(url, options)`: a promise of the connection and its protocol.
fn join(machine: &mut Machine, args: Args) -> Outcome {
    let name = args.name;
    let text = machine.string(args, 0)?;
    let options = Options::new(machine, args, 1, &["headers", "query", "protocols", "timeout"])?;
    let url = url_in(machine, args, &options, &text, Url::of_socket)?;
    let mut headers = headers_in(machine, &options)?;
    let protocols = names_in(machine, &options, "protocols", "chat")?;
    if !protocols.is_empty() {
        headers.push(("sec-websocket-protocol".into(), protocols.join(", ")));
    }
    let patience = patience_in(machine, &options)?;
    let asker = Arc::new(());
    let question = Question {
        method: "GET".into(),
        url,
        headers,
        body: Vec::new(),
        patience,
        follows: false,
        asker: Arc::downgrade(&asker),
        flow: None,
    };
    let (line, talk) = Line::new();
    let shown = text.split(['?', '#']).next().unwrap_or_default().to_owned();
    let (promise, ticket) = machine.ticket(move |machine, found| {
        drop(asker);
        let answer = found.downcast::<Result<super::message::Headers, String>>();
        let answer = answer.map_or_else(|_| Err("it was stopped".into()), |answer| *answer);
        let headers = answer.map_err(|why| {
            fault(Kind::System, format!("`{name}` could not reach `{shown}`: {why}"))
        })?;
        let protocol = super::message::values(&headers, "sec-websocket-protocol").next();
        let protocol = protocol.map_or(Value::Null, |protocol| machine.heap.string(protocol));
        let line = machine.kept(line);
        Ok(machine.heap.list(vec![line, protocol]))
    });
    std::thread::spawn(move || client::join(question, talk, |answer| ticket.answer(answer)));
    Ok(promise)
}
