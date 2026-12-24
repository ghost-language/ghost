//! `ghost:http`: a server small enough to need nothing but the standard library.
//!
//! Each connection has a thread that only reads requests and writes answers. The
//! program runs on the thread that called `http.listen()` and on no other, one
//! handler after another. While one waits for a promise the others go on.

use super::Args;
use crate::date::{Civil, Date};
use crate::fault::{Fault, Kind};
use crate::heap::Marker;
use crate::machine::import::reason;
use crate::machine::wait::{Arrival, Page, Promise};
use crate::machine::{Machine, stopped};
use crate::ops::{MAX_TEXT, fault};
use crate::value::{Arity, Gc, Key, Map, Outcome, Value};
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

/// How long the server may take to notice that it should stop.
const NAP: Duration = Duration::from_millis(20);
/// How long an idle connection may take to notice that the server has stopped.
const IDLE: Duration = Duration::from_millis(250);
/// How long a client may leave a request unfinished, or an answer unread.
const PATIENCE: Duration = Duration::from_secs(30);
/// How many connections are served at once. Others wait their turn.
const MAX_CONNECTIONS: usize = 512;
/// The most bytes a request may have before its body.
const MAX_HEAD: usize = 1 << 20;

pub(super) const METHODS: super::Functions = &[
    ("handle", "http.handle()", Arity(2, 2), |machine, args| {
        let path = machine.string(args, 0)?;
        let handler = machine.function(args, 1)?;
        let name = args.name;
        if path.is_empty() {
            return Err(fault(
                Kind::Value,
                format!("`{name}` expects a path, got an empty string"),
            ));
        }
        if machine.serving.route(&path).is_some() {
            let message = format!("`{name}` was already given a function for `{}`", &**path);
            return Err(fault(Kind::Value, message));
        }
        machine.serving.routes.push(((**path).into(), handler));
        Ok(Value::Null)
    }),
    ("listen", "http.listen()", Arity(1, 2), listen),
];

/// What a machine knows of serving.
#[derive(Default)]
pub(crate) struct Serving {
    /// The paths that have a function. One that ends in `/` stands for all that
    /// begin with it, and one that begins with a host is only for that one.
    routes: Vec<(String, Value)>,
    /// The requests that no handler has seen yet.
    pub waiting: VecDeque<Job>,
    /// Those whose handler is waiting for something.
    open: Vec<Open>,
    /// Asked whether to stop.
    pub stop: Option<Box<dyn FnMut() -> bool>>,
}

impl Serving {
    /// Marks what a request can still reach.
    pub fn trace(&self, marker: &mut Marker) {
        self.routes.iter().for_each(|(_, handler)| marker.value(*handler));
        marker.mark_all(self.open.iter().map(|open| &open.promise));
    }
}

/// A request that is still being answered.
struct Open {
    promise: Gc<Promise>,
    page: Page,
    reply: Sender<Answer>,
}

/// What is to be done with a request.
enum Route {
    Handler(Value),
    /// The path is properly written another way.
    Moved(String),
    Nothing,
}

impl Serving {
    fn route(&self, path: &str) -> Option<Value> {
        self.routes.iter().find(|route| route.0 == path).map(|route| route.1)
    }

    /// The function for a path itself, or else for the longest start of it.
    fn covering(&self, path: &str) -> Option<Value> {
        let starts = self
            .routes
            .iter()
            .filter(|(route, _)| route.ends_with('/') && path.starts_with(route.as_str()));
        let longest = || starts.max_by_key(|route| route.0.len()).map(|route| route.1);
        self.route(path).or_else(longest)
    }

