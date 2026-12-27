//! `ghost:http`: a server with routes, and `fetch()`.
//!
//! What programs see is written in Ghost, in `http/http.gs`: the classes, the routes and what
//! happens to a request. Here is what that calls. What knows nothing of the program is in the
//! files beside it.

mod body;
mod certificate;
mod client;
mod files;
mod flow;
mod gzip;
mod message;
mod routes;
mod server;
mod socket;
mod sockets;
mod streams;
mod wire;

use super::options::Options;
use super::{Args, json};
use crate::class::Member;
use crate::color::Profile;
use crate::date::Date;
use crate::display;
use crate::fault::{Fault, Kind};
use crate::heap::Marker;
use crate::host::HostClass;
use crate::machine::Machine;
use crate::machine::import::reason;
use crate::machine::wait::Promise;
use crate::ops::{MAX_TEXT, fault};
use crate::value::{Arity, Gc, Key, List, Map, Outcome, Value};
use crate::zone::Zone;
use client::{Question, Url};
use message::Headers;
use routes::{Found, Route, Table};
use server::{Answer, Body, Piece, Reply, Server};
use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::time::Duration;

pub(crate) use server::Job;

/// What is written in Ghost, as one file.
const CODE: &str = concat!(
    include_str!("http/streams.gs"),
    include_str!("http/sockets.gs"),
    include_str!("http/http.gs"),
);

/// The type of a page.
const PAGE: &str = "text/html; charset=utf-8";

pub(super) const PARTS: super::Properties = &[
    ("Route", |machine| machine.http_part("Route")),
    ("listen", |machine| machine.http_part("listen")),
    ("fetch", |machine| machine.http_part("fetch")),
    ("abort", |machine| machine.http_part("abort")),
    ("redirect", |machine| machine.http_part("redirect")),
    ("simulate", |machine| machine.http_part("simulate")),
    ("stream", |machine| machine.http_part("stream")),
    ("events", |machine| machine.http_part("events")),
    ("socket", |machine| machine.http_part("socket")),
    ("connect", |machine| machine.http_part("connect")),
    ("Socket", |machine| machine.http_part("Socket")),
    ("Stream", |machine| machine.http_part("Stream")),
    ("EventStream", |machine| machine.http_part("EventStream")),
    ("Request", |machine| machine.http_part("Request")),
    ("Response", |machine| machine.http_part("Response")),
    ("Upload", |machine| machine.http_part("Upload")),
    ("HttpError", |machine| machine.http_part("HttpError")),
    ("Server", |machine| machine.http_part("Server")),
];

/// How many bytes a request may bring, unless `listen()` is told otherwise.
const MOST: usize = 16 << 20;
/// How long `fetch()` waits for the other side to say something.
const PATIENCE: f64 = 30_000.0;

