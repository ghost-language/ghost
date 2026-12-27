//! What `fetch()` does on a thread of its own: asks a server and reads its answer.
//!
//! Connections are kept for a while, as making one takes longer than most answers.

use super::body::{self, Body};
use super::flow::Flow;
use super::gzip::Waiting;
use super::message::{self, BAD, Headers, MAX_HEAD, Trouble, has, read_headers, read_line, values};
use super::socket::{self, Side, Talk};
use super::wire::Wire;
use crate::ops::MAX_TEXT;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

/// How often one answer may send on to another.
const MAX_MOVES: usize = 10;
/// How long a connection is kept that nobody uses, and how many.
const KEPT: Duration = Duration::from_secs(30);
const MOST_KEPT: usize = 16;

/// Where an address leads.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Url {
    pub is_secure: bool,
    /// As it is written in the `Host` header, with the port if it is not the usual one.
    pub host: String,
    /// The path and the query.
    pub target: String,
    /// Who asks, if the address says so.
    pub user: Option<(String, String)>,
}

impl Url {
    /// Reads an address, or says what is wrong with it.
    pub fn read(text: &str) -> Result<Url, &'static str> {
        const START: &str = "it has to begin with `http://` or `https://`";
        let text = text.trim();
        let (scheme, rest) = text.split_once("://").ok_or(START)?;
        let is_secure = match scheme.to_ascii_lowercase().as_str() {
            "http" => false,
            "https" => true,
            _ => return Err(START),
        };
        let rest = rest.split('#').next().unwrap_or_default();
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (place, target) = rest.split_at(end);
        let (user, host) = match place.rsplit_once('@') {
            Some((user, host)) => {
                let (name, password) = user.split_once(':').unwrap_or((user, ""));
                (Some((message::decoded(name), message::decoded(password))), host)
            }
            None => (None, place),
        };
        let host = host.to_ascii_lowercase();
        let host = host.strip_suffix(if is_secure { ":443" } else { ":80" }).unwrap_or(&host);
        let is_letter = |byte: u8| byte.is_ascii_alphanumeric() || b"-._:[]".contains(&byte);
        if host.is_empty() || !host.bytes().all(is_letter) {
            return Err("it has no host, such as `ghostlang.org`");
        }
        let port = host.rsplit_once(':').filter(|(_, port)| !port.contains(']'));
        if port.is_some_and(|(_, port)| port.parse::<u16>().is_err()) {
            return Err("a port is a number up to 65535");
        }
        let start = if target.starts_with('/') { "" } else { "/" };
        let target = format!("{start}{}", written(target));
        Ok(Url { is_secure, host: host.into(), target, user })
    }

    /// The address of a web socket, which is asked for as a page is. That of a page will do.
    pub fn of_socket(text: &str) -> Result<Url, &'static str> {
        match text.split_once("://") {
            Some(("ws", rest)) => Url::read(&format!("http://{rest}")),
            Some(("wss", rest)) => Url::read(&format!("https://{rest}")),
            Some(("http" | "https", _)) => Url::read(text),
            _ => Err("it has to begin with `ws://` or `wss://`"),
        }
    }

    /// Where an answer sends on to, as it writes that.
    fn moved(&self, to: &str) -> Result<Url, &'static str> {
        let base = format!("{}://{}{}", self.scheme(), self.host, self.target);
        Url::read(&crate::library::url::join(&base, to))
    }

    fn scheme(&self) -> &'static str {
        if self.is_secure { "https" } else { "http" }
    }

    fn origin(&self) -> String {
        format!("{}://{}", self.scheme(), self.host)
    }

    /// The name of the host alone, and the port.
    fn place(&self) -> (&str, u16) {
        let usual = if self.is_secure { 443 } else { 80 };
        let (host, port) = match self.host.rsplit_once(':') {
            Some((host, port)) if !port.contains(']') => (host, port.parse().unwrap_or(usual)),
            _ => (self.host.as_str(), usual),
        };
        (host.trim_matches(['[', ']']), port)
    }
}

