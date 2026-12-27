//! What requests and answers are made of when they are sent (RFC 9110 and 9112).

use crate::ops::MAX_TEXT;
use std::io::{self, BufRead, ErrorKind, Read};

/// The most bytes a message may have before its body.
pub(super) const MAX_HEAD: usize = 1 << 20;

/// The names, in small letters, and values of headers.
pub(super) type Headers = Vec<(String, String)>;

/// Why there is no request to answer.
#[derive(Debug)]
pub(super) enum Trouble {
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

pub(super) const BAD: Trouble = Trouble::Refused(400);

/// Reads a line without its ending, taking it from the room that is left.
pub(super) fn read_line(reader: &mut impl BufRead, room: &mut usize) -> Result<String, Trouble> {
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
pub(super) fn is_token(text: &str) -> bool {
    let is_fine = |byte: u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte);
    !text.is_empty() && text.bytes().all(is_fine)
}

/// Reads headers up to the empty line after them.
pub(super) fn read_headers(
    reader: &mut impl BufRead,
    room: &mut usize,
) -> Result<Headers, Trouble> {
    let mut headers = Vec::new();
    loop {
        let line = read_line(reader, room)?;
        if line.is_empty() {
            return Ok(headers);
        }
        let (name, value) = line.split_once(':').ok_or(BAD)?;
        if !is_token(name) {
            return Err(BAD);
        }
        headers.push((name.to_ascii_lowercase(), value.trim_matches([' ', '\t']).to_owned()));
    }
}

/// All values that one header has.
pub(super) fn values<'a>(headers: &'a Headers, name: &str) -> impl Iterator<Item = &'a str> {
    headers.iter().filter(move |header| header.0 == name).map(|header| header.1.as_str())
}

/// Whether a header has a word, in a list with commas.
pub(super) fn has(headers: &Headers, name: &str, word: &str) -> bool {
    values(headers, name)
        .flat_map(|value| value.split(','))
        .any(|part| part.trim().eq_ignore_ascii_case(word))
}

/// How long a body is, if the headers say so.
pub(super) fn length(headers: &Headers) -> Result<Option<u64>, Trouble> {
    let mut found = None;
    for value in values(headers, "content-length") {
        // A sign is not allowed, though it would be read.
        let is_number = !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
        let length = value.parse::<u64>().ok().filter(|_| is_number).ok_or(BAD)?;
        if found.is_some_and(|found| found != length) {
            return Err(BAD);
        }
        found = Some(length);
    }
    Ok(found)
}

/// Reads a body that comes in pieces, each after a line with its length.
pub(super) fn read_pieces(reader: &mut impl BufRead, most: usize) -> Result<Vec<u8>, Trouble> {
    let mut body = Vec::new();
    loop {
        let length = piece_length(reader)?;
        if length > most.min(MAX_TEXT) - body.len() {
            return Err(Trouble::Refused(413));
        }
        if length == 0 {
            return Ok(body);
        }
        let end = body.len() + length;
        reader.by_ref().take(length as u64).read_to_end(&mut body)?;
        if body.len() != end {
            return Err(Trouble::Lost(ErrorKind::UnexpectedEof.into()));
        }
        end_piece(reader)?;
    }
}

/// How long the next piece of a body is. After the last, which has no length, comes nothing.
pub(super) fn piece_length(reader: &mut impl BufRead) -> Result<usize, Trouble> {
    let line = short_line(reader, 4096)?;
    let length = line.split(';').next().unwrap_or_default().trim();
    if length.is_empty() || !length.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    let length = usize::from_str_radix(length, 16).unwrap_or(usize::MAX);
    if length == 0 {
        // More headers may follow, which nothing here has a use for.
        let mut left = MAX_HEAD;
        loop {
            let line = short_line(reader, left)?;
            if line.is_empty() {
                break;
            }
            left -= line.len();
        }
    }
    Ok(length)
}

/// Reads what ends a piece.
pub(super) fn end_piece(reader: &mut impl BufRead) -> Result<(), Trouble> {
    if short_line(reader, 0)?.is_empty() { Ok(()) } else { Err(BAD) }
}

/// A line of those around pieces. One that is too long is none.
fn short_line(reader: &mut impl BufRead, mut room: usize) -> Result<String, Trouble> {
    if reader.fill_buf()?.is_empty() {
        return Err(Trouble::Lost(ErrorKind::UnexpectedEof.into()));
    }
    read_line(reader, &mut room).map_err(|trouble| match trouble {
        Trouble::Refused(_) => BAD,
        lost => lost,
    })
}

