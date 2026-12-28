//! The memory that values live in, and the collector that reclaims it.
//!
//! Collecting is done a little at a time while the program runs, so that no
//! frame of a game waits for it. A round has two parts. First everything the
//! program can still reach is marked, starting from what the machine holds, and
//! then every object is visited and those without a mark are freed.
//!
//! The program changes things between two steps, so marking works from a
//! snapshot: what could be reached when the round began is kept until the next
//! one, and so is everything made since. Two rules are enough for that.
//!
//! - Whatever overwrites or removes a value inside an object that already existed
//!   hands the old one to [`Heap::lose`]. What changes objects takes the heap, so
//!   that this is hard to forget.
//! - The machine's registers are looked at once, all together, when a round
//!   begins. They are free to change after that.
//!
//! Steps are only taken by [`Machine::attend`], between two instructions. Code
//! written in Rust can therefore keep values in its own variables, until it calls
//! back into the program: what it needs after that has to be in a register, or in
//! a list from [`Machine::hold`].
//!
//! This is one of the few modules allowed `unsafe`. What makes it sound is that
//! nothing outside it makes or frees an object, and the rules above.
//!
//! [`Machine::attend`]: crate::machine::Machine
//! [`Machine::hold`]: crate::machine::Machine::hold
#![allow(unsafe_code)]

mod pool;

use crate::bytecode::Chunk;
use crate::class::Class;
use crate::machine::reload::Renewal;
use crate::machine::wait::Promise;
use crate::value::{Instance, Value};
use pool::{Pool, UNIT};
use std::cell::Cell;
use std::ops::Deref;
use std::ptr::{self, NonNull};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// What the machine is asked to look into, in the one number it checks often.
/// The host wants the program to stop.
pub(crate) const STOP: u8 = 1;
/// There is collecting to do.
pub(crate) const COLLECT: u8 = 2;

/// A pointer to an object on the heap.
#[repr(transparent)]
pub(crate) struct Gc<T>(NonNull<Object<T>>);

impl<T> Clone for Gc<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Gc<T> {}

impl<T> PartialEq for Gc<T> {
    /// Whether they are the same object, not whether they look alike.
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T> Deref for Gc<T> {
    type Target = T;

    #[inline(always)]
    fn deref(&self) -> &T {
        // SAFETY: the heap made the object and keeps it while it is in use.
        unsafe { &self.0.as_ref().body }
    }
}

impl<T> Gc<T> {
    /// It for as long as somebody needs it.
    ///
    /// # Safety
    ///
    /// Nothing may be freed until then, or something else has to keep it.
    pub unsafe fn kept<'a>(self) -> &'a T {
        // SAFETY: up to the caller.
        unsafe { &(*self.0.as_ptr()).body }
    }

    /// A number that no other object has while this one is there.
    pub fn address(self) -> usize {
        self.0.addr().get()
    }
}

/// What can be on the heap.
pub(crate) trait Trace {
    /// Whether one never leads to other objects that can be freed.
    const IS_LEAF: bool = false;

    /// About how much memory it has besides its own fields.
    fn extra(&self) -> usize {
        0
    }

    /// How much memory it has right behind it, in bytes, which was taken with it.
    fn behind(&self) -> usize {
        0
    }

    /// Marks the objects this one leads to. A large one marks a part of them,
    /// beginning at `from`, and answers where to go on.
    fn trace(&self, from: usize, marker: &mut Marker) -> Option<usize>;

    /// What it becomes when the program is changed while it runs, if that is something
    /// else. `me` is where it is.
    fn renewed(&self, _me: Gc<Self>, _renewal: &mut Renewal) -> Option<Self>
    where
        Self: Sized,
    {
        None
    }
}

/// What every object begins with.
struct Header {
    /// The next object of its chain, with the [`Color`] in the bits that a
    /// pointer to one leaves unused.
    next: Cell<*mut Header>,
    kind: &'static Kind,
}

/// What there is to know about a type of object without knowing which it is.
struct Kind {
    trace: unsafe fn(NonNull<Header>, usize, &mut Marker) -> Option<usize>,
    free: unsafe fn(NonNull<Header>, &mut Pool),
    renew: unsafe fn(NonNull<Header>, &mut Renewal),
}

/// Two colours take turns at meaning that an object is marked. The third is for
/// those that are never freed, and that therefore need no mark.
type Color = usize;
const PERMANENT: Color = 2;
const COLORS: usize = 3;
const _: () = assert!(align_of::<Header>() > COLORS);

impl Header {
    #[inline(always)]
    fn color(&self) -> Color {
        self.next.get().addr() & COLORS
    }

