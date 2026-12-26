//! `url`: addresses, taken apart and put together (RFC 3986).

use super::Args;
use super::options::Options;
use crate::display;
use crate::fault::{Fault, Kind};
use crate::machine::Machine;
use crate::ops::fault;
use crate::value::{Arity, Gc, Key, Map, Outcome, Value};

pub(super) const METHODS: super::Functions = &[
    ("build", "url.build()", Arity(1, 1), build),
    ("decode", "url.decode()", Arity(1, 1), |machine, args| {
        let text = machine.string(args, 0)?;
        let text = decoded(args, &text)?;
        machine.text(text)
    }),
    ("encode", "url.encode()", Arity(1, 1), |machine, args| {
        let text = machine.string(args, 0)?;
        let mut out = String::new();
        encoded(&mut out, &text, |_| false);
        machine.text(out)
    }),
    ("join", "url.join()", Arity(2, 2), |machine, args| {
        let (base, address) = (machine.string(args, 0)?, machine.string(args, 1)?);
        let text = joined(&Address::new(&base), &Address::new(&address));
        machine.text(text)
    }),
    ("parse", "url.parse()", Arity(1, 1), parse),
];

/// Writes a text so that nothing in it has a meaning in an address.
#[cfg(feature = "http")]
pub(crate) fn encode(out: &mut String, text: &str) {
    encoded(out, text, |_| false);
}

/// Where an address leads that is written on the page of another.
#[cfg(feature = "http")]
pub(crate) fn join(base: &str, address: &str) -> String {
    joined(&Address::new(base), &Address::new(address))
}

/// Writes a text so that nothing in it has a meaning in an address, but for what `is_kept`.
fn encoded(out: &mut String, text: &str, is_kept: impl Fn(u8) -> bool) {
    for byte in text.bytes() {
        let is_plain = byte.is_ascii_alphanumeric() || b"-._~".contains(&byte);
        if is_plain || is_kept(byte) {
            out.push(byte.into());
        } else {
            let digit = |number: u8| char::from(b"0123456789ABCDEF"[usize::from(number)]);
            out.extend(['%', digit(byte >> 4), digit(byte & 15)]);
        }
    }
}

/// The byte that a `%` and two digits stand for.
fn escape(rest: &[u8]) -> Option<u8> {
    let digit = |index| char::from(*rest.get(index)?).to_digit(16);
    let (high, low) = (digit(1)?, digit(2)?);
    (rest[0] == b'%').then_some((high * 16 + low) as u8)
}

fn decoded(args: Args, text: &str) -> Outcome<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while let Some(&byte) = text.as_bytes().get(at) {
        if byte != b'%' {
            out.push(byte);
            at += 1;
            continue;
        }
        let Some(byte) = escape(&text.as_bytes()[at..]) else {
            let name = args.name;
            let wrong: String = text[at..].chars().take(3).collect();
            let message = format!("`{name}` expects two digits after a `%`, got `{wrong}`");
            let help = "a `%` itself is written `%25`";
            return Err(Box::new(Fault::new(Kind::Value, message).with_help(help)));
        };
        out.push(byte);
        at += 3;
    }
    String::from_utf8(out).map_err(|_| {
        fault(Kind::Value, format!("`{}` can't read this: it stands for no text", args.name))
    })
}

/// The parts of an address, as they are written.
#[derive(Clone, Copy, Default)]
struct Address<'a> {
    scheme: Option<&'a str>,
    /// Who and where: `name:password@host:port`.
    place: Option<&'a str>,
    path: &'a str,
    query: Option<&'a str>,
    fragment: Option<&'a str>,
}

impl<'a> Address<'a> {
    /// Any text is one, if only a path.
    fn new(text: &'a str) -> Address<'a> {
        let (rest, fragment) = parted(text, "#");
        let (mut path, query) = parted(rest, "?");
        let mut address = Address { fragment, query, ..Address::default() };
        if let Some((scheme, rest)) = path.split_once(':')
            && is_scheme(scheme)
        {
            address.scheme = Some(scheme);
            path = rest;
        }
        if let Some(rest) = path.strip_prefix("//") {
            let end = rest.find('/').unwrap_or(rest.len());
            address.place = Some(&rest[..end]);
            path = &rest[end..];
        }
        address.path = path;
        address
    }

    fn text(&self) -> String {
        let mut out = String::new();
        if let Some(scheme) = self.scheme {
            out.extend([scheme, ":"]);
        }
        if let Some(place) = self.place {
            out.extend(["//", place]);
        }
        out.push_str(self.path);
        for (mark, part) in [("?", self.query), ("#", self.fragment)] {
            out.extend(part.into_iter().flat_map(|part| [mark, part]));
        }
        out
    }
}

fn is_scheme(text: &str) -> bool {
    text.starts_with(|first: char| first.is_ascii_alphabetic())
        && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(&byte))
}

