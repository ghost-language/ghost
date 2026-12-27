//! Bytes packed with gzip (RFC 1951 and 1952), for whoever takes them on the web.

use std::io::{self, BufRead, BufReader, ErrorKind, Read};

/// How far back a piece can be that is there once more.
const WINDOW: usize = 1 << 15;
/// How long such a piece can be.
const LONGEST: usize = 258;
const SHORTEST: usize = 3;
/// How long the codes of letters and distances, and those of lengths, can be.
const MOST_BITS: usize = 15;
const MOST_LENGTH_BITS: usize = 7;
/// The code after which a block ends.
const END: usize = 256;
/// The order in which the lengths of codes for lengths are written.
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// Where the lengths of a code begin and how many more bits it has.
const LENGTHS: [(u16, u8); 29] = steps(3, 4, 8, Some(258));
const DISTANCES: [(u16, u8); 30] = steps(1, 2, 4, None);

const fn steps<const N: usize>(
    first: u16,
    each: usize,
    plain: usize,
    last: Option<u16>,
) -> [(u16, u8); N] {
    let mut all = [(0, 0); N];
    let mut start = first as u32;
    let mut at = 0;
    while at < N {
        let extra = if at < plain { 0 } else { (at / each - 1) as u8 };
        all[at] = (start as u16, extra);
        start += 1 << extra;
        at += 1;
    }
    if let Some(last) = last {
        all[N - 1] = (last, 0);
    }
    all
}

/// The check that stands at the end.
#[derive(Clone, Copy, Default)]
pub(super) struct Sum(u32);

impl Sum {
    pub fn add(&mut self, bytes: &[u8]) {
        const TABLES: [[u32; 256]; 8] = tables();
        let mut sum = !self.0;
        let (words, rest) = bytes.as_chunks::<8>();
        for word in words {
            let low = sum ^ u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
            sum = TABLES[7][(low & 255) as usize]
                ^ TABLES[6][(low >> 8 & 255) as usize]
                ^ TABLES[5][(low >> 16 & 255) as usize]
                ^ TABLES[4][(low >> 24) as usize]
                ^ TABLES[3][word[4] as usize]
                ^ TABLES[2][word[5] as usize]
                ^ TABLES[1][word[6] as usize]
                ^ TABLES[0][word[7] as usize];
        }
        for byte in rest {
            sum = TABLES[0][((sum ^ *byte as u32) & 255) as usize] ^ sum >> 8;
        }
        self.0 = !sum;
    }
}

const fn tables() -> [[u32; 256]; 8] {
    let mut all = [[0; 256]; 8];
    let mut byte = 0;
    while byte < 256 {
        let mut sum = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            sum = if sum & 1 == 1 { 0xedb8_8320 ^ sum >> 1 } else { sum >> 1 };
            bit += 1;
        }
        all[0][byte] = sum;
        byte += 1;
    }
    let mut table = 1;
    while table < 8 {
        let mut byte = 0;
        while byte < 256 {
            let before = all[table - 1][byte];
            all[table][byte] = before >> 8 ^ all[0][(before & 255) as usize];
            byte += 1;
        }
        table += 1;
    }
    all
}

// Packing

/// Packs a body, whole or in pieces that can each be read as soon as they are there.
#[derive(Default)]
pub(super) struct Packer {
    sum: Sum,
    length: u32,
    is_begun: bool,
}

impl Packer {
    /// Packs the next bytes. `is_last` says that there are no more.
    pub fn pack(&mut self, bytes: &[u8], is_last: bool) -> Vec<u8> {
        let mut out = Bits::default();
        out.bytes.reserve(bytes.len() / 3 + 64);
        if !self.is_begun {
            self.is_begun = true;
            out.bytes.extend_from_slice(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255]);
        }
        self.sum.add(bytes);
        self.length = self.length.wrapping_add(bytes.len() as u32);
        let mut finder = Finder::new(bytes);
        while !finder.is_over() {
            let from = finder.at;
            let tokens = finder.block();
            write_block(&mut out, &tokens, &bytes[from..finder.at]);
        }
        if is_last {
            // An empty block with codes that are known.
            out.put(0b011, 3);
            out.put(0, 7);
            out.round();
            out.bytes.extend_from_slice(&self.sum.0.to_le_bytes());
            out.bytes.extend_from_slice(&self.length.to_le_bytes());
        } else {
            // An empty one that ends with a whole byte.
            write_stored(&mut out, &[]);
        }
        out.bytes
    }
}