/// What only the code of `http.gs` can call.
const FUNCTIONS: super::Functions = &[
    ("titleOf", "HttpError", Arity(1, 1), |machine, args| {
        let status = status_in(args, machine.argument(args, 0), 400..=599)?;
        Ok(machine.heap.string(message::title(status)))
    }),
    // Messages
    ("bytesOf", "bytes()", Arity(1, 1), |machine, args| {
        let bytes = content_of(machine, args)?;
        Ok(machine.heap.bytes(bytes))
    }),
    ("textOf", "text()", Arity(1, 1), |machine, args| {
        let bytes = content_of(machine, args)?;
        machine.text(String::from_utf8_lossy(&bytes).into_owned())
    }),
    ("asBytes", "Upload.bytes()", Arity(1, 1), |machine, args| {
        let bytes = bytes_in(machine.argument(args, 0));
        Ok(machine.heap.bytes(bytes))
    }),
    ("asText", "Upload.text()", Arity(1, 1), |machine, args| {
        let bytes = bytes_in(machine.argument(args, 0));
        machine.text(String::from_utf8_lossy(&bytes).into_owned())
    }),
    ("decode", "json()", Arity(1, 1), |machine, args| {
        let text = machine.string(args, 0)?;
        json::read(machine, "json()", &text)
    }),
    ("contentOf", "new Response()", Arity(1, 1), |machine, args| {
        let value = machine.argument(args, 0);
        let (kind, content) = content(machine, args, value)?;
        let kind = kind.map_or(Value::Null, |kind| machine.heap.string(kind));
        Ok(machine.heap.list(vec![kind, content]))
    }),
    ("typeOf", "new Upload()", Arity(1, 1), |machine, args| {
        let name = machine.string(args, 0)?;
        Ok(machine.heap.string(message::kind_of_file(&name)))
    }),
    ("save", "Upload.save()", Arity(2, 2), |machine, args| {
        let path = machine.path(args, 0)?;
        let bytes = bytes_in(machine.argument(args, 1));
        std::fs::write(&path, bytes).map(|()| Value::Null).map_err(|why| {
            let (path, why) = (path.display(), reason(&why));
            fault(Kind::System, format!("`{}` failed: write {path}: {why}", args.name))
        })
    }),
    // Requests
    ("readRequest", "new Request()", Arity(3, 3), read_request),
    ("queryOf", "request.query", Arity(1, 1), |machine, args| {
        let url = machine.string(args, 0)?;
        let query = url.split('#').next().and_then(|url| url.split_once('?'));
        let pairs = message::pairs(query.map_or("", |query| query.1));
        Ok(gathered(machine, pairs))
    }),
    ("cookiesOf", "request.cookies", Arity(1, 1), |machine, args| {
        let text = machine.string(args, 0)?;
        let cookies = message::cookies(&text);
        let cookies = cookies.into_iter().map(|(name, value)| {
            let value = machine.heap.string(value);
            (name, value)
        });
        let cookies = cookies.collect();
        Ok(map_of(machine, cookies))
    }),
    ("formOf", "Request.form()", Arity(3, 3), form_of),
    // Answers
    ("readAnswer", "new Response()", Arity(1, 1), |machine, args| {
        let options = Options::new(machine, args, 0, &["status", "headers"])?;
        let status = match options.get(machine, "status") {
            Some(status) => Value::Integer(status_option(&options, status, 200..=999)?.into()),
            None => Value::Null,
        };
        let headers = headers_in(machine, &options)?;
        let headers = headers_map(machine, headers);
        Ok(map_of(machine, vec![("status".into(), status), ("headers".into(), headers)]))
    }),
    ("setHeader", "Response.header()", Arity(3, 3), |machine, args| {
        let (headers, name) = (machine.map(args, 0)?, machine.string(args, 1)?);
        let name = header_name(args, &name)?;
        let key = key_of(machine, &name);
        match machine.argument(args, 2) {
            Value::Null => drop(headers.remove(&mut machine.heap, key)),
            value => {
                let text = header_value(args, &name, value)?;
                let text = machine.heap.string(text);
                headers.set(&mut machine.heap, key, text);
            }
        }
        Ok(Value::Null)
    }),
    ("cookieLine", "Response.cookie()", Arity(3, 3), cookie_line),
    ("findFile", "Response.file()", Arity(1, 1), |machine, args| {
        let path = machine.path(args, 0)?;
        let is_there = path.is_file();
        Ok(if is_there { machine.heap.string(path.to_string_lossy()) } else { Value::Null })
    }),
    ("findFileIn", "Route.files()", Arity(3, 3), |machine, args| {
        let (folder, path) = (machine.path(args, 0)?, machine.string(args, 1)?);
        let url = machine.string(args, 2)?;
        let (_, path_asked, query) = parted(&url);
        let Some(found) = files::inside(&folder, &path) else {
            return Ok(map_of(machine, Vec::new()));
        };
        // What a page of a folder links to is looked for beside it, so that has to be inside.
        let is_folder = found.ends_with("index.html") && !path.ends_with("index.html");
        let entry = if is_folder && !path_asked.ends_with('/') {
            ("to".into(), machine.heap.string(format!("{path_asked}/{query}")))
        } else {
            ("found".into(), machine.heap.string(found.to_string_lossy()))
        };
        Ok(map_of(machine, vec![entry]))
    }),
    ("readRedirect", "redirect()", Arity(1, 1), |machine, args| {
        let options = Options::new(machine, args, 0, &["status"])?;
        let status = match options.get(machine, "status") {
            Some(status) => Value::Integer(status_option(&options, status, 300..=399)?.into()),
            None => Value::Null,
        };
        Ok(map_of(machine, vec![("status".into(), status)]))
    }),
    ("locationOf", "redirect()", Arity(1, 1), |machine, args| {
        let url = machine.string(args, 0)?;
        Ok(machine.heap.string(client::written(&url)))
    }),
    // Routes
    ("put", "Route.get()", Arity(4, 4), put),
    ("readGroup", "Route.group()", Arity(1, 1), |machine, args| {
        let options = Options::new(machine, args, 0, &["prefix", "middleware"])?;
        let prefix = match options.get(machine, "prefix") {
            None => Value::Null,
            Some(Value::String(prefix)) if prefix.starts_with('/') => {
                machine.heap.string(prefix.trim_end_matches('/'))
            }
            Some(other) => {
                let is_text = matches!(other, Value::String(_));
                return Err(options.refuse(
                    "prefix",
                    "a path that begins with `/`",
                    other,
                    is_text,
                ));
            }
        };
        let middleware = match options.get(machine, "middleware") {
            None => Vec::new(),
            Some(Value::List(list)) => list.snapshot(),
            Some(one) => vec![one],
        };
        if let Some(other) = middleware.iter().find(|value| !is_function(**value)) {
            let wanted = "a function or a list of functions";
            return Err(options.refuse("middleware", wanted, *other, false));
        }
        let middleware = machine.heap.list(middleware);
        Ok(map_of(machine, vec![("prefix".into(), prefix), ("middleware".into(), middleware)]))
    }),
    ("addMiddleware", "Route.middleware()", Arity(3, 3), |machine, args| {
        let (known, given) = (machine.list(args, 0)?, machine.list(args, 1)?);
        if machine.boolean(args, 2)? {
            let message = "`Route.middleware()` is for every request, not for a group";
            let help = "write `Route.group({ middleware: [first] }, () => { … })`";
            return Err(Box::new(Fault::new(Kind::Value, message).with_help(help)));
        }
        let mut all = known.snapshot();
        for (index, value) in given.snapshot().into_iter().enumerate() {
            if !is_function(value) {
                return Err(args.refuse(index, "a function", value));
            }
            // A file that is run again while the program goes on adds nothing.
            if !all.iter().any(|other| crate::ops::same(*other, value)) {
                all.push(value);
            }
        }
        Ok(machine.heap.list(all))
    }),
    ("actionsOf", "Route.resource()", Arity(2, 2), actions_of),
    ("find", "Route.find()", Arity(2, 2), find),
    // Servers
    ("open", "listen()", Arity(2, 2), open),
    ("urlOf", "server.url", Arity(3, 3), |machine, args| {
        let (host, port) = (machine.string(args, 0)?, machine.integer(args, 1)?);
        let (scheme, usual) = if machine.boolean(args, 2)? { ("https", 443) } else { ("http", 80) };
        let host = match &**host {
            "0.0.0.0" | "::" => "localhost".into(),
            host if host.contains(':') && !host.starts_with('[') => format!("[{host}]"),
            host => host.into(),
        };
        let port = if port == usual { String::new() } else { format!(":{port}") };
        Ok(machine.heap.string(format!("{scheme}://{host}{port}")))
    }),
    ("stop", "server.stop()", Arity(1, 1), |machine, args| {
        let number = machine.integer(args, 0)? as u64;
        Ok(machine.close_server(number))
    }),
    ("send", "a request", Arity(4, 4), send),
    ("report", "a request", Arity(1, 1), |machine, args| {
        if let Value::Instance(error) = machine.argument(args, 0) {
            let fault = machine.raised(error).fault.borrow().clone();
            machine.report(fault);
        }
        Ok(Value::Null)
    }),
    ("ask", "fetch()", Arity(2, 2), ask),
];

/// What a machine knows of serving.
#[derive(Default)]
pub(crate) struct Serving {
    /// What is written in Ghost, once a program has asked for any of it.
    parts: Option<Gc<Map>>,
    routes: Table,
    servers: Vec<Server>,
    /// How many there have been.
    count: u64,
    /// The requests that the program has not seen yet.
    pub waiting: VecDeque<Job>,
    /// Those that it is answering.
    open: HashMap<u64, Reply>,
    /// Those whose answers it is still making.
    streams: HashMap<u64, Outgoing>,
    /// The class of what reads an answer that comes in pieces.
    reader: Option<Gc<HostClass>>,
    /// Asked whether to stop.
    pub stop: Option<Box<dyn FnMut() -> bool>>,
    /// What settles once every server is closed because of that.
    ending: Vec<Gc<Promise>>,
}