/// Escapes what can't stand in an address, and nothing that is escaped already.
pub(super) fn written(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'"' | b'<' | b'>' | b'\\' | b'^' | b'`' | b'{' | b'|' | b'}' => {
                out += &format!("%{byte:02X}");
            }
            b'!'..=b'~' => out.push(byte.into()),
            _ => out += &format!("%{byte:02X}"),
        }
    }
    out
}

/// What is asked.
pub(super) struct Question {
    pub method: String,
    pub url: Url,
    pub headers: Headers,
    pub body: Vec<u8>,
    /// How long the other side may be silent.
    pub patience: Duration,
    /// Whether to go where an answer sends on to.
    pub follows: bool,
    /// Gone once nobody wants to know any more.
    pub asker: Weak<()>,
    /// Where the body goes as it comes, if whoever asks doesn't wait for all of it.
    pub flow: Option<Arc<Flow>>,
}

/// What came back.
pub(super) struct Reply {
    pub status: u16,
    pub headers: Headers,
    pub body: Vec<u8>,
}

/// Asks, and follows where that leads. The error is the end of a sentence.
pub(super) fn ask(mut question: Question) -> Result<Reply, String> {
    let mut moves = 0;
    loop {
        let mut reply = exchange(&question)?;
        let is_move = is_moved(reply.status);
        let to = values(&reply.headers, "location").next();
        let Some(to) = to.filter(|_| is_move && question.follows) else {
            reply.body.shrink_to_fit();
            return Ok(reply);
        };
        moves += 1;
        if moves > MAX_MOVES {
            return Err(format!("it was sent on more than {MAX_MOVES} times"));
        }
        let url =
            question.url.moved(to).map_err(|why| format!("it was sent on to `{to}`: {why}"))?;
        // What is only for one server is not told another.
        if url.origin() != question.url.origin() {
            let is_secret =
                |name: &str| matches!(name, "authorization" | "cookie" | "proxy-authorization");
            question.headers.retain(|(name, _)| !is_secret(name) && name != "host");
        }
        let becomes_get = match reply.status {
            303 => question.method != "HEAD",
            301 | 302 => question.method == "POST",
            _ => false,
        };
        if becomes_get {
            question.method = "GET".into();
            question.body.clear();
            question.headers.retain(|(name, _)| !name.starts_with("content-"));
        }
        question.url = url;
    }
}