/// What comes before a mark, and what after it if it is there.
fn parted<'a>(text: &'a str, mark: &str) -> (&'a str, Option<&'a str>) {
    text.split_once(mark).map_or((text, None), |(before, after)| (before, Some(after)))
}

/// Where an address leads that is written on the page of another.
fn joined(base: &Address, address: &Address) -> String {
    let mut to = *address;
    if to.scheme.is_some() {
        return to.text();
    }
    to.scheme = base.scheme;
    if to.place.is_some() {
        return to.text();
    }
    to.place = base.place;
    if to.path.is_empty() {
        to.path = base.path;
        to.query = to.query.or(base.query);
        return to.text();
    }
    let folder = match base.path.rfind('/') {
        Some(end) => &base.path[..=end],
        None if base.place.is_some() => "/",
        None => "",
    };
    let path = if to.path.starts_with('/') { to.path.into() } else { [folder, to.path].concat() };
    let mut parts: Vec<&str> = Vec::new();
    let is_absolute = path.starts_with('/');
    for part in path.split('/').skip(usize::from(is_absolute)) {
        match part {
            "." => {}
            // From the top, there is nowhere to go up to.
            ".." if parts.last().is_some_and(|last| *last != "..") => drop(parts.pop()),
            ".." if is_absolute => {}
            _ => parts.push(part),
        }
    }
    // One that ends in a folder still does.
    if path.ends_with("/.") || path.ends_with("/..") {
        parts.push("");
    }
    let path = [if is_absolute { "/" } else { "" }, &parts.join("/")].concat();
    to.path = &path;
    to.text()
}

/// `url.parse(address)`: a map with the parts that it has.
fn parse(machine: &mut Machine, args: Args) -> Outcome {
    let text = machine.string(args, 0)?;
    let address = Address::new(&text);
    let map = machine.heap.add(Map::default());
    let mut parts = Vec::new();
    if let Some(scheme) = address.scheme {
        parts.push(("scheme", machine.heap.string(scheme.to_ascii_lowercase())));
    }
    if let Some(place) = address.place {
        let (who, place) = match place.rsplit_once('@') {
            Some((who, place)) => (Some(who), place),
            None => (None, place),
        };
        if let Some(who) = who {
            let (user, password) = parted(who, ":");
            let user = decoded(args, user)?;
            parts.push(("user", machine.heap.string(user)));
            if let Some(password) = password {
                let password = decoded(args, password)?;
                parts.push(("password", machine.heap.string(password)));
            }
        }
        // The address of a machine may have colons itself, in square brackets.
        let end = place.rfind(']').map_or(0, |end| end + 1);
        let (host, port) = match place[end..].split_once(':') {
            Some((more, port)) => (&place[..end + more.len()], port),
            None => (place, ""),
        };
        parts.push(("host", machine.heap.string(host.to_lowercase())));
        if !port.is_empty() {
            let is_number = port.bytes().all(|digit| digit.is_ascii_digit());
            let Some(port) = port.parse::<u16>().ok().filter(|_| is_number) else {
                let message = format!("`url.parse()` can't read `{port}` as a port");
                let help = "a port is a number up to 65535";
                return Err(Box::new(Fault::new(Kind::Value, message).with_help(help)));
            };
            parts.push(("port", Value::Integer(port.into())));
        }
    }
    parts.push(("path", machine.heap.string(address.path)));
    let query = query(machine, args, address.query.unwrap_or_default())?;
    parts.push(("query", Value::Map(query)));
    if let Some(fragment) = address.fragment {
        parts.push(("fragment", machine.heap.string(fragment)));
    }
    for (name, value) in parts {
        let name = machine.heap.string(name);
        map.set(&mut machine.heap, Key::new(name).expect("a string is a key"), value);
    }
    Ok(Value::Map(map))
}

/// The names and values after a `?`. A name that is there several times has a list.
fn query(machine: &mut Machine, args: Args, text: &str) -> Outcome<Gc<Map>> {
    let map = machine.heap.add(Map::default());
    for part in text.split('&').filter(|part| !part.is_empty()) {
        let (name, value) = parted(part, "=");
        let name = decoded(args, &name.replace('+', " "))?;
        let value = decoded(args, &value.unwrap_or_default().replace('+', " "))?;
        let (name, value) = (machine.heap.string(name), machine.heap.string(value));
        let name = Key::new(name).expect("a string is a key");
        let value = match map.get(name) {
            None => value,
            Some(Value::List(list)) => {
                list.push(value);
                continue;
            }
            Some(first) => machine.heap.list(vec![first, value]),
        };
        map.set(&mut machine.heap, name, value);
    }
    Ok(map)
}

