//! The body of an answer, read as it comes, however it says where it ends.

use super::gzip::{Unpacker, Waiting};
use super::message::{Trouble, end_piece, piece_length};
use crate::ops::MAX_TEXT;
use std::io::{self, BufRead, ErrorKind, Read};

/// How to know where a body ends.
#[derive(Clone, Copy, Debug)]
pub(super) enum Body {
    None,
    Long(u64),
    Pieces,
    /// It goes on until the server hangs up.
    Open,
}

/// What there is of a body, and nothing that comes after it.
struct Coming<R> {
    reader: R,
    body: Body,
    /// How much there is until the end, or until that of a piece.
    left: u64,
    is_begun: bool,
}

impl<R: Waiting> Coming<R> {
    fn new(reader: R, body: Body) -> Self {
        let left = match body {
            Body::Long(length) => length,
            Body::Open => u64::MAX,
            Body::None | Body::Pieces => 0,
        };
        Coming { reader, body, left, is_begun: false }
    }

    /// Goes on to the next piece if this one is over. It answers how much is left.
    fn left(&mut self) -> io::Result<u64> {
        if self.left == 0 && matches!(self.body, Body::Pieces) {
            if std::mem::replace(&mut self.is_begun, true) {
                end_piece(&mut self.reader).map_err(told)?;
            }
            self.left = piece_length(&mut self.reader).map_err(told)? as u64;
            if self.left == 0 {
                self.body = Body::None;
            }
        }
        Ok(self.left)
    }

    /// Notes what has been read, which can only be nothing where that is the end.
    fn took(&mut self, count: usize) -> io::Result<()> {
        if count == 0 && !matches!(self.body, Body::Open) {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        if !matches!(self.body, Body::Open) {
            self.left -= count as u64;
        }
        Ok(())
    }
}

fn told(trouble: Trouble) -> io::Error {
    match trouble {
        Trouble::Lost(why) => why,
        Trouble::Refused(_) => io::Error::other("what it answered is not HTTP"),
    }
}

impl<R: Waiting> Read for Coming<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let left = self.left()?;
        if left == 0 || into.is_empty() {
            return Ok(0);
        }
        let end = left.min(into.len() as u64) as usize;
        let count = self.reader.read(&mut into[..end])?;
        self.took(count)?;
        Ok(count)
    }
}

impl<R: Waiting> BufRead for Coming<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        let left = self.left()?;
        if left == 0 {
            return Ok(&[]);
        }
        let is_open = matches!(self.body, Body::Open);
        let bytes = self.reader.fill_buf()?;
        if bytes.is_empty() && !is_open {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        Ok(&bytes[..left.min(bytes.len() as u64) as usize])
    }

    fn consume(&mut self, count: usize) {
        self.reader.consume(count);
        if !matches!(self.body, Body::Open) {
            self.left -= count as u64;
        }
    }
}

impl<R: Waiting> Waiting for Coming<R> {
    fn has_more(&self) -> bool {
        self.left > 0 && self.reader.has_more()
    }
}

/// Reads a body to its end, and answers whether another answer can follow it.
pub(super) fn read(
    reader: impl Waiting,
    body: Body,
    is_packed: bool,
) -> io::Result<(Vec<u8>, bool)> {
    let most = MAX_TEXT as u64;
    let long = || io::Error::other("the answer is too long");
    if matches!(body, Body::Long(length) if length > most) {
        return Err(long());
    }
    let mut coming = Coming::new(reader, body);
    let mut bytes = Vec::new();
    if is_packed {
        Unpacker::new(&mut coming).take(most + 1).read_to_end(&mut bytes)?;
    } else {
        coming.by_ref().take(most + 1).read_to_end(&mut bytes)?;
    }
    if bytes.len() > MAX_TEXT {
        return Err(long());
    }
    Ok((bytes, is_over(&mut coming)?))
}