/// Bits, the lowest first.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    held: u64,
    count: u32,
}

impl Bits {
    fn put(&mut self, bits: u32, count: u32) {
        self.held |= (bits as u64) << self.count;
        self.count += count;
        while self.count >= 8 {
            self.bytes.push(self.held as u8);
            self.held >>= 8;
            self.count -= 8;
        }
    }

    /// Goes on to the next whole byte.
    fn round(&mut self) {
        if self.count > 0 {
            self.put(0, 8 - self.count);
        }
    }
}

/// A byte, or a piece that has been there before: how long it is and how far back.
#[derive(Clone, Copy)]
struct Token {
    /// 0 for a byte, which is in place of the distance then.
    length: u16,
    back: u16,
}

/// Looks for what is there more than once.
struct Finder<'a> {
    bytes: &'a [u8],
    at: usize,
    /// Where each group of four bytes was last, and where that was before, both plus one.
    last: Vec<u32>,
    before: Vec<u32>,
    /// How many bits a group is told by.
    bits: u32,
}

impl Finder<'_> {
    /// How many places to look at for each piece.
    const LOOKS: usize = 16;
    /// With one as long as this there is no need to look for a longer one.
    const ENOUGH: usize = 32;

    fn new(bytes: &[u8]) -> Finder<'_> {
        // A few bytes are not worth much of a table.
        let bits = bytes.len().max(1).ilog2().clamp(6, 14);
        Finder {
            bytes,
            at: 0,
            bits,
            last: vec![0; 1 << bits],
            before: vec![0; bytes.len().min(WINDOW)],
        }
    }

    fn is_over(&self) -> bool {
        self.at == self.bytes.len()
    }

    /// Notes that a group begins here, and answers where the last of the kind did.
    fn note(&mut self, at: usize) -> Option<usize> {
        let group = self.bytes.get(at..at + 4)?;
        let group = u32::from_le_bytes([group[0], group[1], group[2], group[3]]);
        let group = group.wrapping_mul(0x9e37_79b1) >> (32 - self.bits);
        let last = std::mem::replace(&mut self.last[group as usize], at as u32 + 1);
        self.before[at % WINDOW] = last;
        (last as usize).checked_sub(1)
    }

    /// The longest piece from here that begins at one of these places.
    fn longest(&self, at: usize, first: Option<usize>, more_than: usize) -> Option<Token> {
        let rest = &self.bytes[at..self.bytes.len().min(at + LONGEST)];
        let (mut best, mut length) = (None, more_than);
        let mut place = first;
        for _ in 0..Self::LOOKS {
            let Some(from) = place.filter(|from| at - from <= WINDOW) else { break };
            if length >= rest.len() {
                break;
            }
            if self.bytes[from + length] == rest[length] {
                let same = same(&self.bytes[from..], rest);
                if same > length {
                    length = same;
                    best = Some(Token { length: same as u16, back: (at - from - 1) as u16 });
                }
            }
            // Where the one before has been overwritten, it leads nowhere further back.
            place = (self.before[from % WINDOW] as usize).checked_sub(1).filter(|it| *it < from);
        }
        best
    }

    /// The next tokens, as many as are worth codes of their own.
    fn block(&mut self) -> Vec<Token> {
        const MOST: usize = 1 << 15;
        let mut tokens = Vec::with_capacity(MOST.min(self.bytes.len() - self.at));
        while tokens.len() < MOST && !self.is_over() {
            let at = self.at;
            let first = self.note(at);
            let Some(mut found) = self.longest(at, first, SHORTEST) else {
                tokens.push(Token { length: 0, back: self.bytes[at] as u16 });
                self.at += 1;
                continue;
            };
            // One that begins a byte later may be longer.
            let mut start = at;
            let mut noted = at + 1;
            if (found.length as usize) < Self::ENOUGH {
                let first = self.note(at + 1);
                noted += 1;
                if let Some(other) = self.longest(at + 1, first, found.length as usize) {
                    tokens.push(Token { length: 0, back: self.bytes[at] as u16 });
                    (found, start) = (other, at + 1);
                }
            }
            tokens.push(found);
            self.at = start + found.length as usize;
            for place in noted..self.at {
                self.note(place);
            }
        }
        tokens
    }
}