/// Whether an answer with this status may lead on to another.
fn is_moved(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// A connection to a server.
struct Line {
    /// Whose it is, and what for.
    key: String,
    reader: BufReader<Wire>,
    since: Instant,
}

/// The connections that nobody is using.
static IDLE: Mutex<Vec<Line>> = Mutex::new(Vec::new());

fn idle() -> std::sync::MutexGuard<'static, Vec<Line>> {
    IDLE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// One that is still open, if there is one.
fn kept(key: &str) -> Option<Line> {
    loop {
        let line = {
            let mut idle = idle();
            idle.retain(|line| line.since.elapsed() < KEPT);
            let place = idle.iter().rposition(|line| line.key == key)?;
            idle.swap_remove(place)
        };
        // A server that has hung up since, or says something nobody asked for, is no use.
        let socket = line.reader.get_ref().socket();
        let is_quiet = socket.set_nonblocking(true).is_ok()
            && matches!(socket.peek(&mut [0]), Err(why) if why.kind() == ErrorKind::WouldBlock)
            && socket.set_nonblocking(false).is_ok();
        if is_quiet && line.reader.buffer().is_empty() {
            return Some(line);
        }
    }
}

fn keep(mut line: Line) {
    line.since = Instant::now();
    let mut idle = idle();
    if idle.len() >= MOST_KEPT {
        idle.remove(0);
    }
    idle.push(line);
}

/// Asks one server once.
fn exchange(question: &Question) -> Result<Reply, String> {
    let proxy = Proxy::for_url(&question.url)?;
    let is_through = proxy.is_some() && !question.url.is_secure;
    let key = format!(
        "{} {}",
        question.url.origin(),
        proxy.as_ref().map(|proxy| proxy.url.origin()).unwrap_or_default()
    );
    let bytes = written_whole(question, proxy.as_ref().filter(|_| is_through));

    // One that was kept may be closed by the other side at any moment. Asking again is only
    // right if the first time can't have done anything.
    let is_safe = matches!(question.method.as_str(), "GET" | "HEAD" | "OPTIONS" | "PUT" | "DELETE");
    if let Some(line) = kept(&key).filter(|_| is_safe) {
        match talk(line, question, &bytes) {
            Err(Failure { was_silent: true, .. }) => {}
            outcome => return outcome.map_err(|failure| failure.why),
        }
    }
    let mut line = connect(question, proxy.as_ref(), false)?;
    line.key = key;
    talk(line, question, &bytes).map_err(|failure| failure.why)
}

/// Asks a server for a web socket. What it answers comes to `greet`, and unless that is why it
/// can't be, this goes on until the socket is closed.
pub(super) fn join(
    mut question: Question,
    talk: Talk,
    greet: impl FnOnce(Result<Headers, String>),
) {
    let key = socket::key();
    let mut put = |name: &str, value: &str| question.headers.push((name.into(), value.into()));
    put("upgrade", "websocket");
    put("sec-websocket-version", "13");
    put("sec-websocket-key", &key);
    match knock(&question, &key) {
        Ok((mut line, headers)) => {
            let Ok(wire) = line.reader.get_ref().try_clone() else {
                return greet(Err("there are too many connections".into()));
            };
            greet(Ok(headers));
            let side = Side { is_server: false, most: MAX_TEXT, closing: None };
            socket::run(&mut line.reader, wire, talk, side);
        }
        Err(why) => greet(Err(why)),
    }
}

/// Asks for a socket, and answers the connection it is on.
fn knock(question: &Question, key: &str) -> Result<(Line, Headers), String> {
    let proxy = Proxy::for_url(&question.url)?;
    let mut line = connect(question, proxy.as_ref(), true)?;
    let bytes = written_whole(question, None);
    let patience = question.patience;
    line.reader.get_mut().write_all(&bytes).map_err(|why| told(&why, patience))?;
    let head = read_head(&mut line.reader, "GET").map_err(|trouble| match trouble {
        Trouble::Lost(why) => told(&why, patience),
        Trouble::Refused(_) => "what it answered is not HTTP".into(),
    })?;
    if head.status != 101 {
        let (status, title) = (head.status, message::title(head.status));
        return Err(format!("it answered `{status} {title}`"));
    }
    let answer = values(&head.headers, "sec-websocket-accept").next();
    if answer != Some(&socket::answer_to(key)) {
        return Err("it doesn't know web sockets".into());
    }
    Ok((line, head.headers))
}

/// The request as it is sent.
fn written_whole(question: &Question, proxy: Option<&Proxy>) -> Vec<u8> {
    let Question { method, url, headers, body, .. } = question;
    let start = if proxy.is_some() { url.origin() } else { String::new() };
    let mut head = format!("{method} {start}{} HTTP/1.1\r\n", url.target);
    let mut put = |name: &str, value: &str| {
        if values(headers, name).next().is_none() {
            head.extend([name, ": ", value, "\r\n"]);
        }
    };
    put("host", &url.host);
    put("user-agent", concat!("ghost/", env!("CARGO_PKG_VERSION")));
    put("accept", "*/*");
    let is_socket = values(headers, "sec-websocket-key").next().is_some();
    if is_socket {
        put("connection", "Upgrade")
    } else {
        put("accept-encoding", "gzip")
    }
    if let Some((user, password)) = &url.user {
        put("authorization", &basic(user, password));
    }
    if let Some(user) = proxy.and_then(|proxy| proxy.url.user.as_ref()) {
        put("proxy-authorization", &basic(&user.0, &user.1));
    }
    for (name, value) in headers {
        if !matches!(name.as_str(), "content-length" | "transfer-encoding" | "connection") {
            head.extend([name, ": ", value, "\r\n"]);
        }
    }
    if !body.is_empty() || matches!(method.as_str(), "POST" | "PUT" | "PATCH") {
        head += &format!("content-length: {}\r\n", body.len());
    }
    head += "\r\n";
    let mut bytes = head.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

fn basic(user: &str, password: &str) -> String {
    format!("Basic {}", crate::library::base64::usual(format!("{user}:{password}").as_bytes()))
}

/// Why there is no answer.
struct Failure {
    why: String,
    /// Whether nothing at all came back.
    was_silent: bool,
}

/// Sends a request and reads the answer.
fn talk(mut line: Line, question: &Question, bytes: &[u8]) -> Result<Reply, Failure> {
    let silent = |why: &io::Error| Failure { why: told(why, question.patience), was_silent: true };
    let socket = line.reader.get_ref().socket();
    let _ = socket.set_read_timeout(Some(question.patience));
    let _ = socket.set_write_timeout(Some(question.patience));
    let wire = line.reader.get_mut();
    // A server may refuse a body before it has all of it, and say why.
    let sent = wire.write_all(bytes).and_then(|()| wire.flush());
    match line.reader.fill_buf() {
        Ok([]) => {
            let why = sent.err().map(|why| told(&why, question.patience));
            let why = why.unwrap_or_else(|| "it hung up without an answer".into());
            return Err(Failure { why, was_silent: true });
        }
        Ok(_) => {}
        Err(why) => return Err(silent(&why)),
    }
    let mut reader = Watched { reader: &mut line.reader, asker: &question.asker };
    let patience = question.patience;
    let read = read_head(&mut reader, &question.method);
    let Head { status, mut headers, body, stays } = read.map_err(|trouble| Failure {
        why: match trouble {
            Trouble::Lost(why) => told(&why, patience),
            Trouble::Refused(413) => "the answer is too long".into(),
            Trouble::Refused(_) => "what it answered is not HTTP".into(),
        },
        was_silent: false,
    })?;
    let stays = stays && sent.is_ok();
    // Whoever has asked for something else unpacks it too.
    let is_packed = !matches!(body, Body::None)
        && has(&headers, "content-encoding", "gzip")
        && values(&question.headers, "accept-encoding").next().is_none();
    if is_packed {
        // These are of what came, and not of what there is now.
        headers.retain(|(name, _)| !matches!(name.as_str(), "content-encoding" | "content-length"));
    }
    // Where it leads on to is what is wanted, and not what is said on the way.
    let is_move = question.follows && values(&headers, "location").next().is_some();
    if let Some(flow) = question.flow.clone().filter(|_| !(is_move && is_moved(status))) {
        flow.comes_from(line.reader.get_ref().socket().try_clone().ok());
        let pumping = move || {
            let read = body::pass(&mut line.reader, body, is_packed, |bytes| flow.push(bytes));
            flow.comes_from(None);
            if stays && matches!(read, Ok(true)) {
                keep(line);
            }
            flow.end(read.err().map(|why| told(&why, patience)));
        };
        thread::Builder::new()
            .spawn(pumping)
            .map_err(|why| Failure { why: why.to_string(), was_silent: false })?;
        return Ok(Reply { status, headers, body: Vec::new() });
    }
    let read = body::read(&mut reader, body, is_packed);
    let (body, is_over) =
        read.map_err(|why| Failure { why: told(&why, patience), was_silent: false })?;
    if stays && is_over {
        keep(line);
    }
    Ok(Reply { status, headers, body })
}

/// Stops reading once nobody wants to know any more.
struct Watched<'a> {
    reader: &'a mut BufReader<Wire>,
    asker: &'a Weak<()>,
}

impl Read for Watched<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.asker.strong_count() == 0 {
            return Err(ErrorKind::ConnectionAborted.into());
        }
        // One made of many parts has to be looked at in between.
        let end = into.len().min(1 << 16);
        self.reader.read(&mut into[..end])
    }
}