    fn paint(&self, color: Color) {
        self.next.set(self.next.get().map_addr(|next| (next & !COLORS) | color));
    }

    fn next(&self) -> *mut Header {
        self.next.get().map_addr(|next| next & !COLORS)
    }

    /// Changes which one is next, and not the colour.
    fn link(&self, next: *mut Header) {
        self.next.set(next.map_addr(|next| next | self.color()));
    }
}

/// How far the body of an object is from where the pointer to it points, which machine code
/// has to know.
#[allow(dead_code)]
pub(crate) const BODY: usize = std::mem::offset_of!(Object<Value>, body);
const _: () = assert!(BODY == std::mem::offset_of!(Object<Chunk>, body));

#[repr(C)]
struct Object<T> {
    header: Header,
    body: T,
}

impl<T: Trace> Object<T> {
    const KIND: Kind = Kind { trace: Self::trace, free: Self::free, renew: Self::renew };

    /// # Safety
    ///
    /// The object has to be of this very type, and still there.
    unsafe fn trace(object: NonNull<Header>, from: usize, marker: &mut Marker) -> Option<usize> {
        // SAFETY: up to the caller.
        let body = unsafe { &object.cast::<Object<T>>().as_ref().body };
        if from == 0 {
            marker.live += size_of::<Object<T>>() + body.extra();
        }
        body.trace(from, marker)
    }

    /// # Safety
    ///
    /// As for `trace`, and nothing may be looking at the inside of it.
    unsafe fn renew(object: NonNull<Header>, renewal: &mut Renewal) {
        let object = Gc(object.cast::<Object<T>>());
        if let Some(body) = object.renewed(object, renewal) {
            // SAFETY: up to the caller.
            unsafe { (*object.0.as_ptr()).body = body };
        }
    }

    /// # Safety
    ///
    /// As for `trace`, and nothing may use it again.
    unsafe fn free(object: NonNull<Header>, pool: &mut Pool) {
        let object = object.cast::<Object<T>>();
        // SAFETY: the heap took this much for it. It is dropped once, and after that it is
        // only bytes.
        unsafe {
            let size = size_of::<Object<T>>() + object.as_ref().body.behind();
            ptr::drop_in_place(object.as_ptr());
            if cfg!(feature = "stress") {
                // Whoever still uses it should not get away with it.
                object.cast::<u8>().write_bytes(0xa5, size);
            }
            pool.give(object.cast(), size);
        }
    }
}

/// Finds what a program can still reach.
pub(crate) struct Marker {
    /// The colour of an object without a mark.
    white: Color,
    /// Objects that are marked, and what they lead to is not.
    waiting: Vec<NonNull<Header>>,
    /// The same for functions as they were compiled.
    chunks: Vec<Rc<Chunk>>,
    /// Which round this is.
    round: u32,
    /// How much memory the objects seen in this round have.
    live: usize,
    /// How much work has been done.
    done: usize,
}

impl Marker {
    #[inline]
    pub fn mark<T: Trace>(&mut self, object: Gc<T>) {
        self.done += size_of::<Value>();
        // SAFETY: whoever has a pointer to an object may use it.
        let header = unsafe { &object.0.as_ref().header };
        if header.color() != self.white {
            return;
        }
        header.paint(self.white ^ 1);
        if T::IS_LEAF {
            self.live += size_of::<Object<T>>() + object.extra();
        } else {
            self.waiting.push(object.0.cast());
        }
    }

    pub fn mark_all<'a, T: Trace + 'a>(&mut self, objects: impl IntoIterator<Item = &'a Gc<T>>) {
        objects.into_iter().for_each(|object| self.mark(*object));
    }