/// How many bytes are the same from the start on.
fn same(left: &[u8], right: &[u8]) -> usize {
    let mut count = 0;
    for (left, right) in left.as_chunks().0.iter().zip(right.as_chunks().0) {
        let other = u64::from_le_bytes(*left) ^ u64::from_le_bytes(*right);
        if other != 0 {
            return count + other.trailing_zeros() as usize / 8;
        }
        count += 8;
    }
    let rest = left[count..].iter().zip(&right[count..]);
    count + rest.take_while(|(left, right)| left == right).count()
}

/// Which of some steps a number belongs to.
fn step(steps: &[(u16, u8)], number: u16) -> usize {
    steps.partition_point(|(start, _)| *start <= number) - 1
}

/// Bytes as they are.
fn write_stored(out: &mut Bits, bytes: &[u8]) {
    let mut parts = bytes.chunks(0xffff);
    let mut part = parts.next().unwrap_or_default();
    loop {
        out.put(0, 3);
        out.round();
        let length = part.len() as u16;
        out.bytes.extend_from_slice(&length.to_le_bytes());
        out.bytes.extend_from_slice(&(!length).to_le_bytes());
        out.bytes.extend_from_slice(part);
        match parts.next() {
            Some(next) => part = next,
            None => return,
        }
    }
}

/// Writes a block with codes of its own, or `bytes` as they are if that is shorter.
fn write_block(out: &mut Bits, tokens: &[Token], bytes: &[u8]) {
    let mut letters = [0u32; 286];
    let mut distances = [0u32; 30];
    letters[END] = 1;
    for token in tokens {
        match token.length {
            0 => letters[token.back as usize] += 1,
            length => {
                letters[END + 1 + step(&LENGTHS, length)] += 1;
                distances[step(&DISTANCES, token.back + 1)] += 1;
            }
        }
    }
    let letter_bits = code_lengths(&letters, MOST_BITS);
    let distance_bits = code_lengths(&distances, MOST_BITS);
    let used = |bits: &[u8], least: usize| {
        bits.iter().rposition(|bits| *bits > 0).map_or(least, |last| least.max(last + 1))
    };
    let (letter_count, distance_count) = (used(&letter_bits, 257), used(&distance_bits, 1));
    let written = [&letter_bits[..letter_count], &distance_bits[..distance_count]].concat();
    let short = shortened(&written);
    let mut lengths = [0u32; 19];
    for (code, _) in &short {
        lengths[*code as usize] += 1;
    }
    let length_bits = code_lengths(&lengths, MOST_LENGTH_BITS);
    let length_count = ORDER.iter().rposition(|code| length_bits[*code] > 0).unwrap_or(0) + 1;
    let length_count = length_count.max(4);

    let sum = |counts: &[u32], bits: &[u8], extra: &dyn Fn(usize) -> u32| {
        let each = counts.iter().zip(bits).enumerate();
        each.map(|(code, (count, bits))| *count as usize * (*bits as u32 + extra(code)) as usize)
            .sum::<usize>()
    };
    let more = |steps: &'static [(u16, u8)], code: usize| steps.get(code).map_or(0, |it| it.1);
    let size = 14
        + 3 * length_count
        + sum(&lengths, &length_bits, &|code| extra_of(code as u8).1)
        + sum(&letters, &letter_bits, &|code| {
            code.checked_sub(END + 1).map_or(0, |code| more(&LENGTHS, code)) as u32
        })
        + sum(&distances, &distance_bits, &|code| more(&DISTANCES, code) as u32);
    if size / 8 >= bytes.len() + 5 * bytes.len().div_ceil(0xffff) {
        return write_stored(out, bytes);
    }

    out.put(0b100, 3);
    out.put(letter_count as u32 - 257, 5);
    out.put(distance_count as u32 - 1, 5);
    out.put(length_count as u32 - 4, 4);
    for code in &ORDER[..length_count] {
        out.put(length_bits[*code] as u32, 3);
    }
    let codes = codes(&length_bits);
    for (code, extra) in short {
        out.put(codes[code as usize] as u32, length_bits[code as usize] as u32);
        out.put(extra as u32, extra_of(code).1);
    }
    let (letter_codes, distance_codes) = (self::codes(&letter_bits), self::codes(&distance_bits));
    let letter = |out: &mut Bits, code: usize| {
        out.put(letter_codes[code] as u32, letter_bits[code] as u32);
    };
    for token in tokens {
        if token.length == 0 {
            letter(out, token.back as usize);
            continue;
        }
        let code = step(&LENGTHS, token.length);
        letter(out, END + 1 + code);
        let (start, extra) = LENGTHS[code];
        out.put((token.length - start) as u32, extra as u32);
        let distance = token.back + 1;
        let code = step(&DISTANCES, distance);
        out.put(distance_codes[code] as u32, distance_bits[code] as u32);
        let (start, extra) = DISTANCES[code];
        out.put((distance - start) as u32, extra as u32);
    }
    letter(out, END);
}