impl BufRead for Watched<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.reader.fill_buf()
    }

    fn consume(&mut self, count: usize) {
        self.reader.consume(count);
    }
}

impl Waiting for Watched<'_> {
    fn has_more(&self) -> bool {
        self.reader.has_more()
    }
}

/// What comes before the body of an answer.
struct Head {
    status: u16,
    headers: Headers,
    body: Body,
    /// Whether the connection can be used again after it.
    stays: bool,
}

fn read_head(reader: &mut impl BufRead, method: &str) -> Result<Head, Trouble> {
    let (status, minor, headers) = loop {
        let mut room = MAX_HEAD;
        let line = read_line(reader, &mut room)?;
        let (version, rest) = line.split_once(' ').ok_or(BAD)?;
        let minor = version.strip_prefix("HTTP/1.").ok_or(BAD)?.to_owned();
        let status = rest.get(..3).and_then(|status| status.parse::<u16>().ok()).ok_or(BAD)?;
        let headers = read_headers(reader, &mut room)?;
        // It says that it is not done yet.
        if !(100..200).contains(&status) || status == 101 {
            break (status, minor, headers);
        }
    };
    let stays = match minor.as_str() {
        "0" => has(&headers, "connection", "keep-alive"),
        _ => !has(&headers, "connection", "close"),
    };
    let body = if method == "HEAD" || matches!(status, 204 | 304) {
        Body::None
    } else if values(&headers, "transfer-encoding").next().is_some() {
        if !has(&headers, "transfer-encoding", "chunked") {
            return Err(BAD);
        }
        Body::Pieces
    } else {
        message::length(&headers)?.map_or(Body::Open, Body::Long)
    };
    let stays = stays && !matches!(body, Body::Open);
    Ok(Head { status, headers, body, stays })
}