    /// Finds where a request goes, by the rules Go programs have always had.
    fn find(&self, host: &str, asked: &str) -> Route {
        let path = tidied(asked);
        let host = without_port(host);
        let both = [path.clone(), format!("{host}{path}")];
        let is_known = both.iter().any(|path| self.route(path).is_some());
        if !is_known && !path.ends_with('/') {
            let folder = |path: &String| self.route(&format!("{path}/")).is_some();
            if both.iter().any(folder) {
                return Route::Moved(path + "/");
            }
        }
        if path != asked {
            return Route::Moved(path);
        }
        let found = self.covering(&both[1]).or_else(|| self.covering(&path));
        found.map_or(Route::Nothing, Route::Handler)
    }
}

/// A path without `//`, `.` and `..`.
fn tidied(path: &str) -> String {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    let end = if path.ends_with('/') && !parts.is_empty() { "/" } else { "" };
    format!("/{}{end}", parts.join("/"))
}

fn without_port(host: &str) -> &str {
    match host.rsplit_once(':') {
        // An address of IPv6 has colons of its own, inside brackets.
        Some((name, port)) if !port.contains(']') => {
            name.strip_prefix('[').and_then(|name| name.strip_suffix(']')).unwrap_or(name)
        }
        _ => host,
    }
}

/// `http.listen(port, ready)`: serves requests until the program is stopped.
fn listen(machine: &mut Machine, args: Args) -> Outcome {
    let name = args.name;
    let port = machine.integer(args, 0)?;
    let Some(port) = u16::try_from(port).ok().filter(|&port| port > 0) else {
        let message = format!("`{name}` expects a port between 1 and 65535, got {port}");
        return Err(fault(Kind::Value, message));
    };
    let ready = if args.count == 2 { Some(machine.function(args, 1)?) } else { None };
    let listeners = bind(port).map_err(|why| {
        let why = reason(&why);
        fault(Kind::System, format!("`{name}` could not listen on port {port}: {why}"))
    })?;
    if let Some(ready) = ready {
        let answer = machine.call(args, ready, &[])?;
        machine.drop_answer(answer);
    }
    let jobs = machine.waits.sender();
    let server = Server { closing: Arc::default(), busy: Arc::default(), jobs };
    let mut threads = Vec::new();
    for listener in listeners {
        let server = server.clone();
        threads.push(thread::spawn(move || accept(&listener, &server)));
    }
    let (closing, busy) = (server.closing.clone(), server.busy.clone());
    drop(server);

    let mut outcome = serve(machine, args, &closing);
    closing.store(true, Ordering::Relaxed);
    if outcome.is_ok() {
        // What has been asked is still answered.
        let start = Instant::now();
        while busy.load(Ordering::Relaxed) > 0 && start.elapsed() < PATIENCE && outcome.is_ok() {
            outcome = answer_all(machine, args);
        }
    }
    // Each is waiting for one more connection. After this the port is free.
    for address in [Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()] {
        let _ = TcpStream::connect_timeout(&std::net::SocketAddr::new(address, port), IDLE);
    }
    for thread in threads {
        let _ = thread.join();
    }
    // Whoever still waits for an answer gets none.
    machine.take_in_all();
    machine.serving.waiting.clear();
    machine.serving.open.clear();
    outcome.map(|()| Value::Null)
}

/// Listens on every address of this machine.
fn bind(port: u16) -> io::Result<Vec<TcpListener>> {
    let old = || TcpListener::bind((Ipv4Addr::UNSPECIFIED, port));
    match TcpListener::bind((Ipv6Addr::UNSPECIFIED, port)) {
        // Windows keeps the two kinds of address apart.
        Ok(listener) if cfg!(windows) => Ok(vec![listener, old()?]),
        // Elsewhere this one hears both.
        Ok(listener) => Ok(vec![listener]),
        Err(why) if why.kind() == ErrorKind::AddrInUse => Err(why),
        // There may be no IPv6 here.
        Err(_) => Ok(vec![old()?]),
    }
}

/// Answers requests until the program is stopped or stops itself.
fn serve(machine: &mut Machine, args: Args, threads: &Arc<AtomicBool>) -> Outcome<()> {
    loop {
        answer_all(machine, args)?;
        // Once every thread has ended nobody will ask again.
        let is_over = Arc::strong_count(threads) == 1;
        if is_over || machine.serving.stop.as_mut().is_some_and(|stop| stop()) {
            return Ok(());
        }
    }
}