/// An answer that is still being made.
struct Outgoing {
    pieces: Sender<Piece>,
    /// That of the server, if it doesn't wait for the end of these.
    closing: Option<Arc<AtomicBool>>,
}

impl Serving {
    /// Ends the events of servers that are closed.
    fn end_events(&mut self) {
        let is_closed = |it: &Outgoing| it.closing.as_ref().is_some_and(|it| it.load(Relaxed));
        self.streams.retain(|_, it| !is_closed(it));
    }

    /// Marks what a request can still reach.
    pub fn trace(&self, marker: &mut Marker) {
        marker.mark_all(&self.parts);
        marker.mark_all(&self.ending);
        self.routes.values(&mut |route| {
            marker.value(route.answer);
            marker.mark(route.middleware);
        });
    }

    /// Whether anybody can still ask for something.
    pub fn is_open(&self) -> bool {
        !self.servers.is_empty()
    }

    /// Whether whoever runs the program can end it, which has to be looked at.
    pub fn is_watched(&self) -> bool {
        self.stop.is_some() && (self.is_open() || !self.ending.is_empty())
    }

    /// Hangs up on everybody, as the program is over.
    pub fn close(&mut self) {
        self.waiting.clear();
        self.open.clear();
        self.streams.clear();
        self.ending.clear();
        for server in self.servers.drain(..) {
            server.close();
        }
    }
}

impl Machine {
    /// One of the parts that are written in Ghost, by its name.
    fn http_part(&mut self, name: &str) -> Outcome {
        let parts = match self.serving.parts {
            Some(parts) => parts,
            None => {
                let parts = {
                    let functions =
                        FUNCTIONS.iter().chain(streams::FUNCTIONS).chain(sockets::FUNCTIONS);
                    super::written(self, CODE, functions, &[])?
                };
                self.serving.parts = Some(parts);
                parts
            }
        };
        Ok(super::part(self, parts, name))
    }

    /// Lets the program answer everything that has been asked. What it answers with comes to
    /// [`send`].
    pub fn serve(&mut self, above: usize) -> Outcome<()> {
        while let Some(Job { request, reply }) = self.serving.waiting.pop_front() {
            let serve = self.http_part("serve")?;
            let number = self.waits.number();
            self.serving.open.insert(number, reply);
            let headers = headers_map(self, request.headers);
            let scheme = if request.is_secure { "https" } else { "http" };
            let url = format!("{scheme}://{}{}", request.host, request.target);
            let body = self.heap.bytes(request.body);
            let ip = self.heap.string(request.ip);
            let options =
                vec![("headers".into(), headers), ("body".into(), body), ("ip".into(), ip)];
            let given = [
                Value::Integer(number as i64),
                self.heap.string(request.method),
                self.heap.string(url),
                map_of(self, options),
            ];
            let answer =
                self.call(Args { name: "serve", start: above, count: 0 }, serve, &given)?;
            self.drop_answer(answer);
        }
        Ok(())
    }

    /// Closes a server. The promise is settled once everybody has an answer.
    fn close_server(&mut self, number: u64) -> Value {
        let place = self.serving.servers.iter().position(|server| server.number == number);
        let server = place.map(|place| self.serving.servers.swap_remove(place));
        if let Some(server) = &server {
            server.close();
            self.serving.end_events();
        }
        self.work(
            move || {
                if let Some(server) = server {
                    server.wait();
                }
                Box::new(())
            },
            |_, _| Ok(Value::Null),
        )
    }

    /// Looks whether whoever runs the program wants its servers to stop, which ends it as
    /// soon as everybody has an answer. It answers whether that is now.
    pub fn is_told_to_end(&mut self) -> bool {
        if !self.serving.ending.is_empty() {
            return self.serving.ending.iter().all(|promise| promise.is_settled());
        }
        if !self.serving.stop.as_mut().is_some_and(|stop| stop()) {
            return false;
        }
        let numbers: Vec<_> = self.serving.servers.iter().map(|server| server.number).collect();
        for number in numbers {
            let closed = self.close_server(number);
            let promise = self.promise_in(closed).expect("that is one");
            self.serving.ending.push(promise);
        }
        false
    }

    /// Tells whoever runs the program of a fault that does not stop it.
    pub fn report(&mut self, mut fault: Fault) {
        fault.is_thrown = false;
        crate::explain::explain(&mut fault, &self.sources);
        self.flush();
        let mut usual = (Box::new(std::io::stderr()) as Box<dyn Write>, Profile::Plain.into());
        let (out, look) = self.reports.as_mut().unwrap_or(&mut usual);
        let (text, room) = (fault.render(&self.sources, *look), look.room());
        // There is nobody left to tell if this fails.
        let _ = writeln!(out, "{room}{text}{room}").and_then(|()| out.flush());
    }
}

fn key_of(machine: &mut Machine, name: &str) -> Key {
    Key::new(machine.heap.string(name)).expect("a string is a key")
}

fn map_of(machine: &mut Machine, pairs: Vec<(String, Value)>) -> Value {
    let map = machine.heap.add(Map::default());
    for (name, value) in pairs {
        let name = key_of(machine, &name);
        map.set(&mut machine.heap, name, value);
    }
    Value::Map(map)
}

/// A map of what a query or a form says. Names that end in `[]`, and those that are there
/// more than once, have a list.
fn gathered(machine: &mut Machine, pairs: Vec<(String, String)>) -> Value {
    let pairs = pairs
        .into_iter()
        .map(|(name, value)| (name, machine.heap.string(value)))
        .collect::<Vec<_>>();
    gathered_values(machine, pairs)
}

fn gathered_values(machine: &mut Machine, pairs: Vec<(String, Value)>) -> Value {
    let map = machine.heap.add(Map::default());
    for (name, value) in pairs {
        let (name, is_list) = match name.strip_suffix("[]") {
            Some(name) => (name, true),
            None => (name.as_str(), false),
        };
        let name = key_of(machine, name);
        let value = match map.get(name) {
            Some(Value::List(list)) => {
                list.push(value);
                continue;
            }
            Some(first) => machine.heap.list(vec![first, value]),
            None if is_list => machine.heap.list(vec![value]),
            None => value,
        };
        map.set(&mut machine.heap, name, value);
    }
    Value::Map(map)
}