/// What went wrong with a connection, in words.
fn told(why: &io::Error, patience: Duration) -> String {
    match why.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => {
            format!("nothing came for {} seconds", patience.as_secs_f64())
        }
        ErrorKind::ConnectionRefused => "nothing is listening there".into(),
        ErrorKind::ConnectionReset | ErrorKind::BrokenPipe | ErrorKind::UnexpectedEof => {
            "it hung up in the middle".into()
        }
        _ => why.to_string(),
    }
}

/// Connects to a server, or to what stands in between. `is_through` says that this may not
/// understand what is said.
fn connect(question: &Question, proxy: Option<&Proxy>, is_through: bool) -> Result<Line, String> {
    let Question { url, patience, .. } = question;
    let to = proxy.map_or(url, |proxy| &proxy.url);
    let mut stream = open(to, *patience)?;
    if let Some(proxy) = proxy
        && (url.is_secure || is_through)
    {
        proxy.tunnel(&mut stream, url, *patience)?;
    }
    let wire = if url.is_secure { secured(stream, url, *patience)? } else { Wire::plain(stream) };
    Ok(Line { key: String::new(), reader: BufReader::new(wire), since: Instant::now() })
}

/// Connects to the first address of a host that answers.
fn open(url: &Url, patience: Duration) -> Result<TcpStream, String> {
    let (host, port) = url.place();
    let addresses =
        (host, port).to_socket_addrs().map_err(|_| format!("there is no host `{host}`"))?;
    let mut last = format!("there is no host `{host}`");
    for address in addresses {
        match TcpStream::connect_timeout(&address, patience) {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                let _ = stream.set_read_timeout(Some(patience));
                let _ = stream.set_write_timeout(Some(patience));
                return Ok(stream);
            }
            Err(why) => last = told(&why, patience),
        }
    }
    Err(last)
}

/// What the network may want requests to go through, as the environment says.
struct Proxy {
    url: Url,
}

impl Proxy {
    fn for_url(url: &Url) -> Result<Option<Proxy>, String> {
        let variable = |name: &str| {
            let found = std::env::var(name.to_ascii_lowercase()).or_else(|_| std::env::var(name));
            found.ok().filter(|value| !value.is_empty())
        };
        let (host, _) = url.place();
        let is_here = host == "localhost"
            || host.parse::<std::net::IpAddr>().is_ok_and(|address| address.is_loopback());
        let name = if url.is_secure { "HTTPS_PROXY" } else { "HTTP_PROXY" };
        let Some(proxy) = variable(name).filter(|_| !is_here) else { return Ok(None) };
        if variable("NO_PROXY").is_some_and(|names| goes_past(&names, host)) {
            return Ok(None);
        }
        let proxy = if proxy.contains("://") { proxy } else { format!("http://{proxy}") };
        let wrong = |why| format!("`{name}` can't be used: {why}");
        let url = Url::read(&proxy).map_err(wrong)?;
        if url.is_secure {
            return Err(wrong("a proxy begins with `http://`"));
        }
        Ok(Some(Proxy { url }))
    }