/// A text with every `%20` made a space, and so on. What is no escape stays as it is.
pub(super) fn decoded(text: &str) -> String {
    if !text.contains('%') {
        return text.into();
    }
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let digit = |at: usize| char::from(*after.get(at)?).to_digit(16);
        if byte == b'%'
            && let (Some(high), Some(low)) = (digit(0), digit(1))
        {
            bytes.push((high * 16 + low) as u8);
            rest = &after[2..];
        } else {
            bytes.push(byte);
            rest = after;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A path without `//`, `.` and `..`.
pub(super) fn tidied(path: &str) -> String {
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

/// The names and values of a query, or of a form that is sent like one.
pub(super) fn pairs(text: &str) -> Vec<(String, String)> {
    let part = |text: &str| decoded(&text.replace('+', " "));
    text.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
        .map(|(name, value)| (part(name), part(value)))
        .collect()
}

/// The names and values of the cookies in a header. The first of a name counts, which is
/// the one whose path is closest.
pub(super) fn cookies(text: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for pair in text.split(';') {
        let Some((name, value)) = pair.trim().split_once('=') else { continue };
        let value =
            value.strip_prefix('"').and_then(|value| value.strip_suffix('"')).unwrap_or(value);
        if !name.is_empty() && !found.iter().any(|cookie| cookie.0 == name) {
            found.push((name.into(), decoded(value)));
        }
    }
    found
}

/// Something that a form with files has sent.
#[derive(Debug, PartialEq)]
pub(super) struct Field {
    pub name: String,
    /// What the file was called, if it is one.
    pub file: Option<String>,
    pub kind: Option<String>,
    pub content: Vec<u8>,
}

/// Takes the body of a form with files apart (RFC 7578).
pub(super) fn fields(body: &[u8], kind: &str) -> Option<Vec<Field>> {
    let boundary = parameter(kind, "boundary").filter(|mark| !mark.is_empty())?;
    let mark = [b"\r\n--", boundary.as_bytes()].concat();
    // The first mark may be right at the start.
    let mut rest = match body.strip_prefix(&mark[2..]) {
        Some(rest) => rest,
        None => &body[seek(body, &mark)? + mark.len()..],
    };
    let mut fields = Vec::new();
    while !rest.starts_with(b"--") {
        let mut reader = rest.strip_prefix(b"\r\n")?;
        let headers = read_headers(&mut reader, &mut 65_536).ok()?;
        // Where there is no content, its end is the one of the empty line.
        let end = if reader.starts_with(&mark[2..]) { None } else { Some(seek(reader, &mark)?) };
        let content = reader[..end.unwrap_or(0)].to_vec();
        rest = &reader[end.map_or(mark.len() - 2, |end| end + mark.len())..];

        let about = values(&headers, "content-disposition").next()?;
        let file = parameter(about, "filename");
        // Some browsers have sent the whole path.
        let file = file.map(|file| file.rsplit(['/', '\\']).next().unwrap_or_default().to_string());
        let kind = values(&headers, "content-type").next().map(str::to_owned);
        fields.push(Field { name: parameter(about, "name")?, file, kind, content });
    }
    Some(fields)
}

pub(super) fn seek(text: &[u8], wanted: &[u8]) -> Option<usize> {
    let first = *wanted.first()?;
    let mut start = 0;
    loop {
        start += text[start..].iter().position(|byte| *byte == first)?;
        if text[start..].starts_with(wanted) {
            return Some(start);
        }
        start += 1;
    }
}

/// What a header says after its first part, as in `text/html; charset=utf-8`.
pub(super) fn parameter(header: &str, wanted: &str) -> Option<String> {
    let mut rest = header.split_once(';')?.1;
    loop {
        let (name, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let mut value = String::new();
        if let Some(quoted) = after.strip_prefix('"') {
            let mut letters = quoted.char_indices();
            let end = loop {
                match letters.next()? {
                    (at, '"') => break at,
                    // Browsers only write a quote so. A path of Windows has others.
                    (_, '\\') if letters.as_str().starts_with('"') => {
                        value.push('"');
                        letters.next();
                    }
                    (_, letter) => value.push(letter),
                }
            };
            rest = quoted[end + 1..].split_once(';').map_or("", |found| found.1);
            value = value.replace("%22", "\"").replace("%0D%0A", "\n");
        } else {
            let (word, others) = after.split_once(';').unwrap_or((after, ""));
            value.push_str(word.trim_end());
            rest = others;
        }
        if name.trim().eq_ignore_ascii_case(wanted) {
            return Some(value);
        }
    }
}

pub(super) fn title(status: u16) -> &'static str {
    match status {
        100 => "Continue",
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non-Authoritative Information",
        204 => "No Content",
        205 => "Reset Content",
        206 => "Partial Content",
        300 => "Multiple Choices",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Content Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        418 => "I'm a Teapot",
        421 => "Misdirected Request",
        422 => "Unprocessable Content",
        423 => "Locked",
        425 => "Too Early",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        507 => "Insufficient Storage",
        _ => "Something Else",
    }
}

/// What a file is, going by the end of its name.
pub(super) fn kind_of_file(name: &str) -> &'static str {
    let end = name.rsplit('/').next().and_then(|name| name.rsplit_once('.')).map_or("", |it| it.1);
    match end.to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "txt" | "md" | "gs" | "log" => "text/plain; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "bmp" => "image/bmp",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "wasm" => "application/wasm",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "gz" => "application/gzip",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Calls a function with many damaged copies of some bytes, always the same ones.
    pub fn damage(whole: &[u8], mut see: impl FnMut(&[u8])) {
        const ODD: &[u8] = b"\r\n\0:;=\"%&-/ ,0f\xff\xc3";
        let mut state = 0x9e37_79b9_u32;
        let mut next = move |most: usize| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as usize % most
        };
        for _ in 0..if cfg!(miri) { 40 } else { 20_000 } {
            let mut bytes = whole.to_vec();
            for _ in 0..=next(4) {
                let at = next(bytes.len().max(1));
                match next(5) {
                    _ if bytes.is_empty() => bytes.push(ODD[next(ODD.len())]),
                    0 => bytes.truncate(at),
                    1 => drop(bytes.remove(at)),
                    2 => bytes.insert(at, ODD[next(ODD.len())]),
                    3 => bytes[at] = ODD[next(ODD.len())],
                    _ => {
                        let part = bytes[at..(at + next(12)).min(bytes.len())].to_vec();
                        bytes.splice(at..at, part);
                    }
                }
            }
            see(&bytes);
        }
    }

    #[test]
    fn what_programs_send_is_read() {
        let owned = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs.iter().map(|(name, value)| ((*name).into(), (*value).into())).collect()
        };
        assert_eq!(pairs("a=1&b+c=%C3%A9&&d"), owned(&[("a", "1"), ("b c", "é"), ("d", "")]));
        assert_eq!(
            cookies("a=1; b=\"2 3\";c=%20; =4; d"),
            owned(&[("a", "1"), ("b", "2 3"), ("c", " ")])
        );
        assert_eq!(
            [decoded("%41%"), decoded("%zz%4"), decoded("%ff")],
            ["A%", "%zz%4", "\u{fffd}"]
        );
        assert_eq!(parameter("a; b=\"x\\\"y;\"; c=z", "b").as_deref(), Some("x\"y;"));
        assert_eq!(parameter("a; b=\"x\"; C=z ;d", "c").as_deref(), Some("z"));
        assert_eq!(parameter("a; b=\"x", "b"), None);
    }

    const FORM: &str = "--x\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--x\r\n\
        Content-Disposition: form-data; name=\"f\"; filename=\"C:\\\\a\\\\b.txt\"\r\n\
        Content-Type: text/plain\r\n\r\n\r\n-xy\r\n--x--\r\n";

    #[test]
    fn forms_are_taken_apart() {
        let fields = fields(FORM.as_bytes(), "multipart/form-data; boundary=x").unwrap();
        let [first, second] = &fields[..] else { panic!("there are two") };
        assert_eq!((&*first.name, &first.file, &*first.content), ("a", &None, &b"1"[..]));
        assert_eq!((&*second.name, second.file.as_deref()), ("f", Some("b.txt")));
        assert_eq!(
            (second.kind.as_deref(), &*second.content),
            (Some("text/plain"), &b"\r\n-xy"[..])
        );
    }

    #[test]
    fn damaged_messages_are_no_trouble() {
        damage(FORM.as_bytes(), |body| {
            fields(body, "multipart/form-data; boundary=x");
        });
        damage(b"form-data; boundary=\"a\\\"b\"; name=c; a=%C3%A9&b=2; =", |text| {
            let text = String::from_utf8_lossy(text);
            let _ = (parameter(&text, "name"), cookies(&text), pairs(&text), decoded(&text));
            assert!(!tidied(&text).split('/').any(|part| part == ".."));
        });
        damage(b"3;a\r\nabc\r\n10\r\n0123456789abcdef\r\n0\r\nA: b\r\n\r\n", |mut body| {
            assert!(read_pieces(&mut body, 100).map_or(0, |body| body.len()) <= 100);
        });
    }
}