fn is_function(value: Value) -> bool {
    matches!(value, Value::Function(_) | Value::Native(_))
}

/// The start of an address with its host, the path and the query, whose mark comes with it.
fn parted(url: &str) -> (&str, &str, &str) {
    let url = url.split('#').next().unwrap_or_default();
    let start = url.find("://").map_or(0, |start| start + 3);
    let path = url[start..].find(['/', '?']).map_or(url.len(), |path| start + path);
    let query = url[path..].find('?').map_or(url.len(), |query| path + query);
    (&url[..path], if path == query { "/" } else { &url[path..query] }, &url[query..])
}

// Statuses and headers

fn whole_status(value: Value) -> Option<u16> {
    match value {
        Value::Integer(number) => u16::try_from(number).ok(),
        Value::Decimal(number) => {
            crate::value::whole(number).and_then(|number| u16::try_from(number).ok())
        }
        _ => None,
    }
}

fn status_in(args: Args, value: Value, within: std::ops::RangeInclusive<u16>) -> Outcome<u16> {
    whole_status(value).filter(|status| within.contains(status)).ok_or_else(|| {
        let (low, high, got) = (within.start(), within.end(), display::text(value));
        let name = args.name;
        let message = format!("`{name}` expects a status from {low} to {high}, got {got}");
        fault(Kind::Value, message)
    })
}

fn status_option(
    options: &Options,
    value: Value,
    within: std::ops::RangeInclusive<u16>,
) -> Outcome<u16> {
    whole_status(value).filter(|status| within.contains(status)).ok_or_else(|| {
        let wanted = format!("a number from {} to {}", within.start(), within.end());
        let is_number = matches!(value, Value::Integer(_) | Value::Decimal(_));
        options.refuse("status", &wanted, value, is_number)
    })
}

fn header_name(args: Args, name: &str) -> Outcome<String> {
    if message::is_token(name) {
        return Ok(name.to_ascii_lowercase());
    }
    let message = format!("`{}` can't use {name:?} as the name of a header", args.name);
    Err(fault(Kind::Value, message))
}

/// The value of a header as text. Nothing in it can begin another.
fn header_value(args: Args, name: &str, value: Value) -> Outcome<String> {
    let text = match value {
        Value::String(text) => text.trim().to_owned(),
        Value::Integer(_) | Value::Decimal(_) | Value::Bool(_) => display::text(value),
        _ => {
            let (of, got) = (args.name, value.described());
            let message = format!("`{of}` expects the header `{name}` to be text, got {got}");
            return Err(fault(Kind::Argument, message));
        }
    };
    if text.chars().any(|letter| letter.is_control() && letter != '\t') {
        let message = format!("`{}` can't put an end of line into the header `{name}`", args.name);
        return Err(fault(Kind::Value, message));
    }
    Ok(text)
}

/// The headers in an option, which may have a list for several of one name.
fn headers_in(machine: &mut Machine, options: &Options) -> Outcome<Headers> {
    let args = options.args();
    let mut headers = Vec::new();
    let given = match options.get(machine, "headers") {
        None => return Ok(headers),
        Some(Value::Map(given)) => given,
        Some(other) => return Err(options.refuse("headers", "a map", other, false)),
    };
    for (name, value) in given.snapshot() {
        let name = header_name(args, &display::text(name))?;
        let values = match value {
            Value::Null => continue,
            Value::List(values) => values.snapshot(),
            value => vec![value],
        };
        for value in values {
            headers.push((name.clone(), header_value(args, &name, value)?));
        }
    }
    Ok(headers)
}

/// Headers as programs see them. Those of cookies stay apart, as commas mean something else
/// in them.
fn headers_map(machine: &mut Machine, headers: Headers) -> Value {
    let map = machine.heap.add(Map::default());
    for (name, value) in headers {
        let key = key_of(machine, &name);
        let value = match map.get(key) {
            Some(Value::List(list)) => {
                let value = machine.heap.string(value);
                list.push(value);
                continue;
            }
            Some(Value::String(first)) => {
                let between = if name == "cookie" { "; " } else { ", " };
                machine.heap.string(format!("{}{between}{value}", &**first))
            }
            _ if name == "set-cookie" => {
                let value = machine.heap.string(value);
                machine.heap.list(vec![value])
            }
            _ => machine.heap.string(value),
        };
        map.set(&mut machine.heap, key, value);
    }
    Value::Map(map)
}

// What messages contain

/// The bytes of what [`content`] has made.
fn bytes_in(value: Value) -> Vec<u8> {
    match value {
        Value::String(text) | Value::Html(text) => text.as_bytes().to_vec(),
        Value::Bytes(bytes) => bytes.read().clone(),
        _ => Vec::new(),
    }
}

/// The first two fields of every `Message` of `http.gs`: what is in it, and whether that is
/// the path of a file.
fn content_of(machine: &mut Machine, args: Args) -> Outcome<Vec<u8>> {
    let Value::Instance(message) = machine.argument(args, 0) else {
        unreachable!("the class passes itself")
    };
    match (message.get(0), message.get(1)) {
        (Value::String(path), Value::Bool(true)) => std::fs::read(&**path).map_err(|why| {
            let (name, why) = (args.name, reason(&why));
            fault(Kind::System, format!("`{name}` failed: open {}: {why}", &**path))
        }),
        (Value::Instance(source), _) => {
            let name = args.name;
            Err(Box::new(match &*source.class.body.name {
                "Incoming" | "Pipe" => {
                    let message = format!("`{name}` needs the whole answer, which comes in pieces");
                    let help = "wait for the rest first: `const whole = await response.finish();`";
                    Fault::new(Kind::Type, message).with_help(help)
                }
                _ => {
                    let message =
                        format!("`{name}` can't read an answer that is made while it is sent");
                    Fault::new(Kind::Type, message)
                }
            }))
        }
        (content, _) => Ok(bytes_in(content)),
    }
}