    /// Asks to be put through to a server, so that nobody in between can read along.
    fn tunnel(&self, stream: &mut TcpStream, to: &Url, patience: Duration) -> Result<(), String> {
        let (host, port) = to.place();
        let host = if host.contains(':') { format!("[{host}]") } else { host.into() };
        let mut head = format!("CONNECT {host}:{port} HTTP/1.1\r\nhost: {host}:{port}\r\n");
        if let Some((user, password)) = &self.url.user {
            head += &format!("proxy-authorization: {}\r\n", basic(user, password));
        }
        head += "\r\n";
        let wrong = |why: io::Error| format!("the proxy: {}", told(&why, patience));
        stream.write_all(head.as_bytes()).map_err(wrong)?;
        // Byte by byte, as nothing after the headers may be lost.
        let mut answer = Vec::new();
        while !answer.ends_with(b"\r\n\r\n") && answer.len() < 1 << 16 {
            let mut byte = [0];
            stream.read_exact(&mut byte).map_err(wrong)?;
            answer.push(byte[0]);
        }
        let answer = String::from_utf8_lossy(&answer);
        let status = answer.split(' ').nth(1).unwrap_or_default();
        if status == "200" {
            return Ok(());
        }
        let line = answer.lines().next().unwrap_or_default();
        Err(format!("the proxy refused: {}", line.split_once(' ').map_or("", |line| line.1)))
    }
}

/// Whether a host is among those that need no proxy.
fn goes_past(names: &str, host: &str) -> bool {
    names.split(',').map(str::trim).filter(|name| !name.is_empty()).any(|name| {
        let name = name.trim_start_matches("*.").trim_start_matches('.');
        name == "*"
            || host.eq_ignore_ascii_case(name)
            || host.len() > name.len()
                && host.as_bytes()[host.len() - name.len() - 1] == b'.'
                && host.is_char_boundary(host.len() - name.len())
                && host[host.len() - name.len()..].eq_ignore_ascii_case(name)
    })
}

#[cfg(not(feature = "https"))]
fn secured(_: TcpStream, _: &Url, _: Duration) -> Result<Wire, String> {
    Err("this Ghost was built without `https`".into())
}

#[cfg(feature = "https")]
fn secured(stream: TcpStream, url: &Url, patience: Duration) -> Result<Wire, String> {
    use rustls::pki_types::ServerName;
    let (host, _) = url.place();
    let name = ServerName::try_from(host.to_string());
    let name = name.map_err(|_| format!("`{host}` is not the name of a host"))?;
    let config = secure::config()?;
    let line = rustls::ClientConnection::new(config, name).map_err(|why| why.to_string())?;
    // The first letter goes out once both sides know who the other is.
    Wire::secret(stream, line).map_err(|why| {
        let inner = why.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>());
        inner.map_or_else(|| told(&why, patience), secure::told)
    })
}

/// Whom to believe.
#[cfg(feature = "https")]
mod secure {
    use rustls::pki_types::CertificateDer;
    use rustls::pki_types::pem::PemObject;
    use rustls::{CertificateError, ClientConfig, Error, RootCertStore};
    use std::sync::{Arc, OnceLock};

    /// It takes a moment to make, and never changes.
    pub(super) fn config() -> Result<Arc<ClientConfig>, String> {
        static CONFIG: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
        CONFIG.get_or_init(make).clone()
    }

    fn make() -> Result<Arc<ClientConfig>, String> {
        let mut roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        // A company may have authorities of its own.
        if let Some(path) = std::env::var_os("SSL_CERT_FILE").filter(|path| !path.is_empty()) {
            let wrong = |why: String| format!("`SSL_CERT_FILE` can't be used: {why}");
            let found =
                CertificateDer::pem_file_iter(&path).map_err(|why| wrong(why.to_string()))?;
            roots.add_parsable_certificates(found.filter_map(Result::ok));
        }
        // The other one there is adds two more megabytes for safety against computers that
        // nobody has yet. Changing to it is a matter of this line.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|why| why.to_string())?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Arc::new(config))
    }