    pub fn value(&mut self, value: Value) {
        match value {
            Value::Unset | Value::Null | Value::Bool(_) | Value::Integer(_) | Value::Decimal(_) => {
                self.done += size_of::<Value>()
            }
            Value::String(object) => self.mark(object),
            Value::List(object) => self.mark(object),
            Value::Map(object) => self.mark(object),
            Value::Function(object) => self.mark(object),
            Value::Native(object) => self.mark(object),
            Value::Module(object) => self.mark(object),
            Value::Class(object) => self.mark(object),
            Value::Trait(object) => self.mark(object),
            Value::Instance(object) => self.mark(object),
            Value::Date(object) => self.mark(object),
            Value::Duration(object) => self.mark(object),
            Value::Set(object) => self.mark(object),
            Value::Bytes(object) => self.mark(object),
            Value::Matrix(object) => self.mark(object),
            Value::Pattern(object) => self.mark(object),
            Value::Html(object) => self.mark(object),
            Value::Maker(object) => self.mark(object),
            Value::Object(object) => self.mark(object),
            Value::Cell(object) => self.mark(object),
            Value::Raised(object) => self.mark(object),
            Value::Promise(object) => self.mark(object),
            Value::Generator(object) => self.mark(object),
        }
    }

    pub fn values(&mut self, values: &[Value]) {
        values.iter().for_each(|value| self.value(*value));
    }

    /// Marks what a compiled function remembers, once in a round.
    pub fn chunk(&mut self, chunk: &Rc<Chunk>) {
        if chunk.round.replace(self.round) != self.round {
            self.chunks.push(chunk.clone());
        }
    }

    /// Goes on with one that is waiting, if there is any.
    fn next_chunk(&mut self) -> bool {
        let Some(chunk) = self.chunks.pop() else { return false };
        self.done += STEP_COST;
        chunk.sites.iter().for_each(|site| site.trace(self));
        chunk.functions.iter().for_each(|inner| self.chunk(inner));
        for plan in &chunk.types {
            plan.trace(self);
        }
        chunk.own_code.trace(self);
        true
    }
}

/// How much a program allocates between two steps.
const PAUSE: isize = 16 << 10;

/// How much work is done for each byte that is allocated during a round. A round is a bit
/// more than two for each byte in use when it begins, half of which is new by then. So it
/// ends when there is about two and a half times as much as survived the last one, and a
/// program that allocates 100 kB in a frame spends a fifth of a millisecond on it there.
const PACE: isize = 4;

/// How much is done as a round begins.
const FIRST: isize = PACE * PAUSE;

/// The most work in one step, which is well under half a millisecond. What is
/// left over is done in the next, and so on until the program is even.
const MAX_WORK: isize = 256 << 10;

/// How much a program allocates before it is worth collecting anything.
const LEAST: isize = 1 << 20;

/// What looking at an object costs, whatever is in it.
const STEP_COST: usize = 32;

/// Every object of one interpreter.
pub(crate) struct Heap {
    /// Where to ask for attention.
    pub signal: Arc<AtomicU8>,
    /// How much can be allocated before that.
    room: isize,
    /// What `room` was when it was last set.
    granted: isize,
    /// The work that is due. Work done early makes it negative.
    debt: isize,
    /// Whether objects are being marked now.
    marking: bool,
    marker: Marker,
    /// A large object that has been traced in part, and how far.
    partial: Option<(NonNull<Header>, usize)>,
    /// The objects that are new or have survived.
    kept: *mut Header,
    /// Those still to be visited, to be kept or freed.
    unvisited: *mut Header,
    /// Those that are never freed.
    permanent: *mut Header,
    pool: Pool,
    /// The promises that something has gone wrong with before anybody waited for them.
    /// This does not keep them.
    pub failed: Vec<Gc<Promise>>,
    /// Those of them that nobody can wait for any more.
    pub lost: Vec<Gc<Promise>>,
}

impl Default for Heap {
    fn default() -> Heap {
        let marker = Marker {
            white: 1,
            waiting: Vec::new(),
            chunks: Vec::new(),
            round: 0,
            live: 0,
            done: 0,
        };
        Heap {
            signal: Arc::default(),
            room: if cfg!(feature = "stress") { 0 } else { LEAST },
            granted: LEAST,
            debt: 0,
            marking: false,
            marker,
            partial: None,
            kept: ptr::null_mut(),
            unvisited: ptr::null_mut(),
            permanent: ptr::null_mut(),
            pool: Pool::default(),
            failed: Vec::new(),
            lost: Vec::new(),
        }
    }
}

impl Heap {
    /// Where the byte is that says whether to tell it of what is overwritten.
    #[allow(dead_code)]
    pub(crate) const MARKING: usize = std::mem::offset_of!(Heap, marking);
    /// And where it counts what is allocated.
    #[allow(dead_code)]
    pub(crate) const ROOM: usize = std::mem::offset_of!(Heap, room);