/// What a body is sent as: its type, and text or bytes.
fn content(
    machine: &mut Machine,
    args: Args,
    value: Value,
) -> Outcome<(Option<&'static str>, Value)> {
    Ok(match value {
        Value::Null => (None, Value::Null),
        Value::String(_) => (Some("text/plain; charset=utf-8"), value),
        Value::Html(_) => (Some(PAGE), value),
        Value::Bytes(_) => (Some("application/octet-stream"), value),
        // What `<>…</>` makes.
        Value::List(list) if has_tags(list) => (Some(PAGE), machine.page_of(args, list)?),
        _ => {
            let text = json::text(machine, args, value).map_err(|mut fault| {
                if fault.kind == Kind::Type {
                    let got = value.described();
                    fault.message = format!("{got} can't be sent as an answer");
                    if !matches!(value, Value::List(_) | Value::Map(_) | Value::Set(_)) {
                        let help =
                            "answer text, a tag, a map, a list, `Bytes`, a `Response` or null";
                        fault.help = Some(help.into());
                    }
                }
                fault
            })?;
            let text = machine.text(text)?;
            (Some("application/json"), text)
        }
    })
}

fn has_tags(list: Gc<List>) -> bool {
    list.snapshot().iter().any(|item| matches!(item, Value::Html(_)))
}

/// `new Request(method, url, options)`: its parts, with names.
fn read_request(machine: &mut Machine, args: Args) -> Outcome {
    let (method, url) = (machine.string(args, 0)?, machine.string(args, 1)?);
    if !message::is_token(&method) {
        let message = format!("`{}` can't use {:?} as a method", args.name, &**method);
        return Err(fault(Kind::Value, message));
    }
    let options = Options::new(machine, args, 2, &["headers", "body", "form", "ip"])?;
    let mut headers = headers_in(machine, &options)?;
    let body = body_in(machine, &options, &mut headers)?;
    let url = match &**url {
        path if path.starts_with('/') => format!("http://localhost{path}"),
        whole if whole.contains("://") => whole.to_owned(),
        _ => {
            let message = format!("`{}` expects a path that begins with `/`", args.name);
            return Err(fault(Kind::Value, message));
        }
    };
    let path = message::decoded(parted(&url).1);
    let ip = match options.get(machine, "ip") {
        None => machine.heap.string("127.0.0.1"),
        Some(ip @ Value::String(_)) => ip,
        Some(other) => return Err(options.refuse("ip", "a string", other, false)),
    };
    let parts = vec![
        ("method".into(), machine.heap.string(method.to_ascii_uppercase())),
        ("path".into(), machine.heap.string(path)),
        ("url".into(), machine.heap.string(url)),
        ("ip".into(), ip),
        ("body".into(), body),
        ("headers".into(), headers_map(machine, headers)),
    ];
    Ok(map_of(machine, parts))
}

/// The body in the options of a request, and what the headers say of it.
fn body_in(machine: &mut Machine, options: &Options, headers: &mut Headers) -> Outcome {
    let body = options.get(machine, "body");
    let Some(form) = options.get(machine, "form") else {
        let (kind, body) = content(machine, options.args(), body.unwrap_or(Value::Null))?;
        say_kind(headers, kind.filter(|_| !matches!(body, Value::Bytes(_))));
        return Ok(body);
    };
    if let Some(body) = body {
        return Err(options.refuse("body", "left out beside `form`", body, true));
    }
    let Value::Map(form) = form else {
        return Err(options.refuse("form", "a map", form, false));
    };
    let mut fields = Vec::new();
    for (name, value) in form.snapshot() {
        let name = display::text(name);
        let values = match value {
            Value::Null => continue,
            Value::List(values) => values.snapshot(),
            value => vec![value],
        };
        for value in values {
            fields.push((name.clone(), value));
        }
    }
    let is_upload = |value: &Value| matches!(value, Value::Instance(it) if machine.is_upload(it));
    if fields.iter().any(|(_, value)| is_upload(value)) {
        return multipart(machine, options, fields, headers);
    }
    let mut out = String::new();
    for (name, value) in fields {
        let text = field_text(options, &name, value)?;
        if !out.is_empty() {
            out.push('&');
        }
        super::url::encode(&mut out, &name);
        out.push('=');
        super::url::encode(&mut out, &text);
    }
    say_kind(headers, Some("application/x-www-form-urlencoded"));
    machine.text(out)
}

fn say_kind(headers: &mut Headers, kind: Option<&str>) {
    if let Some(kind) = kind
        && message::values(headers, "content-type").next().is_none()
    {
        headers.push(("content-type".into(), kind.into()));
    }
}

fn field_text(options: &Options, name: &str, value: Value) -> Outcome<String> {
    match value {
        Value::String(text) => Ok(text.to_string()),
        Value::Bool(_) | Value::Integer(_) | Value::Decimal(_) | Value::Date(_) => {
            Ok(display::text(value))
        }
        other => {
            let wanted = "text, a number, a boolean, a date, an `Upload` or a list of these";
            Err(options.refuse(&format!("form.{name}"), wanted, other, false))
        }
    }
}

impl Machine {
    fn is_upload(&self, instance: &crate::value::Instance) -> bool {
        let Some(parts) = self.serving.parts else { return false };
        parts.snapshot().iter().any(|(name, value)| {
            matches!((name, value), (Value::String(name), Value::Class(class))
                if &***name == "Upload" && instance.class.kinds.contains(&class.body))
        })
    }
}

/// A form with files, whose parts are kept apart by a line that is in none of them.
fn multipart(
    machine: &mut Machine,
    options: &Options,
    fields: Vec<(String, Value)>,
    headers: &mut Headers,
) -> Outcome {
    let quoted = |text: &str| text.replace('"', "%22").replace('\r', "%0D").replace('\n', "%0A");
    let mut parts = Vec::new();
    for (name, value) in fields {
        let mut part = format!("Content-Disposition: form-data; name=\"{}\"", quoted(&name));
        let content = match value {
            Value::Instance(upload) => {
                // The fields of an `Upload` of `http.gs`, in order.
                let [file, kind, content] = [0, 1, 2].map(|place| upload.get(place));
                let args = options.args();
                let kind = header_value(args, "content-type", kind)?;
                let file = quoted(&display::text(file));
                part += &format!("; filename=\"{file}\"\r\nContent-Type: {kind}");
                bytes_in(content)
            }
            value => field_text(options, &name, value)?.into_bytes(),
        };
        parts.push([part.as_bytes(), b"\r\n\r\n", &content].concat());
    }
    let mut number = 0_u64;
    let mark = loop {
        let mark = format!("----ghost{number:016x}");
        let is_in = |part: &Vec<u8>| message::seek(part, mark.as_bytes()).is_some();
        if !parts.iter().any(is_in) {
            break mark;
        }
        number += 1;
    };
    let mut body = Vec::new();
    for part in parts {
        body.extend([b"--", mark.as_bytes(), b"\r\n", &part, b"\r\n"].concat());
    }
    body.extend([b"--", mark.as_bytes(), b"--\r\n"].concat());
    if body.len() > MAX_TEXT {
        return Err(super::bytes::too_long());
    }
    headers.retain(|header| header.0 != "content-type");
    say_kind(headers, Some(&format!("multipart/form-data; boundary={mark}")));
    Ok(machine.heap.bytes(body))
}