/// Answers what has been asked, goes on with whatever else can, and hands back the pages
/// that are finished by then. If there is nothing to do it waits for a moment.
fn answer_all(machine: &mut Machine, args: Args) -> Outcome<()> {
    while let Some(job) = machine.serving.waiting.pop_front() {
        answer(machine, args, job)?;
    }
    match machine.idle(args) {
        // Nobody has waited for this one, and it does not end the server.
        Err(fault) if !machine.is_over(&fault) => machine.report(*fault),
        outcome => outcome?,
    }
    let mut index = 0;
    while let Some(open) = machine.serving.open.get(index) {
        match machine.come_to(open.promise) {
            Some(outcome) => {
                let Open { page, reply, .. } = machine.serving.open.remove(index);
                // The client may have left.
                let _ = reply.send(finished(machine, outcome, &page)?);
            }
            None => index += 1,
        }
    }
    if machine.is_stopped() { Err(stopped()) } else { Ok(()) }
}

/// Works out the answer to one request and hands it back. A fault here is one
/// that ends the program.
fn answer(machine: &mut Machine, args: Args, (request, reply): Job) -> Outcome<()> {
    let answer = match machine.serving.find(&request.host, &request.path) {
        Route::Handler(handler) => return handled(machine, args, handler, &request, reply),
        Route::Moved(path) => moved(&request, &path),
        Route::Nothing => Answer { is_plain: true, ..Answer::new(404, "404 page not found\n") },
    };
    // The client may have left.
    let _ = reply.send(answer);
    Ok(())
}

/// Runs a handler. What it prints is the answer, once it has finished.
fn handled(
    machine: &mut Machine,
    args: Args,
    handler: Value,
    request: &Request,
    reply: Sender<Answer>,
) -> Outcome<()> {
    let body = machine.text(String::from_utf8_lossy(&request.body).into_owned())?;
    let fields = [
        ("method", machine.heap.string(request.method.as_str())),
        ("host", machine.heap.string(request.host.as_str())),
        ("contentLength", Value::Integer(request.length)),
        ("protocol", machine.heap.string(format!("HTTP/1.{}", request.minor))),
        ("protocolMajor", Value::Integer(1)),
        ("protocolMinor", Value::Integer(request.minor.into())),
        ("body", body),
    ];
    let given = machine.heap.add(Map::default());
    for (name, value) in fields {
        let name = machine.heap.string(name);
        given.set(&mut machine.heap, Key::new(name).expect("a string is a key"), value);
    }
    let given = Value::Map(given);

    let page = Page::default();
    let outer = machine.page.replace(page.clone());
    let mut outcome = machine.call(args, handler, &[given]);
    machine.page = outer;
    if let Ok(value) = outcome
        && let Some(promise) = machine.promise_in(value)
    {
        promise.is_heard.set(true);
        outcome = match machine.come_to(promise) {
            Some(outcome) => outcome,
            None => {
                machine.serving.open.push(Open { promise, page, reply });
                return Ok(());
            }
        };
    }
    let _ = reply.send(finished(machine, outcome, &page)?);
    Ok(())
}

/// The answer that a handler has come to. A fault is one that ends the program.
fn finished(machine: &mut Machine, outcome: Outcome, page: &Page) -> Outcome<Answer> {
    match outcome {
        Ok(_) => Ok(Answer::new(200, page.take())),
        Err(fault) if machine.is_over(&fault) => Err(fault),
        Err(fault) => {
            machine.report(*fault);
            Ok(Answer::new(500, ""))
        }
    }
}