    /// Puts something on the heap. It is there until the program cannot reach it
    /// any more.
    pub fn add<T: Trace>(&mut self, body: T) -> Gc<T> {
        self.count(size_of::<Object<T>>() + body.extra());
        // One that is new is as good as marked.
        let made = self.make(body, self.kept, self.marker.white ^ 1);
        self.kept = made.0.as_ptr().cast();
        made
    }

    /// The same for something that is there as long as the interpreter. It must
    /// not lead to anything that is not.
    pub fn add_permanent<T: Trace>(&mut self, body: T) -> Gc<T> {
        const { assert!(T::IS_LEAF) };
        let made = self.make(body, self.permanent, PERMANENT);
        self.permanent = made.0.as_ptr().cast();
        made
    }

    #[inline(always)]
    fn make<T: Trace>(&mut self, body: T, next: *mut Header, color: Color) -> Gc<T> {
        const { assert!(align_of::<Object<T>>() <= UNIT) };
        debug_assert!(body.behind() == 0);
        let next = Cell::new(next.map_addr(|next| next | color));
        let object = Object { header: Header { next, kind: &Object::<T>::KIND }, body };
        let made = self.pool.take(size_of::<Object<T>>()).cast();
        // SAFETY: it is new, and large and even enough.
        unsafe { made.write(object) };
        Gc(made)
    }

    /// Makes an instance of a class, whose fields have what every one of them begins with. They
    /// are right behind it, as a program that makes one is about to use them.
    #[inline(always)]
    pub fn instance(&mut self, class: Gc<Class>) -> Gc<Instance> {
        let template = &*class.template;
        let behind = size_of_val(template);
        let size = size_of::<Object<Instance>>() + behind;
        self.count(size);
        let made = self.pool.take(size).cast::<Object<Instance>>();
        let next = Cell::new(self.kept.map_addr(|next| next | (self.marker.white ^ 1)));
        let header = Header { next, kind: &Object::<Instance>::KIND };
        // SAFETY: it is new, and there is room for all of this.
        unsafe {
            let fields = made.add(1).cast::<Cell<Value>>();
            // Both hold where a pointer has 32 bits too, and a value is more even than it.
            const { assert!(align_of::<Value>() <= UNIT) };
            const { assert!(size_of::<Object<Instance>>().is_multiple_of(align_of::<Value>())) };
            let from = NonNull::from(template).cast::<Cell<Value>>();
            fields.copy_from_nonoverlapping(from, template.len());
            let body = Instance::with(class, fields, template.len());
            made.write(Object { header, body });
        }
        self.kept = made.as_ptr().cast();
        Gc(made)
    }

    /// Notes that something on the heap has grown.
    #[inline(always)]
    pub fn count(&mut self, bytes: usize) {
        self.room -= bytes as isize;
        if self.room < 0 {
            self.ask();
        }
    }

    #[cold]
    pub fn ask(&self) {
        self.signal.fetch_or(COLLECT, Ordering::Relaxed);
    }

    /// Has to be told of every value that is about to be overwritten or removed
    /// inside an object, unless the object was made just now.
    #[inline(always)]
    pub fn lose(&mut self, old: Value) {
        if self.marking {
            self.keep(old);
        }
    }

    #[cold]
    #[inline(never)]
    fn keep(&mut self, value: Value) {
        self.marker.value(value);
    }

    /// The same as [`Heap::lose`], for what is no value of its own.
    pub fn lose_object<T: Trace>(&mut self, old: Gc<T>) {
        if self.marking {
            self.marker.mark(old);
        }
    }

    /// Finds out which of those nobody can wait for any more, now that everything else has
    /// been marked. What they lead to has to be marked then.
    fn find_lost(&mut self) {
        self.failed.retain(|promise| {
            // SAFETY: what is on this list has not been freed, because it goes off it here
            // before that could happen.
            let is_known = unsafe { promise.0.as_ref().header.color() } != self.marker.white;
            if !is_known && !promise.is_heard.get() {
                self.marker.mark(*promise);
                self.lost.push(*promise);
            }
            is_known && !promise.is_heard.get()
        });
    }