/// `request.form()`: what a form has sent. The function that makes files comes last.
fn form_of(machine: &mut Machine, args: Args) -> Outcome {
    let kind = machine.string(args, 1)?;
    let bytes = content_of(machine, args)?;
    match kind.split(';').next().unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "multipart/form-data" => {}
        "" | "application/x-www-form-urlencoded" => {
            let pairs = message::pairs(&String::from_utf8_lossy(&bytes));
            return Ok(gathered(machine, pairs));
        }
        // Whatever this is, no form has sent it.
        _ => return Ok(map_of(machine, Vec::new())),
    }
    let fields = message::fields(&bytes, &kind).ok_or_else(|| {
        fault(Kind::Value, format!("`{}` can't read this form: a part of it is missing", args.name))
    })?;
    let make = machine.argument(args, 2);
    let held = machine.hold(Vec::new());
    let mut names = Vec::new();
    for field in fields {
        let value = match field.file {
            // A field for a file that nobody has chosen one for.
            Some(file) if file.is_empty() && field.content.is_empty() => continue,
            Some(file) => {
                let kind = match field.kind {
                    Some(kind) => machine.heap.string(kind),
                    None => Value::Null,
                };
                let given = [machine.heap.string(file), machine.heap.bytes(field.content), kind];
                machine.call(args, make, &given)?
            }
            None => machine.heap.string(String::from_utf8_lossy(&field.content).into_owned()),
        };
        held.push(value);
        names.push(field.name);
    }
    let pairs = names.into_iter().zip(held.snapshot()).collect();
    machine.held.pop();
    Ok(gathered_values(machine, pairs))
}

/// `response.cookie(name, value, options)`: the header that sets one.
fn cookie_line(machine: &mut Machine, args: Args) -> Outcome {
    const KNOWN: &[&str] =
        &["maxAge", "expires", "path", "domain", "httpOnly", "secure", "sameSite"];
    let name = machine.string(args, 0)?;
    if !message::is_token(&name) {
        let message = format!("`{}` can't use {:?} as the name of a cookie", args.name, &**name);
        return Err(fault(Kind::Value, message));
    }
    let options = Options::new(machine, args, 2, KNOWN)?;
    let mut line = format!("{}=", &**name);
    let is_kept = match machine.argument(args, 1) {
        Value::Null => false,
        value => {
            super::url::encode(&mut line, &display::text(value));
            true
        }
    };
    for (option, usual) in [("path", Some("/")), ("domain", None)] {
        let text = match options.get(machine, option) {
            None => usual.map(str::to_owned),
            Some(Value::String(text))
                if !text.contains([';', ',']) && !text.contains(char::is_control) =>
            {
                Some(text.to_string())
            }
            Some(other) => {
                let is_text = matches!(other, Value::String(_));
                return Err(options.refuse(option, "a string without `;`", other, is_text));
            }
        };
        if let Some(text) = text {
            line += &format!("; {}={text}", if option == "path" { "Path" } else { "Domain" });
        }
    }
    if !is_kept {
        line += "; Max-Age=0";
    } else if let Some(age) = options.get(machine, "maxAge") {
        let seconds = match age {
            Value::Integer(_) | Value::Decimal(_) => crate::ops::decimal(age),
            Value::Duration(age) => {
                let later = Date::now().and_then(|now| Some((now.add(&age, 1)?.seconds(), now)));
                later.map_or(f64::NAN, |(later, now)| (later - now.seconds()) as f64)
            }
            _ => f64::NAN,
        };
        if !seconds.is_finite() {
            return Err(options.refuse("maxAge", "a number of seconds or a duration", age, false));
        }
        line += &format!("; Max-Age={}", seconds.trunc() as i64);
    }
    match options.get(machine, "expires") {
        None => {}
        Some(Value::Date(date)) => {
            let date = date.moved(Zone::Utc).as_ref().map(server::written);
            line += &format!("; Expires={}", date.unwrap_or_default());
        }
        Some(other) => return Err(options.refuse("expires", "a date", other, false)),
    }
    let choices = [("lax", "Lax"), ("strict", "Strict"), ("none", "None")];
    let site = options.choice(machine, "sameSite", &choices)?.unwrap_or("Lax");
    if options.boolean_or(machine, "httpOnly", true)? {
        line += "; HttpOnly";
    }
    // Browsers take no other that is for every site.
    if options.boolean_or(machine, "secure", site == "None")? {
        line += "; Secure";
    }
    line += &format!("; SameSite={site}");
    Ok(machine.heap.string(line))
}

// Routes

/// Remembers what answers a path.
fn put(machine: &mut Machine, mut args: Args) -> Outcome {
    let (method, path) = (machine.string(args, 0)?, machine.string(args, 1)?);
    let middleware = machine.list(args, 3)?;
    let (method, name) = match &**method {
        "GET" => ("GET", "Route.get()"),
        "POST" => ("POST", "Route.post()"),
        "PUT" => ("PUT", "Route.put()"),
        "PATCH" => ("PATCH", "Route.patch()"),
        "DELETE" => ("DELETE", "Route.delete()"),
        _ => ("OPTIONS", "Route.options()"),
    };
    args.name = name;
    let answer = machine.argument(args, 2);
    let route = Route { method, answer, middleware, names: Vec::new(), takes_rest: false };
    match machine.serving.routes.add(&path, route) {
        Ok(old) => {
            if let Some(old) = old {
                machine.heap.lose(old.answer);
                machine.heap.lose_object(old.middleware);
            }
            Ok(Value::Null)
        }
        Err(why) => {
            let message = format!("`{name}` can't use the path `{}`", &**path);
            Err(Box::new(Fault::new(Kind::Value, message).with_help(why)))
        }
    }
}