/// The fewest repeats that a code for lengths stands for, and with how many bits it says how
/// many more there are.
fn extra_of(code: u8) -> (usize, u32) {
    match code {
        16 => (3, 2),
        17 => (3, 3),
        18 => (11, 7),
        _ => (1, 0),
    }
}

/// The lengths of codes as they are written: a code, and how many more repeats there are.
fn shortened(lengths: &[u8]) -> Vec<(u8, u8)> {
    let mut out = Vec::new();
    for run in lengths.chunk_by(|left, right| left == right) {
        let mut left = run.len();
        if run[0] == 0 {
            while left >= 3 {
                let count = left.min(138);
                out.push(if count < 11 { (17, count as u8 - 3) } else { (18, count as u8 - 11) });
                left -= count;
            }
        } else {
            out.push((run[0], 0));
            left -= 1;
            while left >= 3 {
                let count = left.min(6);
                out.push((16, count as u8 - 3));
                left -= count;
            }
        }
        out.extend(std::iter::repeat_n((run[0], 0), left));
    }
    out
}

/// How long the code of each should be, by how often it is there (Huffman), and not longer than
/// `most`.
fn code_lengths(counts: &[u32], most: usize) -> Vec<u8> {
    let mut lengths = vec![0; counts.len()];
    let mut leaves: Vec<_> = (0..counts.len()).filter(|code| counts[*code] > 0).collect();
    leaves.sort_by_key(|code| counts[*code]);
    if leaves.len() < 2 {
        for code in leaves {
            lengths[code] = 1;
        }
        return lengths;
    }
    // Those made of two others come out in order, so that two rows are enough to find the least.
    let mut pairs: Vec<(u64, [usize; 2])> = Vec::with_capacity(leaves.len());
    let (mut leaf, mut pair) = (0, 0);
    for _ in 1..leaves.len() {
        let mut total = 0;
        let parts = [(); 2].map(|()| {
            let weight = leaves.get(leaf).map(|code| counts[*code] as u64);
            let other = pairs.get(pair).map(|it| it.0);
            if weight.is_some_and(|weight| other.is_none_or(|other| weight <= other)) {
                total += weight.expect("it is there");
                leaf += 1;
                leaf - 1
            } else {
                total += other.expect("one of them is left");
                pair += 1;
                leaves.len() + pair - 1
            }
        });
        pairs.push((total, parts));
    }
    let mut depths = vec![0usize; pairs.len()];
    let mut of_length = [0usize; MOST_BITS + 1];
    for place in (0..pairs.len()).rev() {
        for part in pairs[place].1 {
            match part.checked_sub(leaves.len()) {
                Some(pair) => depths[pair] = depths[place] + 1,
                None => of_length[(depths[place] + 1).min(most)] += 1,
            }
        }
    }
    // Where some were cut, there are too many short ones now. Each step makes room for one.
    let space = |of_length: &[usize]| -> usize {
        (1..=most).map(|bits| of_length[bits] << (most - bits)).sum()
    };
    let mut over = space(&of_length).saturating_sub(1 << most);
    while over > 0 {
        let bits = (1..most).rev().find(|bits| of_length[*bits] > 0).expect("one is shorter");
        of_length[bits] -= 1;
        of_length[bits + 1] += 2;
        of_length[most] -= 1;
        over -= 1;
    }
    // The rarest get the longest.
    let mut leaves = leaves.into_iter();
    for bits in (1..=most).rev() {
        for code in leaves.by_ref().take(of_length[bits]) {
            lengths[code] = bits as u8;
        }
    }
    lengths
}