    /// Changes a variable that closures share.
    #[inline(always)]
    pub fn assign(&mut self, cell: &Cell<Value>, value: Value) {
        self.lose(cell.get());
        cell.set(value);
    }

    /// Puts something else in the place of what an object is, for everything that has
    /// a pointer to it.
    ///
    /// # Safety
    ///
    /// Nothing may be looking at the inside of it.
    pub unsafe fn replace<T: Trace>(&mut self, object: Gc<T>, body: T) {
        if self.marking {
            // All that it led to counts as lost.
            let rest = object.trace(0, &mut self.marker);
            debug_assert!(rest.is_none(), "it is not one that is traced in parts");
        }
        // SAFETY: up to the caller.
        unsafe { (*object.0.as_ptr()).body = body };
    }

    /// Lets every object go over to other code. A round in progress is ended first,
    /// so that there is nothing to lose.
    ///
    /// # Safety
    ///
    /// As for [`Heap::replace`], and of all of them.
    pub unsafe fn renew(&mut self, renewal: &mut Renewal) {
        if !self.is_resting() {
            self.work(isize::MAX as usize);
        }
        let mut next = self.kept;
        while let Some(object) = NonNull::new(next) {
            // SAFETY: every object on the chain is there, and knows its own type.
            unsafe {
                next = object.as_ref().next();
                (object.as_ref().kind.renew)(object, renewal);
            }
        }
    }

    /// How far a large object has been traced, if that is only in part. What
    /// moves things inside one has to see to it that none is passed over.
    #[inline(always)]
    pub fn progress<T>(&mut self, object: Gc<T>) -> Option<&mut usize> {
        let partial = self.partial.as_mut()?;
        (partial.0.addr().get() == object.address()).then_some(&mut partial.1)
    }

    // Collecting. The machine calls these.

    /// Whether no round is in progress.
    pub fn is_resting(&self) -> bool {
        !self.marking && self.unvisited.is_null()
    }

    /// Whether enough has been allocated since the last round for another to be
    /// worth the time of a host that has some to spare.
    pub fn is_worth_it(&self) -> bool {
        self.granted - self.room > self.granted / 4
    }

    /// How much work is due, now that the machine is attending to it.
    pub fn due(&mut self) -> usize {
        self.signal.fetch_and(!COLLECT, Ordering::Relaxed);
        if !self.is_resting() {
            let allocated = self.granted - self.room;
            self.debt += PACE * allocated.min(MAX_ROOM);
            self.marker.live += allocated as usize;
            (self.granted, self.room) = (PAUSE, PAUSE);
        }
        if cfg!(feature = "stress") {
            return self.any_amount();
        }
        if self.is_resting() {
            return FIRST as usize;
        }
        self.debt.clamp(1, MAX_WORK) as usize
    }

    /// How much to do at once to find the most mistakes: a whole round finds what
    /// the machine forgot to mark, and a small step what [`Heap::lose`] was not
    /// told. Some rounds keep to one size and others have a bit of each.
    fn any_amount(&self) -> usize {
        const WHOLE: usize = isize::MAX as usize;
        // Changes from step to step, and is the same in every run.
        let mixed = self.marker.done.wrapping_mul(0x9e37_79b9) >> 7;
        match self.marker.round % 8 {
            0 => 1,
            1 => 2000,
            2 => WHOLE,
            _ => [1, 1, 1, 1, 100, 2000, 2000, WHOLE][mixed % 8],
        }
    }

    /// Begins a round, by making every object one without a mark. The marker is
    /// for marking what the machine holds.
    pub fn begin(&mut self) -> &mut Marker {
        debug_assert!(self.is_resting());
        self.marking = true;
        self.marker.white ^= 1;
        self.marker.round += 1;
        self.marker.live = 0;
        // What was allocated until now is what the round is for. Counting it as work that is
        // due would mean doing the whole round at once.
        self.debt = FIRST;
        (self.granted, self.room) = (PAUSE, PAUSE);
        &mut self.marker
    }