/// `Route.resource(path, controller)`: a method, the end of a path and a function for each
/// of the usual actions that a class has.
fn actions_of(machine: &mut Machine, args: Args) -> Outcome {
    // `create` before `show`, for whoever reads them.
    const ACTIONS: [(&str, &str, &str); 8] = [
        ("index", "GET", ""),
        ("create", "GET", "/create"),
        ("store", "POST", ""),
        ("show", "GET", "/{id}"),
        ("edit", "GET", "/{id}/edit"),
        ("update", "PUT", "/{id}"),
        ("update", "PATCH", "/{id}"),
        ("destroy", "DELETE", "/{id}"),
    ];
    let Value::Class(class) = machine.argument(args, 1) else {
        return Err(args.refuse(1, "a class", machine.argument(args, 1)));
    };
    let mut found = Vec::new();
    for (name, method, end) in ACTIONS {
        let member = machine.names.find(name).and_then(|name| class.statics.get(&name));
        let Some(&Member::Method { function, by }) = member else { continue };
        if by.private {
            continue;
        }
        let answer = machine.bind(function, Value::Class(class));
        let (method, end) = (machine.heap.string(method), machine.heap.string(end));
        found.push(machine.heap.list(vec![method, end, answer]));
    }
    if found.is_empty() {
        let message = format!("`{}` has nothing that answers a request", class.body.name);
        let help = "give it static methods: `index`, `create`, `store`, `show`, `edit`, `update` \
                    or `destroy`";
        return Err(Box::new(Fault::new(Kind::Value, message).with_help(help)));
    }
    Ok(machine.heap.list(found))
}

/// What there is for a request: what answers it, another path, or the methods there are.
fn find(machine: &mut Machine, args: Args) -> Outcome {
    let (method, url) = (machine.string(args, 0)?, machine.string(args, 1)?);
    let (_, path, query) = parted(&url);

    let status = |machine: &mut Machine, status: i64| {
        map_of(machine, vec![("status".into(), Value::Integer(status))])
    };
    let parts: Vec<_> = path.split('/').skip(1).map(message::decoded).collect();
    // Escaped, these would lead anywhere once they are put into the path of a file.
    let leads_up = |part: &String| {
        part.contains('\0')
            || part.contains(['/', '\\']) && part.split(['/', '\\']).any(|it| it == "..")
    };
    let is_up = |raw: &str| raw != ".." && message::decoded(raw) == "..";
    if parts.iter().any(leads_up) || path.split('/').any(is_up) {
        return Ok(status(machine, 400));
    }
    let tidied = message::tidied(path);
    let mut asked: Vec<_> = tidied[1..].split('/').map(message::decoded).collect();
    let ends_open = asked.last().is_some_and(String::is_empty);
    if ends_open {
        asked.pop();
    }
    let found = machine.serving.routes.find(&method, &asked);
    // Only for a folder with files does it matter how an address ends.
    let keeps_end = matches!(&found, Found::Route(route, _) if route.takes_rest);
    let end = if ends_open && !keeps_end && tidied != "/" { 1 } else { 0 };
    let tidied = tidied[..tidied.len() - end].to_owned();
    match found {
        // Each page has one address.
        Found::Route(..) | Found::Others(_) if tidied != path => {
            let to = machine.heap.string(tidied + query);
            Ok(map_of(machine, vec![("to".into(), to)]))
        }
        Found::Route(route, values) => {
            let Route { answer, middleware, names, .. } = route.clone();
            let strings = |machine: &mut Machine, texts: Vec<String>| {
                let texts = texts.into_iter().map(|text| machine.heap.string(text)).collect();
                machine.heap.list(texts)
            };
            let found = vec![
                ("answer".into(), answer),
                ("middleware".into(), Value::List(middleware)),
                ("names".into(), strings(machine, names)),
                ("values".into(), strings(machine, values)),
            ];
            Ok(map_of(machine, found))
        }
        Found::Others(mut methods) => {
            if methods.contains(&"GET") {
                methods.push("HEAD");
            }
            if !methods.contains(&"OPTIONS") {
                methods.push("OPTIONS");
            }
            let methods = machine.heap.string(methods.join(", "));
            Ok(map_of(machine, vec![("allow".into(), methods)]))
        }
        Found::Nothing => Ok(status(machine, 404)),
    }
}

// Servers

/// The certificate in the options of `listen()`, which takes two files.
fn certificate_in(
    machine: &mut Machine,
    options: &Options,
) -> Outcome<Option<Arc<certificate::Certificate>>> {
    let name = options.args().name;
    let mut paths = Vec::new();
    for option in ["certificate", "key"] {
        match options.get(machine, option) {
            None => {}
            Some(Value::String(path)) => paths.push(machine.path_of(&path)),
            Some(other) => {
                return Err(options.refuse(option, "the path of a file", other, false));
            }
        }
    }
    let Ok([certificate, key]) = <[_; 2]>::try_from(paths) else {
        if options.get(machine, "certificate").or(options.get(machine, "key")).is_none() {
            return Ok(None);
        }
        let message = format!("`{name}` needs both `certificate` and `key`");
        return Err(fault(Kind::Argument, message));
    };
    certificate::Certificate::read(certificate, key)
        .map(|found| Some(Arc::new(found)))
        .map_err(|why| fault(Kind::System, format!("`{name}` failed: {why}")))
}