/// The codes with these lengths, as they are written: the highest bit first.
fn codes(lengths: &[u8]) -> Vec<u16> {
    let mut next = [0u16; MOST_BITS + 2];
    for bits in lengths.iter().filter(|bits| **bits > 0) {
        next[*bits as usize + 1] += 1;
    }
    for bits in 1..next.len() {
        next[bits] = (next[bits] + next[bits - 1]) << 1;
    }
    let mut code = |bits: &u8| match *bits as u32 {
        0 => 0,
        bits => {
            let code = next[bits as usize];
            next[bits as usize] += 1;
            code.reverse_bits() >> (16 - bits)
        }
    };
    lengths.iter().map(&mut code).collect()
}

// Unpacking

/// Something that is read from the other side.
pub(super) trait Waiting: BufRead {
    /// Whether there are bytes that nobody has to wait for.
    fn has_more(&self) -> bool;
}

impl<R: Read> Waiting for BufReader<R> {
    fn has_more(&self) -> bool {
        !self.buffer().is_empty()
    }
}

impl<R: Waiting> Waiting for &mut R {
    fn has_more(&self) -> bool {
        (**self).has_more()
    }
}

#[cfg(test)]
impl Waiting for &[u8] {
    fn has_more(&self) -> bool {
        !self.is_empty()
    }
}

/// Reads what is packed. It answers what it has before it waits for more.
pub(super) struct Unpacker<R> {
    from: R,
    held: u64,
    count: u32,
    /// What has been read, of which the last part is needed to go on.
    out: Vec<u8>,
    /// How much of that somebody has got.
    given: usize,
    sum: Sum,
    length: u32,
    /// Whether there is no block after this one.
    is_last: bool,
    next: Next,
}

enum Next {
    Head,
    Block,
    /// So many bytes as they are.
    Stored(usize),
    Codes(Box<(Table, Table)>),
    End,
    Nothing,
}

impl<R: Waiting> Unpacker<R> {
    pub fn new(from: R) -> Self {
        let (sum, next) = (Sum::default(), Next::Head);
        let (out, is_last) = (Vec::new(), false);
        Unpacker { from, held: 0, count: 0, out, given: 0, sum, length: 0, is_last, next }
    }