    /// Goes on with a round until some work has been done or it is over.
    pub fn work(&mut self, amount: usize) {
        let mut left = amount as isize;
        while left > 0 && self.marking {
            left -= self.trace_one() as isize;
        }
        while left > 0 && !self.unvisited.is_null() {
            self.visit_one();
            left -= STEP_COST as isize;
        }
        self.debt -= amount as isize - left;
        if self.is_resting() {
            // The next begins once as much has been allocated as is in use now.
            self.granted = isize::try_from(self.marker.live).unwrap_or(isize::MAX).max(LEAST);
            self.room = self.granted;
        }
        if self.debt > 0 && !self.is_resting() || cfg!(feature = "stress") {
            self.ask();
        }
    }

    /// Marks what one object leads to, and answers how much work it was.
    fn trace_one(&mut self) -> usize {
        let before = self.marker.done;
        let next = self.partial.take().or_else(|| Some((self.marker.waiting.pop()?, 0)));
        if let Some((object, from)) = next {
            // SAFETY: a marked object is still there, and knows its own type.
            let rest = unsafe { (object.as_ref().kind.trace)(object, from, &mut self.marker) };
            self.partial = rest.map(|place| (object, place));
        } else if !self.marker.next_chunk() {
            // Everything has been found, unless this finds more.
            self.find_lost();
            if self.marker.waiting.is_empty() {
                self.marking = false;
                self.unvisited = std::mem::replace(&mut self.kept, ptr::null_mut());
            }
        }
        self.marker.done - before + STEP_COST
    }