impl Machine {
    /// Tells whoever runs the program of a fault that does not stop it.
    fn report(&mut self, mut fault: Fault) {
        fault.is_thrown = false;
        self.thrown = None;
        crate::explain::explain(&mut fault, &self.sources);
        let (out, look) = &mut self.reports;
        let (text, room) = (fault.render(&self.sources, *look), look.room());
        // There is nobody left to tell if this fails.
        let _ = writeln!(out, "{room}{text}{room}").and_then(|()| out.flush());
    }

    /// Whether a fault is one that ends the whole program.
    fn is_over(&self, fault: &Fault) -> bool {
        fault.is_final || self.exit.is_some() || self.is_stopped()
    }
}

/// A request, and where its answer goes.
pub(crate) type Job = (Request, Sender<Answer>);

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Request {
    method: String,
    /// Without what is after a `?`, and with every `%20` made a space.
    path: String,
    query: Option<String>,
    host: String,
    /// The second half of the version, which begins with 1.
    minor: u8,
    /// How long the body was said to be, or -1 if it came in pieces.
    length: i64,
    body: Vec<u8>,
    /// Whether another may come on this connection.
    stays: bool,
}

pub(crate) struct Answer {
    status: u16,
    /// Where to go instead.
    location: Option<String>,
    /// Whether browsers must take it as the text it is.
    is_plain: bool,
    kind: &'static str,
    body: Vec<u8>,
}

impl Answer {
    fn new(status: u16, body: impl Into<Vec<u8>>) -> Answer {
        let body = body.into();
        Answer { status, location: None, is_plain: false, kind: kind_of(&body), body }
    }

    /// The answer to something that is not a request.
    fn refusal(status: u16) -> Answer {
        Answer::new(status, format!("{status} {}", title(status)))
    }

    /// Writes it as one, so that no part has to wait for another.
    fn write(
        &self,
        request: &Request,
        date: &str,
        stays: bool,
        out: &mut TcpStream,
    ) -> io::Result<()> {
        let mut head =
            format!("HTTP/1.{} {} {}\r\n", request.minor, self.status, title(self.status));
        head += &format!("Date: {date}\r\nContent-Length: {}\r\n", self.body.len());
        if !self.body.is_empty() {
            head += &format!("Content-Type: {}\r\n", self.kind);
        }
        if let Some(location) = &self.location {
            head += &format!("Location: {location}\r\n");
        }
        if self.is_plain {
            head += "X-Content-Type-Options: nosniff\r\n";
        }
        // Each version has the other for its custom.
        match (request.minor, stays) {
            (0, true) => head += "Connection: keep-alive\r\n",
            (1.., false) => head += "Connection: close\r\n",
            _ => {}
        }
        head += "\r\n";
        let mut bytes = head.into_bytes();
        if request.method != "HEAD" {
            bytes.extend_from_slice(&self.body);
        }
        out.write_all(&bytes)
    }
}

fn title(status: u16) -> &'static str {
    match status {
        200 => "OK",
        301 => "Moved Permanently",
        400 => "Bad Request",
        404 => "Not Found",
        413 => "Request Entity Too Large",
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        505 => "HTTP Version Not Supported",
        _ => "Internal Server Error",
    }
}

/// Sends a client to the path that is right.
fn moved(request: &Request, path: &str) -> Answer {
    let mut to = String::new();
    for byte in path.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => to.push(byte.into()),
            b'-' | b'_' | b'.' | b'~' | b'$' | b'&' | b'+' => to.push(byte.into()),
            b',' | b'/' | b':' | b';' | b'=' | b'@' => to.push(byte.into()),
            _ => to += &format!("%{byte:02X}"),
        }
    }
    if let Some(query) = &request.query {
        to += "?";
        to += query;
    }
    let mut page = String::new();
    if matches!(request.method.as_str(), "GET" | "HEAD") {
        let shown = to.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let shown = shown.replace('"', "&#34;").replace('\'', "&#39;");
        page = format!("<a href=\"{shown}\">Moved Permanently</a>.\n\n");
    }
    Answer { location: Some(to), ..Answer::new(301, page) }
}