/// `http.listen(port, options)`: opens a server, and answers its host, port and number.
fn open(machine: &mut Machine, args: Args) -> Outcome {
    let name = args.name;
    let port = machine.integer(args, 0)?;
    let Ok(port) = u16::try_from(port) else {
        let message = format!("`{name}` expects a port from 0 to 65535, got {port}");
        return Err(fault(Kind::Value, message));
    };
    let options =
        Options::new(machine, args, 1, &["host", "maxBody", "compress", "certificate", "key"])?;
    let host = match options.get(machine, "host") {
        None => "localhost".to_owned(),
        Some(Value::String(host)) => host.to_string(),
        Some(other) => return Err(options.refuse("host", "a string", other, false)),
    };
    let most = match options.get(machine, "maxBody") {
        None => MOST,
        Some(Value::Integer(most)) if (0..=MAX_TEXT as i64).contains(&most) => most as usize,
        Some(other) => {
            let wanted = format!("a number of bytes up to {MAX_TEXT}");
            let is_number = matches!(other, Value::Integer(_) | Value::Decimal(_));
            return Err(options.refuse("maxBody", &wanted, other, is_number));
        }
    };
    let packs = options.boolean_or(machine, "compress", true)?;
    let certificate = certificate_in(machine, &options)?;
    machine.serving.count += 1;
    let number = machine.serving.count;
    let jobs = machine.waits.sender();
    let is_secure = certificate.is_some();
    let rules = server::Rules { most, packs, certificate };
    let (server, port) = Server::open(&host, port, rules, number, jobs).map_err(|why| {
        let why = reason(&why);
        fault(Kind::System, format!("`{name}` could not listen on port {port}: {why}"))
    })?;
    machine.serving.servers.push(server);
    let host = machine.heap.string(host);
    let number = Value::Integer(number as i64);
    Ok(machine.heap.list(vec![host, Value::Integer(port.into()), number, Value::Bool(is_secure)]))
}

/// The headers of an answer as they are sent.
fn headers_of(given: Gc<Map>) -> Headers {
    let mut headers = Vec::new();
    for (name, value) in given.snapshot() {
        // The map is the program's, which may have put anything into it.
        let name = display::text(name);
        let values = match value {
            Value::List(values) => values.snapshot(),
            value => vec![value],
        };
        for value in values {
            let text = display::text(value);
            if message::is_token(&name) && !text.contains(char::is_control) {
                headers.push((name.clone(), text));
            }
        }
    }
    headers
}

/// Hands the answer to a request to the thread that waits for it.
fn send(machine: &mut Machine, args: Args) -> Outcome {
    let number = machine.integer(args, 0)? as u64;
    let Some(reply) = machine.serving.open.remove(&number) else { return Ok(Value::Null) };
    let Value::Instance(response) = machine.argument(args, 1) else {
        unreachable!("the class passes itself")
    };
    let status = whole_status(machine.argument(args, 2)).unwrap_or(500);
    let headers = headers_of(machine.map(args, 3)?);
    let body = match (response.get(0), response.get(1)) {
        (Value::String(path), Value::Bool(true)) => Body::File(Path::new(&**path).into()),
        (content, _) => Body::Bytes(bytes_in(content)),
    };
    // The client may have left.
    let _ = reply.to.send(Answer { status, headers, body });
    Ok(Value::Null)
}

/// The address that is asked, with the `query` of the options.
fn url_in(
    machine: &mut Machine,
    args: Args,
    options: &Options,
    text: &str,
    read: fn(&str) -> Result<Url, &'static str>,
) -> Outcome<Url> {
    let mut address = text.to_owned();
    if let Some(query) = options.get(machine, "query") {
        let Value::Map(query) = query else {
            return Err(options.refuse("query", "a map", query, false));
        };
        let (start, end) = address.split_at(address.find('#').unwrap_or(address.len()));
        let mut whole = start.to_owned();
        let mark = if whole.contains('?') { '&' } else { '?' };
        super::url::write_query(&mut whole, options, query, mark)?;
        address = whole + end;
    }
    read(&address).map_err(|why| {
        let message = format!("`{}` can't use the address `{address}`", args.name);
        Box::new(Fault::new(Kind::Value, message).with_help(why))
    })
}

/// How long the other side may say nothing.
fn patience_in(machine: &mut Machine, options: &Options) -> Outcome<Duration> {
    let timeout = options.decimal(machine, "timeout")?.unwrap_or(PATIENCE);
    let patience = Duration::try_from_secs_f64(timeout / 1000.0).ok();
    patience.filter(|patience| !patience.is_zero()).ok_or_else(|| {
        let value = options.get(machine, "timeout").unwrap_or(Value::Null);
        options.refuse("timeout", "milliseconds, more than zero", value, true)
    })
}

/// `fetch(url, options)`: a promise of the status, the headers and the body of an answer.
fn ask(machine: &mut Machine, args: Args) -> Outcome {
    const KNOWN: &[&str] =
        &["method", "headers", "query", "body", "form", "timeout", "follow", "stream"];
    let name = args.name;
    let text = machine.string(args, 0)?;
    let options = Options::new(machine, args, 1, KNOWN)?;
    let url = url_in(machine, args, &options, &text, Url::read)?;
    let mut headers = headers_in(machine, &options)?;
    let body = body_in(machine, &options, &mut headers)?;
    let method = match options.get(machine, "method") {
        None if matches!(body, Value::Null) => "GET".into(),
        None => "POST".into(),
        Some(Value::String(method)) if message::is_token(&method) => method.to_ascii_uppercase(),
        Some(other) => {
            let is_text = matches!(other, Value::String(_));
            return Err(options.refuse("method", "one such as \"GET\"", other, is_text));
        }
    };
    let patience = patience_in(machine, &options)?;
    let follows = options.boolean_or(machine, "follow", true)?;
    let flow = options.boolean(machine, "stream")?.then(Arc::<flow::Flow>::default);
    let asker = Arc::new(());
    let question = Question {
        method,
        url,
        headers,
        body: bytes_in(body),
        patience,
        follows,
        asker: Arc::downgrade(&asker),
        flow: flow.clone(),
    };
    // Whatever becomes of the promise, nobody reads any more once this is gone.
    let reader = flow.map(streams::Reader);
    let shown = text.split(['?', '#']).next().unwrap_or_default().to_owned();
    let answer = machine.work(
        move || Box::new(client::ask(question)),
        move |machine, found| {
            // It has been wanted until now.
            drop(asker);
            let found = found.downcast::<Result<client::Reply, String>>();
            let reply = found.expect("that is what it answers").map_err(|why| {
                fault(Kind::System, format!("`{name}` could not get `{shown}`: {why}"))
            })?;
            let headers = headers_map(machine, reply.headers);
            let body = machine.heap.bytes(reply.body);
            let status = Value::Integer(reply.status.into());
            let reader = reader.map_or(Value::Null, |reader| machine.kept(reader));
            Ok(machine.heap.list(vec![status, headers, body, reader]))
        },
    );
    Ok(answer)
}