/// Hands a body on as it comes, until nobody wants it any more. The answer is as for [`read`].
pub(super) fn pass(
    reader: impl Waiting,
    body: Body,
    is_packed: bool,
    mut to: impl FnMut(&[u8]) -> bool,
) -> io::Result<bool> {
    let mut go = |from: &mut dyn BufRead| {
        loop {
            let bytes = match from.fill_buf() {
                Ok(bytes) => bytes,
                Err(why) if why.kind() == ErrorKind::Interrupted => continue,
                Err(why) => return Err(why),
            };
            if bytes.is_empty() {
                return Ok(());
            }
            let count = bytes.len();
            if !to(bytes) {
                return Err(ErrorKind::ConnectionAborted.into());
            }
            from.consume(count);
        }
    };
    let mut coming = Coming::new(reader, body);
    if is_packed { go(&mut Unpacker::new(&mut coming)) } else { go(&mut coming) }?;
    is_over(&mut coming)
}

/// Whether nothing is left of a body, and the connection is still open.
fn is_over(coming: &mut Coming<impl Waiting>) -> io::Result<bool> {
    let is_open = matches!(coming.body, Body::Open);
    Ok(!is_open && coming.fill_buf()?.is_empty())
}

#[cfg(test)]
mod tests {
    use super::super::gzip::Packer;
    use super::super::message::tests::damage;
    use super::*;
    use std::io::BufReader;

    /// Reads a body in both ways, which has to be the same.
    fn both(text: &[u8], body: Body, is_packed: bool) -> Option<(Vec<u8>, bool)> {
        let whole = read(text, body, is_packed).ok();
        let mut bytes = Vec::new();
        let reader = BufReader::with_capacity(5, text);
        let stays = pass(reader, body, is_packed, |more| {
            bytes.extend_from_slice(more);
            true
        });
        assert_eq!(whole, stays.ok().map(|stays| (bytes, stays)), "{body:?} {text:?}");
        whole
    }

    #[test]
    fn a_body_ends_where_it_says() {
        let text = |text: &str, stays| Some((text.as_bytes().to_vec(), stays));
        assert_eq!(both(b"abcdef", Body::Long(3), false), text("abc", true));
        assert_eq!(both(b"ab", Body::Long(3), false), None);
        assert_eq!(both(b"ab", Body::Open, false), text("ab", false));
        assert_eq!(both(b"ab", Body::None, false), text("", true));
        assert_eq!(
            both(b"2\r\nab\r\n1;x\r\nc\r\n0\r\n\r\nmore", Body::Pieces, false),
            text("abc", true)
        );
        for wrong in ["2\r\nabc\r\n0\r\n\r\n", "2\r\nab\r\n", "x\r\nab\r\n0\r\n\r\n", "2\r\nab"] {
            assert_eq!(both(wrong.as_bytes(), Body::Pieces, false), None, "{wrong}");
        }
    }

    #[test]
    fn a_body_can_be_packed() {
        let text = "tower ".repeat(3000).into_bytes();
        let packed = Packer::default().pack(&text, true);
        let length = packed.len() as u64;
        assert_eq!(both(&packed, Body::Open, true), Some((text.clone(), false)));
        assert_eq!(both(&packed, Body::Long(length), true), Some((text.clone(), true)));
        assert_eq!(both(&packed, Body::Long(length - 1), true), None);
        // Whatever comes behind it belongs to nothing, so nothing can follow.
        let more = [&packed[..], b"more"].concat();
        assert_eq!(both(&more, Body::Long(length + 4), true), Some((text.clone(), false)));
        let mut pieces = Vec::new();
        for piece in packed.chunks(7) {
            pieces.extend_from_slice(format!("{:x}\r\n", piece.len()).as_bytes());
            pieces.extend_from_slice(&[piece, b"\r\n"].concat());
        }
        pieces.extend_from_slice(b"0\r\n\r\n");
        assert_eq!(both(&pieces, Body::Pieces, true), Some((text, true)));
        damage(&pieces, |bytes| {
            both(bytes, Body::Pieces, true);
        });
    }
}