    /// What is wrong with the other side, in words.
    pub(super) fn told(why: &Error) -> String {
        let what = match why {
            Error::InvalidCertificate(CertificateError::Expired)
            | Error::InvalidCertificate(CertificateError::ExpiredContext { .. }) => {
                "its certificate has expired"
            }
            Error::InvalidCertificate(CertificateError::NotValidForName)
            | Error::InvalidCertificate(CertificateError::NotValidForNameContext { .. }) => {
                "its certificate is for another host"
            }
            Error::InvalidCertificate(CertificateError::UnknownIssuer) => {
                "nobody that is trusted has signed its certificate"
            }
            _ => return format!("no safe connection could be made: {why}"),
        };
        what.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read() {
        let read = |text: &str| {
            Url::read(text).map(|url| format!("{} {} {:?}", url.origin(), url.target, url.user))
        };
        for (text, want) in [
            ("http://a.b", "http://a.b / None"),
            ("HTTPS://A.b:443/x y?z#q", "https://a.b /x%20y?z None"),
            ("http://a.b:81?x=%20é", "http://a.b:81 /?x=%20%C3%A9 None"),
            ("http://a%40:b@[::1]:80/", "http://[::1] / Some((\"a@\", \"b\"))"),
        ] {
            assert_eq!(read(text).as_deref(), Ok(want), "{text}");
        }
        for text in ["a.b", "ftp://a", "http://", "http:///a", "http://a b/", "http://a:b/"] {
            assert!(read(text).is_err(), "{text}");
        }
        assert_eq!(Url::read("http://[::1]:81/").unwrap().place(), ("::1", 81));
    }

    #[test]
    fn some_hosts_need_no_proxy() {
        for (names, host, want) in [
            ("a.b", "a.b", true),
            (".a.b,c", "x.a.b", true),
            ("*.a.b", "x.a.b", true),
            ("a.b", "xa.b", false),
            ("*", "x", true),
            ("", "x", false),
        ] {
            assert_eq!(goes_past(names, host), want, "{names} {host}");
        }
    }

    /// The status, the body and whether another may follow.
    fn read_reply(mut text: &[u8], method: &str) -> Option<(u16, Vec<u8>, bool)> {
        let head = read_head(&mut text, method).ok()?;
        let (body, is_over) = body::read(text, head.body, false).ok()?;
        Some((head.status, body, head.stays && is_over))
    }

    #[test]
    fn answers_are_read() {
        let read = |method: &str, text: &str| {
            read_reply(text.as_bytes(), method)
                .map(|(status, body, stays)| (status, String::from_utf8(body).unwrap(), stays))
        };
        let ok = |body: &str, stays| Some((200, body.to_string(), stays));
        assert_eq!(read("GET", "HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nabc"), ok("ab", true));
        assert_eq!(read("GET", "HTTP/1.1 200\r\n\r\nabc"), ok("abc", false));
        assert_eq!(read("HEAD", "HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n"), ok("", true));
        let pieces = "HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n2\r\nab\r\n0\r\n\r\n";
        assert_eq!(read("GET", pieces), ok("ab", true));
        let early = "HTTP/1.1 103 Early Hints\r\na: b\r\n\r\nHTTP/1.0 200 OK\r\n\r\nx";
        assert_eq!(read("GET", early), ok("x", false));
        for text in ["", "HTTP/2 200 OK\r\n\r\n", "HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\na"] {
            assert_eq!(read("GET", text), None, "{text:?}");
        }
    }

    #[test]
    fn damaged_answers_are_no_trouble() {
        for whole in [
            &b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nSet-Cookie: a=1\r\n\r\nabcd"[..],
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
                3\r\nabc\r\n0\r\n\r\n",
        ] {
            super::super::message::tests::damage(whole, |reply| {
                let _ = read_reply(reply, "GET");
            });
        }
        super::super::message::tests::damage("http://a:b@é.c:80/x?y#z".as_bytes(), |text| {
            if let Ok(url) = Url::read(&String::from_utf8_lossy(text)) {
                // Nothing in an address can begin another header.
                assert!(!url.target.contains(|it: char| it.is_control() || it == ' '), "{text:?}");
                assert!(
                    !url.origin().contains(|it: char| it.is_control() || it == ' '),
                    "{text:?}"
                );
            }
        });
    }
}