    /// Has at least so many bits, if there are any more.
    fn fill(&mut self, wanted: u32) -> io::Result<()> {
        while self.count < wanted {
            let bytes = self.from.fill_buf()?;
            if bytes.is_empty() {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            let count = bytes.len().min(((63 - self.count) / 8) as usize);
            for byte in &bytes[..count] {
                self.held |= (*byte as u64) << self.count;
                self.count += 8;
            }
            self.from.consume(count);
        }
        Ok(())
    }

    fn bits(&mut self, count: u32) -> io::Result<usize> {
        self.fill(count)?;
        let bits = self.held & ((1 << count) - 1);
        self.held >>= count;
        self.count -= count;
        Ok(bits as usize)
    }

    fn code(&mut self, table: &Table) -> io::Result<usize> {
        loop {
            if let Some((code, bits)) = table.find(self.held as usize, self.count) {
                self.held >>= bits;
                self.count -= bits;
                return Ok(code);
            }
            if self.count >= MOST_BITS as u32 {
                return Err(damaged());
            }
            self.fill(self.count + 1)?;
        }
    }

    /// Whether going on may mean waiting for the other side.
    fn may_wait(&self) -> bool {
        self.count < 48 && !self.from.has_more()
    }

    /// Reads on until there is something, or until it is over.
    fn go_on(&mut self) -> io::Result<()> {
        const MUCH: usize = WINDOW;
        if self.out.len() > 4 * WINDOW {
            self.out.drain(..self.out.len() - WINDOW);
        }
        self.given = self.out.len();
        let start = self.given;
        loop {
            let has_some = self.out.len() > start;
            if self.out.len() - start >= MUCH || has_some && self.may_wait() {
                break;
            }
            match std::mem::replace(&mut self.next, Next::Nothing) {
                Next::Nothing => break,
                Next::Head => {
                    self.head()?;
                    self.next = Next::Block;
                }
                Next::Block => self.next = self.block()?,
                Next::Stored(0) => self.next = self.after(),
                Next::Stored(left) => {
                    // What has been taken as bits already comes first.
                    let count = if self.count > 0 {
                        let byte = self.bits(8)? as u8;
                        self.out.push(byte);
                        1
                    } else {
                        let bytes = self.from.fill_buf()?;
                        if bytes.is_empty() {
                            return Err(ErrorKind::UnexpectedEof.into());
                        }
                        let count = bytes.len().min(left).min(MUCH);
                        self.out.extend_from_slice(&bytes[..count]);
                        self.from.consume(count);
                        count
                    };
                    self.next = Next::Stored(left - count);
                }
                Next::Codes(tables) => {
                    let is_over = self.codes(&tables, start + MUCH)?;
                    self.next = if is_over { self.after() } else { Next::Codes(tables) };
                }
                Next::End => {
                    // What this has added is not in the sum yet.
                    self.note(start);
                    self.bits(self.count % 8)?;
                    let sum = self.bits(32)? as u32;
                    let length = self.bits(32)? as u32;
                    let is_right = (sum, length) == (self.sum.0, self.length);
                    return if is_right { Ok(()) } else { Err(damaged()) };
                }
            }
        }
        self.note(start);
        Ok(())
    }

    fn note(&mut self, start: usize) {
        let new = &self.out[start..];
        self.sum.add(new);
        self.length = self.length.wrapping_add(new.len() as u32);
    }

    /// Reads what stands before everything, most of which is about files.
    fn head(&mut self) -> io::Result<()> {
        if self.bits(24)? != 0x08_8b1f {
            return Err(damaged());
        }
        let flags = self.bits(8)?;
        self.bits(24)?;
        self.bits(24)?;
        if flags & 4 != 0 {
            for _ in 0..self.bits(16)? {
                self.bits(8)?;
            }
        }
        for flag in [8, 16] {
            while flags & flag != 0 && self.bits(8)? != 0 {}
        }
        if flags & 2 != 0 {
            self.bits(16)?;
        }
        Ok(())
    }

    /// What comes after the end of a block.
    fn after(&self) -> Next {
        if self.is_last { Next::End } else { Next::Block }
    }

    /// Reads the beginning of a block.
    fn block(&mut self) -> io::Result<Next> {
        self.is_last = self.bits(1)? == 1;
        Ok(match self.bits(2)? {
            0 => {
                self.bits(self.count % 8)?;
                let length = self.bits(16)?;
                if self.bits(16)? != length ^ 0xffff {
                    return Err(damaged());
                }
                Next::Stored(length)
            }
            1 => {
                let mut letters = [8; 288];
                letters[144..256].fill(9);
                letters[256..280].fill(7);
                Next::Codes(Box::new((Table::new(&letters)?, Table::new(&[5; 30])?)))
            }
            2 => {
                let letters = self.bits(5)? + 257;
                let distances = self.bits(5)? + 1;
                let count = self.bits(4)? + 4;
                let mut lengths = [0; 19];
                for code in &ORDER[..count] {
                    lengths[*code] = self.bits(3)? as u8;
                }
                let table = Table::new(&lengths)?;
                let mut all: Vec<u8> = Vec::with_capacity(letters + distances);
                while all.len() < letters + distances {
                    let code = self.code(&table)? as u8;
                    let (least, bits) = extra_of(code);
                    let count = least + self.bits(bits)?;
                    let length = match code {
                        16 => *all.last().ok_or_else(damaged)?,
                        17 | 18 => 0,
                        length => length,
                    };
                    all.extend(std::iter::repeat_n(length, count));
                }
                if all.len() > letters + distances {
                    return Err(damaged());
                }
                let (letters, distances) = all.split_at(letters);
                Next::Codes(Box::new((Table::new(letters)?, Table::new(distances)?)))
            }
            _ => return Err(damaged()),
        })
    }

    /// Reads what a block has until there is as much as is wanted, or until there may be nothing
    /// more for now. It answers whether that was all of the block.
    fn codes(&mut self, (letters, distances): &(Table, Table), wanted: usize) -> io::Result<bool> {
        loop {
            let code = self.code(letters)?;
            if code < END {
                self.out.push(code as u8);
            } else if code == END {
                return Ok(true);
            } else {
                let (start, extra) = *LENGTHS.get(code - END - 1).ok_or_else(damaged)?;
                let length = start as usize + self.bits(extra as u32)?;
                let code = self.code(distances)?;
                let (start, extra) = *DISTANCES.get(code).ok_or_else(damaged)?;
                let back = start as usize + self.bits(extra as u32)?;
                let from = self.out.len().checked_sub(back).ok_or_else(damaged)?;
                if back >= length {
                    self.out.extend_from_within(from..from + length);
                } else {
                    // It goes on into what it makes itself.
                    for place in from..from + length {
                        self.out.push(self.out[place]);
                    }
                }
            }
            if self.out.len() >= wanted || self.may_wait() {
                return Ok(false);
            }
        }
    }
}

impl<R: Waiting> Read for Unpacker<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let bytes = self.fill_buf()?;
        let count = bytes.len().min(into.len());
        into[..count].copy_from_slice(&bytes[..count]);
        self.consume(count);
        Ok(count)
    }
}