/// What a browser should take a page for, going by how it begins, since programs
/// cannot say. These are the rules browsers have themselves.
fn kind_of(page: &[u8]) -> &'static str {
    const TAGS: [&str; 17] = [
        "<!DOCTYPE HTML",
        "<HTML",
        "<HEAD",
        "<SCRIPT",
        "<IFRAME",
        "<H1",
        "<DIV",
        "<FONT",
        "<TABLE",
        "<A",
        "<STYLE",
        "<TITLE",
        "<B",
        "<BODY",
        "<BR",
        "<P",
        "<!--",
    ];
    let page = &page[..page.len().min(512)];
    let is_space = |byte: &u8| matches!(byte, b'\t' | b'\n' | 0x0c | b'\r' | b' ');
    let start = page.iter().position(|byte| !is_space(byte)).unwrap_or(page.len());
    let text = &page[start..];
    let is_tag = |tag: &str| {
        text.get(..tag.len()).is_some_and(|start| start.eq_ignore_ascii_case(tag.as_bytes()))
            && matches!(text.get(tag.len()), Some(b' ' | b'>'))
    };
    if TAGS.into_iter().any(is_tag) {
        "text/html; charset=utf-8"
    } else if text.starts_with(b"<?xml") {
        "text/xml; charset=utf-8"
    } else if page.iter().any(|byte| matches!(byte, 0..=8 | 0x0b | 0x0e..=0x1a | 0x1c..=0x1f)) {
        "application/octet-stream"
    } else {
        "text/plain; charset=utf-8"
    }
}

/// The time as HTTP writes it.
fn now() -> String {
    let Some(date) = Date::now() else { return String::new() };
    let Civil { year, month, day, hour, minute, second } = date.read();
    let weekday = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][date.weekday() as usize];
    let month = &"JanFebMarAprMayJunJulAugSepOctNovDec"[month as usize * 3 - 3..][..3];
    format!("{weekday}, {day:02} {month} {year} {hour:02}:{minute:02}:{second:02} GMT")
}

/// What the threads of one server share.
#[derive(Clone)]
struct Server {
    closing: Arc<AtomicBool>,
    /// How many requests have been begun and not yet answered.
    busy: Arc<AtomicUsize>,
    jobs: Sender<Arrival>,
}