    /// Keeps or frees the next object.
    fn visit_one(&mut self) {
        let Some(object) = NonNull::new(self.unvisited) else { return };
        // SAFETY: every object is on one chain, once. One that is freed cannot be
        // reached from any that is kept, and freeing it touches no other.
        unsafe {
            let header = object.as_ref();
            self.unvisited = header.next();
            if header.color() == self.marker.white {
                (header.kind.free)(object, &mut self.pool);
            } else {
                header.link(self.kept);
                self.kept = object.as_ptr();
            }
        }
    }
}

/// The most that is counted at once, so that nothing overflows.
const MAX_ROOM: isize = isize::MAX / PACE / 2;

impl Drop for Heap {
    fn drop(&mut self) {
        for mut next in [self.kept, self.unvisited, self.permanent] {
            while let Some(object) = NonNull::new(next) {
                // SAFETY: as in `visit_one`, and nothing uses any of them again.
                unsafe {
                    next = object.as_ref().next();
                    (object.as_ref().kind.free)(object, &mut self.pool);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::{Key, List, Map};

    impl Heap {
        /// How many objects there are, not counting the permanent ones.
        fn len(&self) -> usize {
            assert!(self.is_resting());
            let mut next = self.kept;
            let mut len = 0;
            while let Some(object) = NonNull::new(next) {
                // SAFETY: as in `visit_one`.
                next = unsafe { object.as_ref().next() };
                len += 1;
            }
            len
        }

        /// Runs a whole round, with one thing that is still in use.
        fn collect(&mut self, root: Value) {
            self.begin().value(root);
            self.finish();
        }

        fn finish(&mut self) {
            self.work(isize::MAX as usize);
        }

        /// Begins a round and goes on until an object has been traced in part.
        fn trace_part<T: Trace>(&mut self, object: Gc<T>, value: Value) -> usize {
            self.begin().value(value);
            loop {
                self.work(1);
                if let Some(place) = self.progress(object) {
                    return *place;
                }
                assert!(self.marking);
            }
        }

        fn new_list(&mut self, items: Vec<Value>) -> Gc<List> {
            let Value::List(list) = self.list(items) else { unreachable!() };
            list
        }

        /// A list of lists, each of which has its place in it.
        fn nested(&mut self, count: i64) -> Gc<List> {
            let items = (0..count).map(|place| self.list(vec![Value::Integer(place)])).collect();
            self.new_list(items)
        }
    }

    fn numbers(list: Gc<List>) -> Vec<i64> {
        let number = |item: Value| match item {
            Value::List(list) => match list.get(0) {
                Some(Value::Integer(number)) => number,
                _ => panic!("not the list that was put there"),
            },
            _ => panic!("not a list"),
        };
        list.snapshot().into_iter().map(number).collect()
    }

    #[test]
    fn a_round_is_spread_over_what_is_allocated_during_it() {
        let mut heap = Heap::default();
        let mut world = Vec::new();
        while heap.signal.load(Ordering::Relaxed) & COLLECT == 0 {
            world.push(heap.list(vec![Value::Null; 4]));
        }
        let world = heap.list(world);
        let mut steps = 0;
        loop {
            let due = heap.due();
            assert!(due < 2 * FIRST as usize, "{due} is more than what was allocated asks for");
            if heap.is_resting() {
                assert_eq!(steps, 0);
                heap.begin().value(world);
            }
            heap.work(due);
            steps += 1;
            if heap.is_resting() {
                break;
            }
            while heap.signal.load(Ordering::Relaxed) & COLLECT == 0 {
                heap.list(vec![Value::Null; 4]);
            }
        }
        assert!(steps > 20, "it took only {steps} steps");
    }

    #[test]
    fn what_nothing_leads_to_is_freed() {
        let mut heap = Heap::default();
        let list = heap.nested(10);
        // Two that only have each other.
        let (one, two) = (heap.new_list(vec![Value::Null]), heap.new_list(vec![Value::Null]));
        one.set(&mut heap, 0, Value::List(two));
        two.set(&mut heap, 0, Value::List(one));
        heap.string("unused");
        heap.permanent_string("name");
        assert_eq!(heap.len(), 14);
        for _ in 0..3 {
            heap.collect(Value::List(list));
            assert_eq!(heap.len(), 11);
        }
        assert_eq!(numbers(list), Vec::from_iter(0..10));
        heap.collect(Value::Null);
        assert_eq!(heap.len(), 0);
    }

    #[test]
    fn what_is_made_during_a_round_outlasts_it() {
        let mut heap = Heap::default();
        let list = heap.nested(3);
        heap.begin().value(Value::List(list));
        let made = heap.nested(3);
        heap.work(1);
        heap.nested(3);
        heap.finish();
        assert_eq!(heap.len(), 12);
        assert_eq!(numbers(made), [0, 1, 2]);
        heap.collect(Value::List(made));
        assert_eq!(heap.len(), 4);
    }

    #[test]
    fn a_list_can_change_while_it_is_traced() {
        let mut heap = Heap::default();
        let list = heap.nested(2000);
        let traced = heap.trace_part(list, Value::List(list));
        // Moves every one that is left past what has been traced, and back a bit.
        for _ in 0..traced + 100 {
            list.remove(&mut heap, 0);
        }
        let first = heap.list(vec![Value::Integer(-1)]);
        list.insert(&mut heap, 0, first);
        list.remove(&mut heap, 1000);
        heap.finish();
        assert_eq!(numbers(list).len(), 2000 - traced - 100);
        assert_eq!(numbers(list)[1], traced as i64 + 100);
        // What was removed since the round began lasts until the next one.
        assert_eq!(heap.len(), 2002);
        heap.collect(Value::List(list));
        assert_eq!(heap.len(), list.len() + 1);
    }

    #[test]
    fn a_map_can_close_its_gaps_while_it_is_traced() {
        let mut heap = Heap::default();
        let map = heap.add(Map::default());
        let key = |number| Key::new(Value::Integer(number)).unwrap();
        for number in 0..2000 {
            let value = heap.list(vec![Value::Integer(number)]);
            map.set(&mut heap, key(number), value);
        }
        heap.trace_part(map, Value::Map(map));
        for number in 0..1500 {
            map.remove(&mut heap, key(number));
        }
        heap.finish();
        assert_eq!(heap.len(), 2001);
        let values = map.snapshot().into_iter().map(|pair| pair.1).collect();
        let values = heap.new_list(values);
        assert_eq!(numbers(values), Vec::from_iter(1500..2000));
    }

    #[test]
    fn what_a_map_loses_is_kept_for_the_round() {
        let mut heap = Heap::default();
        let map = heap.add(Map::default());
        let (key, value) = (heap.string("key"), heap.string("value"));
        map.set(&mut heap, Key::new(key).unwrap(), value);
        heap.begin().value(Value::Map(map));
        let kept = map.snapshot()[0];
        map.remove(&mut heap, Key::new(key).unwrap());
        heap.finish();
        assert_eq!(heap.len(), 3);
        let (Value::String(key), Value::String(value)) = kept else { unreachable!() };
        assert_eq!((&**key, &**value), ("key", "value"));
    }
}