impl<R: Waiting> BufRead for Unpacker<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        while self.given == self.out.len() && !matches!(self.next, Next::Nothing) {
            self.go_on()?;
        }
        Ok(&self.out[self.given..])
    }

    fn consume(&mut self, count: usize) {
        self.given += count;
    }
}

fn damaged() -> io::Error {
    io::Error::new(ErrorKind::InvalidData, "what it answered can't be unpacked")
}

/// What each code stands for.
struct Table {
    /// By the next bits: what they stand for and how many of them do, or for a longer code where
    /// its own table is and how many bits that takes.
    entries: Vec<(u16, u8)>,
}

impl Table {
    /// How many bits are looked up at once.
    const FAST: usize = 10;
    /// Marks an entry that leads on.
    const MORE: u8 = 1 << 7;

    /// The table for codes of these lengths, unless they can't be told apart. There may be some
    /// that mean nothing, as where there is only one.
    fn new(lengths: &[u8]) -> io::Result<Table> {
        let taken: usize = lengths
            .iter()
            .filter(|bits| **bits > 0)
            .map(|bits| 1 << (MOST_BITS - *bits as usize))
            .sum();
        if taken > 1 << MOST_BITS {
            return Err(damaged());
        }
        let mut entries = vec![(0, 0); 1 << Self::FAST];
        for (code, (bits, written)) in lengths.iter().zip(codes(lengths)).enumerate() {
            let (bits, written) = (*bits as usize, written as usize);
            if bits == 0 {
                continue;
            }
            if bits <= Self::FAST {
                for place in (written..1 << Self::FAST).step_by(1 << bits) {
                    entries[place] = (code as u16, bits as u8);
                }
                continue;
            }
            const REST: usize = MOST_BITS - Table::FAST;
            let first = written & ((1 << Self::FAST) - 1);
            if entries[first].1 == 0 {
                entries[first] = (entries.len() as u16, Self::MORE);
                entries.resize(entries.len() + (1 << REST), (0, 0));
            }
            let start = entries[first].0 as usize;
            for place in (written >> Self::FAST..1 << REST).step_by(1 << (bits - Self::FAST)) {
                entries[start + place] = (code as u16, bits as u8);
            }
        }
        Ok(Table { entries })
    }

    /// What the first of these bits stand for and how many do, if there are enough of them.
    #[inline]
    fn find(&self, bits: usize, count: u32) -> Option<(usize, u32)> {
        let mut entry = self.entries[bits & ((1 << Self::FAST) - 1)];
        if entry.1 == Self::MORE {
            let place = bits >> Self::FAST & ((1 << (MOST_BITS - Self::FAST)) - 1);
            entry = self.entries[entry.0 as usize + place];
        }
        let is_whole = entry.1 > 0 && entry.1 as u32 <= count;
        is_whole.then_some((entry.0 as usize, entry.1 as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bytes that come in parts, after each of which there may be nothing for a while.
    struct Parts<'a> {
        bytes: &'a [u8],
        size: usize,
        ready: usize,
    }

    impl Read for Parts<'_> {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            unreachable!("only the other two are used")
        }
    }

    impl BufRead for Parts<'_> {
        fn fill_buf(&mut self) -> io::Result<&[u8]> {
            if self.ready == 0 {
                self.ready = self.size.min(self.bytes.len());
            }
            Ok(&self.bytes[..self.ready])
        }