/// Gives every connection a thread, until the server closes.
fn accept(listener: &TcpListener, server: &Server) {
    let open = Arc::new(AtomicUsize::new(0));
    loop {
        let stream = listener.accept();
        if server.closing.load(Ordering::Relaxed) {
            return;
        }
        let Ok((stream, _)) = stream else {
            // Most likely there are too many files open. That passes.
            thread::sleep(NAP);
            continue;
        };
        while open.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
            if server.closing.load(Ordering::Relaxed) {
                return;
            }
            thread::sleep(NAP);
        }
        open.fetch_add(1, Ordering::Relaxed);
        let (server, count) = (server.clone(), open.clone());
        let started = thread::Builder::new().spawn(move || {
            // An error means the client has left.
            let _ = converse(stream, &server);
            count.fetch_sub(1, Ordering::Relaxed);
        });
        if started.is_err() {
            open.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// Answers the requests of one connection, one after another.
fn converse(mut stream: TcpStream, server: &Server) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    loop {
        stream.set_read_timeout(Some(IDLE))?;
        let is_over = loop {
            match reader.fill_buf() {
                Ok(bytes) => break bytes.is_empty(),
                Err(why) if matches!(why.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if server.closing.load(Ordering::Relaxed) {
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
        stream.set_read_timeout(Some(PATIENCE))?;
        server.busy.fetch_add(1, Ordering::Relaxed);
        let stays = exchange(&mut stream, &mut reader, server);
        server.busy.fetch_sub(1, Ordering::Relaxed);
        if !stays? {
            return Ok(());
        }
    }
}

/// Reads one request and answers it. Answers whether there may be another.
fn exchange(
    stream: &mut TcpStream,
    reader: &mut impl BufRead,
    server: &Server,
) -> io::Result<bool> {
    let request = match read_request(reader, || stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n"))
    {
        Ok(request) => request,
        Err(Trouble::Lost(why)) => return Err(why),
        Err(Trouble::Refused(status)) => {
            let request = Request { minor: 1, ..Request::default() };
            Answer::refusal(status).write(&request, &now(), false, stream)?;
            return Ok(false);
        }
    };
    let about = Request {
        method: request.method.clone(),
        minor: request.minor,
        stays: request.stays,
        ..Request::default()
    };
    let answer = if request.path == "*" {
        // Asks about the server and not about a page.
        if request.method == "OPTIONS" { Answer::new(200, "") } else { Answer::refusal(400) }
    } else {
        let (reply, answer) = channel();
        let _ = server.jobs.send(Arrival::Request((request, reply)));
        // There is none if the program has ended.
        let Ok(answer) = answer.recv() else { return Ok(false) };
        answer
    };
    let stays = about.stays && !server.closing.load(Ordering::Relaxed);
    answer.write(&about, &now(), stays, stream)?;
    Ok(stays)
}

/// Why there is no request to answer.
#[derive(Debug)]
enum Trouble {
    /// The connection has failed.
    Lost(io::Error),
    /// It is not a request this server takes, for which there is a number.
    Refused(u16),
}

impl From<io::Error> for Trouble {
    fn from(why: io::Error) -> Self {
        Trouble::Lost(why)
    }
}

const BAD: Trouble = Trouble::Refused(400);

/// Reads a line without its ending, taking it from the room that is left.
fn read_line(reader: &mut impl BufRead, room: &mut usize) -> Result<String, Trouble> {
    let mut line = Vec::new();
    // The two of the ending do not count.
    let limit = *room as u64 + 2;
    reader.by_ref().take(limit).read_until(b'\n', &mut line)?;
    if line.pop() != Some(b'\n') {
        let is_long = line.len() as u64 + 1 >= limit;
        return Err(if is_long { Trouble::Refused(431) } else { BAD });
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    *room = room.checked_sub(line.len()).ok_or(Trouble::Refused(431))?;
    // Names are plain letters. Nothing looks inside values that are not.
    Ok(String::from_utf8_lossy(&line).into_owned())
}

/// Whether this can be the name of a method or a header.
fn is_token(text: &str) -> bool {
    let is_fine = |byte: u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte);
    !text.is_empty() && text.bytes().all(is_fine)
}

/// Reads a whole request. `go_on` tells a client that waits to be told to send
/// the body.
fn read_request(
    reader: &mut impl BufRead,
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
    let mut request = Request { method: method.into(), minor, ..Request::default() };

    let (mut hosts, mut length, mut pieces) = (Vec::new(), None, None);
    let mut connection = String::new();
    let mut waits = false;
    loop {
        let line = read_line(reader, &mut room)?;
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').ok_or(BAD)?;
        if !is_token(name) {
            return Err(BAD);
        }
        let value = value.trim_matches([' ', '\t']);
        match name.to_ascii_lowercase().as_str() {
            "host" => hosts.push(value.to_owned()),
            "content-length" => {
                // A sign is not allowed, though it would be read.
                let is_number =
                    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
                let value = value.parse::<i64>().ok().filter(|_| is_number).ok_or(BAD)?;
                if length.is_some_and(|length| length != value) {
                    return Err(BAD);
                }
                length = Some(value);
            }
            "transfer-encoding" if pieces.is_some() => return Err(BAD),
            "transfer-encoding" => pieces = Some(value.eq_ignore_ascii_case("chunked")),
            "connection" => connection = format!("{connection},{}", value.to_ascii_lowercase()),
            "expect" => waits = value.eq_ignore_ascii_case("100-continue"),
            _ => {}
        }
    }
    let asks = |wanted: &str| connection.split(',').any(|option| option.trim() == wanted);
    request.stays = if minor == 0 { asks("keep-alive") } else { !asks("close") };

    let (host, target) = match target.split_once("://") {
        Some((scheme, rest)) if is_token(scheme) => {
            let end = rest.find(['/', '?']).unwrap_or(rest.len());
            (Some(&rest[..end]), &rest[end..])
        }
        _ => (None, target),
    };
    if hosts.len() > 1 || (hosts.is_empty() && minor > 0) {
        return Err(BAD);
    }
    request.host = host.map(str::to_owned).or_else(|| hosts.pop()).unwrap_or_default();
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path, Some(query.to_owned())),
        None => (target, None),
    };
    request.query = query;
    request.path = match path {
        "*" => path.into(),
        "" if host.is_some() => "/".into(),
        _ if path.starts_with('/') => decoded(path).ok_or(BAD)?,
        _ => return Err(BAD),
    };

    match (pieces, length) {
        (Some(false), _) => return Err(Trouble::Refused(501)),
        // Two servers could disagree on where such a request ends.
        (Some(true), Some(_)) => return Err(BAD),
        (Some(true), None) => {
            if waits {
                go_on()?;
            }
            request.length = -1;
            request.body = read_pieces(reader)?;
        }
        (None, length) => {
            let length = length.unwrap_or(0);
            if length > MAX_TEXT as i64 {
                return Err(Trouble::Refused(413));
            }
            if waits && length > 0 {
                go_on()?;
            }
            request.length = length;
            reader.by_ref().take(length as u64).read_to_end(&mut request.body)?;
            if request.body.len() as i64 != length {
                return Err(BAD);
            }
        }
    }
    Ok(request)
}

/// Reads a body that comes in pieces, each after a line with its length.
fn read_pieces(reader: &mut impl BufRead) -> Result<Vec<u8>, Trouble> {
    // A line that is too long is not one of these.
    let read_line = |reader: &mut _, mut room| {
        read_line(reader, &mut room).map_err(|trouble| match trouble {
            Trouble::Refused(_) => BAD,
            lost => lost,
        })
    };
    let mut body = Vec::new();
    loop {
        let line = read_line(reader, 4096)?;
        let length = line.split(';').next().unwrap_or_default().trim();
        if length.is_empty() || !length.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(BAD);
        }
        let length = usize::from_str_radix(length, 16).unwrap_or(usize::MAX);
        if length > MAX_TEXT - body.len() {
            return Err(Trouble::Refused(413));
        }
        if length == 0 {
            break;
        }
        let end = body.len() + length;
        reader.by_ref().take(length as u64).read_to_end(&mut body)?;
        if body.len() != end || !read_line(reader, 0)?.is_empty() {
            return Err(BAD);
        }
    }
    // More headers may follow, which nothing here has a use for.
    let mut left = MAX_HEAD;
    loop {
        let line = read_line(reader, left)?;
        if line.is_empty() {
            return Ok(body);
        }
        left -= line.len();
    }
}

/// A path with every `%20` made a space, and so on.
fn decoded(path: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let digit = |at: usize| char::from(*after.get(at)?).to_digit(16);
        bytes.push((digit(0)? * 16 + digit(1)?) as u8);
        rest = &after[2..];
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a request is read as, or the number it is refused with.
    fn read(text: &str) -> Result<Request, u16> {
        read_request(&mut text.as_bytes(), || Ok(())).map_err(|trouble| match trouble {
            Trouble::Refused(status) => status,
            Trouble::Lost(why) => panic!("{why}"),
        })
    }

    #[test]
    fn requests_are_read_whole() {
        let request = read("GET /a%20b?c=%20 HTTP/1.1\r\nhost: x:80\r\n\r\nmore").unwrap();
        let want = Request {
            method: "GET".into(),
            path: "/a b".into(),
            query: Some("c=%20".into()),
            host: "x:80".into(),
            minor: 1,
            stays: true,
            ..Request::default()
        };
        assert_eq!(request, want);
        let post = |headers: &str, body: &str| {
            read(&format!("POST / HTTP/1.1\nHost: x\n{headers}\n\n{body}"))
                .map(|request| (request.length, String::from_utf8(request.body).unwrap()))
        };
        assert_eq!(post("Content-Length: 3", "abcdef"), Ok((3, "abc".into())));
        assert_eq!(post("Content-Length: 3", "ab"), Err(400));
        assert_eq!(post("Content-Length: +3", "abc"), Err(400));
        assert_eq!(post("Content-Length: 3\nContent-Length: 4", "abcd"), Err(400));
        assert_eq!(post("Content-Length: 9999999999", ""), Err(413));
        let pieces = "Transfer-Encoding: chunked";
        assert_eq!(
            post(pieces, "3;a=b\r\nabc\r\nA\n0123456789\n0\nX: y\n\n"),
            Ok((-1, "abc0123456789".into()))
        );
        assert_eq!(post(pieces, "3\nabcd\n0\n\n"), Err(400));
        assert_eq!(post(pieces, "fffffffffffffffffff\n"), Err(413));
        assert_eq!(post(pieces, "-1\n"), Err(400));
        assert_eq!(post(&format!("{pieces}\nContent-Length: 3"), "abc"), Err(400));
        assert_eq!(post("Transfer-Encoding: gzip", ""), Err(501));
    }

    #[test]
    fn what_is_not_a_request_is_refused() {
        for (text, status) in [
            ("", 400),
            ("GET\r\n\r\n", 400),
            ("GET /\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nHost : a\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nHost: a\r\n", 400),
            ("GET a HTTP/1.1\r\nHost: a\r\n\r\n", 400),
            ("GET /%zz HTTP/1.1\r\nHost: a\r\n\r\n", 400),
            ("GET /% HTTP/1.1\r\nHost: a\r\n\r\n", 400),
            ("G@T / HTTP/1.1\r\nHost: a\r\n\r\n", 400),
            ("GET / HTTP/2.0\r\n\r\n", 505),
        ] {
            assert_eq!(read(text), Err(status), "{text:?}");
        }
        assert_eq!(read(&format!("GET /{} HTTP/1.1\r\n", "a".repeat(MAX_HEAD))), Err(431));
    }

    #[test]
    fn paths_lead_to_the_closest_handler() {
        let mut serving = Serving::default();
        for (index, path) in ["/", "/a", "/a/", "/a/b/", "/c/", "x.org/a"].into_iter().enumerate() {
            serving.routes.push((path.into(), Value::Integer(index as i64)));
        }
        let find = |host: &str, path: &str| match serving.find(host, path) {
            Route::Handler(Value::Integer(index)) => index.to_string(),
            Route::Moved(path) => path,
            _ => "nothing".into(),
        };
        for (path, want) in [
            ("/", "0"),
            ("/z", "0"),
            ("/a", "1"),
            ("/a/z", "2"),
            ("/a/b", "/a/b/"),
            ("/a/b/c", "3"),
            ("/c", "/c/"),
            ("/../a//b/", "/a/b/"),
        ] {
            assert_eq!(find("localhost:80", path), want, "{path}");
        }
        assert_eq!(find("x.org:80", "/a"), "5");
        assert_eq!(without_port("[::1]:80"), "::1");
        assert_eq!(without_port("[::1]"), "[::1]");
    }

    #[test]
    fn pages_are_known_by_their_start() {
        for (page, want) in [
            ("hello", "text/plain; charset=utf-8"),
            ("\n <p>", "text/html; charset=utf-8"),
            ("<!doctype html>", "text/html; charset=utf-8"),
            ("<pre>", "text/plain; charset=utf-8"),
            ("<?xml version", "text/xml; charset=utf-8"),
            ("a\0", "application/octet-stream"),
        ] {
            assert_eq!(kind_of(page.as_bytes()), want, "{page:?}");
        }
    }
}