const PARTS: [&str; 8] =
    ["scheme", "user", "password", "host", "port", "path", "query", "fragment"];

/// `url.build(parts)`: the address with these parts, which are named as `parse()` does.
fn build(machine: &mut Machine, args: Args) -> Outcome {
    let options = Options::new(machine, args, 0, &PARTS)?;
    let mut part = |name: &str| -> Outcome<Option<String>> {
        match options.get(machine, name) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.to_string())),
            Some(other) => Err(options.refuse(name, "a string", other, false)),
        }
    };
    let mut out = String::new();
    if let Some(scheme) = part("scheme")? {
        if !is_scheme(&scheme) {
            let message = format!("`url.build()` can't use `{scheme}` as a scheme");
            let help = "a scheme is only a name, such as `https`";
            return Err(Box::new(Fault::new(Kind::Value, message).with_help(help)));
        }
        out.extend([&scheme, ":"]);
    }
    let (user, password) = (part("user")?, part("password")?);
    let (host, path, fragment) = (part("host")?, part("path")?, part("fragment")?);
    // What is escaped already stays so, as `parse()` leaves it.
    let written = |out: &mut String, text: &str, kept: &[u8]| {
        let mut rest = text;
        while let Some(at) = rest.find('%') {
            encoded(out, &rest[..at], |byte| kept.contains(&byte));
            let is_escape = escape(&rest.as_bytes()[at..]).is_some();
            out.push_str(if is_escape { "%" } else { "%25" });
            rest = &rest[at + 1..];
        }
        encoded(out, rest, |byte| kept.contains(&byte));
    };
    if let Some(host) = &host {
        out.push_str("//");
        if let Some(user) = user {
            encoded(&mut out, &user, |_| false);
            if let Some(password) = password {
                out.push(':');
                encoded(&mut out, &password, |_| false);
            }
            out.push('@');
        }
        if host.contains(|letter: char| "/?#@\\".contains(letter) || letter.is_whitespace()) {
            let message = format!("`url.build()` can't use `{host}` as a host");
            let help = "a host is only a name, such as `ghostlang.org`";
            return Err(Box::new(Fault::new(Kind::Value, message).with_help(help)));
        }
        out.push_str(host);
        match options.get(machine, "port") {
            None => {}
            Some(Value::Integer(port @ 0..=0xffff)) => out.push_str(&format!(":{port}")),
            Some(other) => {
                let is_number = matches!(other, Value::Integer(_) | Value::Decimal(_));
                return Err(options.refuse("port", "a number up to 65535", other, is_number));
            }
        }
    }
    let path = path.unwrap_or_default();
    if host.is_some() && !path.is_empty() && !path.starts_with('/') {
        out.push('/');
    }
    written(&mut out, &path, b"/:@!$&'()*+,;=");
    if let Some(query) = options.get(machine, "query") {
        let Value::Map(query) = query else {
            return Err(options.refuse("query", "a map", query, false));
        };
        write_query(&mut out, &options, query, '?')?;
    }
    if let Some(fragment) = fragment {
        out.push('#');
        written(&mut out, &fragment, b"/?:@!$&'()*+,;=");
    }
    machine.text(out)
}

/// Writes the names and values in a map after an address. `mark` comes before the first.
pub(super) fn write_query(
    out: &mut String,
    options: &Options,
    query: Gc<Map>,
    mut mark: char,
) -> Outcome<()> {
    for (name, value) in query.snapshot() {
        let values = match value {
            Value::List(values) => values.snapshot(),
            value => vec![value],
        };
        for value in values {
            let text = match value {
                Value::Null => continue,
                Value::String(text) => text.to_string(),
                Value::Bool(_) | Value::Integer(_) | Value::Decimal(_) | Value::Date(_) => {
                    display::text(value)
                }
                other => {
                    let wanted = "text, a number, a boolean, a date or a list of these";
                    let name = format!("query.{}", display::text(name));
                    return Err(options.refuse(&name, wanted, other, false));
                }
            };
            out.push(mark);
            encoded(out, &display::text(name), |_| false);
            out.push('=');
            encoded(out, &text, |_| false);
            mark = '&';
        }
    }
    Ok(())
}