        fn consume(&mut self, count: usize) {
            self.bytes = &self.bytes[count..];
            self.ready -= count;
        }
    }

    impl Waiting for Parts<'_> {
        fn has_more(&self) -> bool {
            self.ready > 0
        }
    }

    fn unpack(bytes: &[u8], size: usize) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        Unpacker::new(Parts { bytes, size, ready: 0 }).read_to_end(&mut out)?;
        Ok(out)
    }

    /// Bytes of several kinds, the same each time.
    fn samples() -> Vec<Vec<u8>> {
        let mut seed = 1u32;
        let mut random = move || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize
        };
        let words = ["tower ", "level ", "<p>", "</p>\n", "frost", "arrow, ", "é", "0"];
        let text: Vec<u8> =
            (0..30_000).flat_map(|_| words[random() % words.len()].bytes()).collect();
        let noise = (0..70_000).map(|_| random() as u8).collect();
        // Every step twice as rare as the one before, for codes that would be too long.
        let steep = (0..24u32).flat_map(|it| vec![it as u8; 1 << it.min(17)]).collect();
        vec![vec![], b"a".to_vec(), b"abc".to_vec(), vec![7; 100_000], text, noise, steep]
    }

    #[test]
    fn what_is_packed_comes_out_again() {
        for sample in samples() {
            for size in [1, 7, 1000, usize::MAX] {
                let packed = Packer::default().pack(&sample, true);
                assert!(unpack(&packed, size).unwrap() == sample, "{} {size}", sample.len());
                if size == 1 && sample.len() > 80_000 {
                    assert!(packed.len() * 2 < sample.len(), "{}", packed.len());
                }
            }
        }
    }

    #[test]
    fn each_piece_is_there_at_once() {
        let pieces: [&[u8]; 4] = [b"one", b"", b"two two two two two", &[9; 5000]];
        let mut packer = Packer::default();
        let packed: Vec<_> = pieces.iter().map(|piece| packer.pack(piece, false)).collect();
        let mut whole = packed.concat();
        let start = whole.len();
        whole.extend(packer.pack(b"", true));
        let mut from = Unpacker::new(Parts { bytes: &whole[..start], size: 3, ready: 0 });
        let mut out = Vec::new();
        while out.len() < pieces.concat().len() {
            // It would fail if it wanted more than there is.
            let bytes = from.fill_buf().unwrap();
            let count = bytes.len();
            out.extend_from_slice(bytes);
            from.consume(count);
        }
        assert_eq!(out, pieces.concat());
        assert_eq!(unpack(&whole, 5).unwrap(), out);
    }

    /// What others make, with a name, and with the codes that are known.
    #[test]
    fn files_of_others_are_read() {
        let hex = |text: &str| -> Vec<u8> {
            let byte = |at| u8::from_str_radix(&text[at..at + 2], 16).unwrap();
            (0..text.len()).step_by(2).map(byte).collect()
        };
        let named = "1f8b08080500000002ff6e616d652e74787400cb48cdc9c957c840903a0a25f9e5a94500\
            bc2685d418000000";
        assert_eq!(unpack(&hex(named), 1).unwrap(), b"hello hello hello, tower");
        let known = "1f8b0800000000000203cb48cdc9c957c84090008088f9e511000000";
        assert_eq!(unpack(&hex(known), 1).unwrap(), b"hello hello hello");
    }

    #[test]
    fn damage_is_noticed() {
        let sample = &samples()[4][..3000];
        for sample in [sample, &[1; 300], b"plain"] {
            let packed = Packer::default().pack(sample, true);
            for at in 0..packed.len() {
                assert!(unpack(&packed[..at], 1 << 20).is_err());
                for bit in 0..8 {
                    let mut wrong = packed.clone();
                    wrong[at] ^= 1 << bit;
                    // Some bits are about a file, or of no account.
                    if let Ok(found) = unpack(&wrong, 1 << 20) {
                        assert!(found == sample, "{at} {bit}");
                    }
                }
            }
        }
    }

    #[test]
    fn no_code_is_too_long() {
        let steep: Vec<u32> = (0..40).map(|it| 1 << it.min(30)).collect();
        let many: Vec<u32> = (0..286).map(|it| (it * it) as u32).collect();
        for counts in [&steep[..19], &steep, &many, &[5], &[], &[0, 3, 0, 1]] {
            for most in [7, 15] {
                if counts.len() > 1 << most {
                    continue;
                }
                let lengths = code_lengths(counts, most);
                let taken: usize =
                    lengths.iter().filter(|it| **it > 0).map(|it| 1 << (most - *it as usize)).sum();
                let used = counts.iter().filter(|it| **it > 0).count();
                assert_eq!(lengths.iter().filter(|it| **it > 0).count(), used);
                assert!(if used > 1 { taken == 1 << most } else { taken <= 1 << most });
            }
        }
    }
}
