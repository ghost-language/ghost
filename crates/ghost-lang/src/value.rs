//! What a Ghost program works with, and the memory it lives in.
//!
//! A [`Value`] is 16 bytes and copied. Numbers, booleans and null are the value
//! itself; everything else points at an object the [`Heap`] owns.
//!
//! This is one of the few modules allowed `unsafe`. The rule that makes it
//! sound: a [`Gc`] never leaves the interpreter whose heap made it, and nothing
//! here lends out a reference to the inside of an object that can change. A
//! method on [`List`], [`Map`] or [`Globals`] copies values in or out and is
//! finished before anything else can run.
#![allow(unsafe_code)]

use crate::bytecode::Chunk;
use crate::class::{Body, Class, Layout};
use crate::date::{Date, Duration};
use crate::fault::Fault;
use crate::library::Args;
use crate::machine::Machine;
use crate::map::Entries;
pub(crate) use crate::map::Key;
use crate::names::{Symbol, Symbols};
use std::cell::{Cell, UnsafeCell};
use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::mem::MaybeUninit;
use std::ops::Deref;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::OnceLock;

/// How anything that can fail answers. The fault is boxed to keep the answer
/// small when there is none.
pub(crate) type Outcome<T = Value> = Result<T, Box<Fault>>;

/// A Ghost value. The layout is fixed, eight bytes that say what it is and eight
/// that hold it, so that generated machine code could read it.
#[derive(Clone, Copy)]
#[repr(C, u64)]
pub(crate) enum Value {
    /// A variable nothing has been assigned to. No program ever sees one.
    Unset,
    Null,
    Bool(bool),
    Integer(i64),
    Decimal(f64),
    String(Gc<Str>),
    List(Gc<List>),
    Map(Gc<Map>),
    Function(Gc<Function>),
    Native(Gc<Native>),
    Module(Gc<Module>),
    Class(Gc<Class>),
    Trait(Gc<Body>),
    Instance(Gc<Instance>),
    Date(Gc<Date>),
    Duration(Gc<Duration>),
    /// A variable shared with a closure. No program ever sees one.
    Cell(Gc<Cell<Value>>),
}

const _: () = assert!(size_of::<Value>() == 16);

impl Value {
    /// Copies a value from one place to another, as `*to = *from` does.
    ///
    /// The compiler would copy all 16 bytes at once. A processor has to wait
    /// before it can do that to a value that was just written in two halves, and
    /// most have been, so the halves are kept apart. This is worth a third of the
    /// time a function call takes.
    ///
    /// # Safety
    ///
    /// Both have to be places a value can be read from and written to.
    #[inline(always)]
    pub unsafe fn copy(from: *const Value, to: *mut Value) {
        let (from, to) = (from.cast::<MaybeUninit<u64>>(), to.cast::<MaybeUninit<u64>>());
        // SAFETY: a value is two of these, and some leave the second one unset.
        // `volatile` only stops the two reads from being joined.
        unsafe {
            let (kind, payload) = (from.read_volatile(), from.add(1).read_volatile());
            to.write(kind);
            to.add(1).write(payload);
        }
    }

    /// Only `false`, `null` and `""` count as false.
    #[inline(always)]
    pub fn is_true(self) -> bool {
        match self {
            Value::Bool(value) => value,
            Value::Unset | Value::Null => false,
            Value::String(text) => !text.is_empty(),
            _ => true,
        }
    }

    pub fn is_unset(self) -> bool {
        matches!(self, Value::Unset)
    }

    /// What `type()` answers and what messages call it.
    pub fn type_name(self) -> &'static str {
        match self {
            Value::Unset | Value::Null | Value::Cell(_) => "null",
            Value::Bool(_) => "boolean",
            Value::Integer(_) | Value::Decimal(_) => "number",
            Value::String(_) => "string",
            Value::List(_) => "list",
            Value::Map(_) => "map",
            Value::Function(_) | Value::Native(_) => "function",
            Value::Module(_) => "library_module",
            Value::Class(_) => "class",
            Value::Trait(_) => "trait",
            Value::Instance(_) => "instance",
            Value::Date(_) => "date",
            Value::Duration(_) => "duration",
        }
    }
}

/// A pointer to an object on the heap.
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
    /// A number that is this object's alone.
    pub fn address(self) -> usize {
        self.0.as_ptr() as usize
    }
}

/// What every object begins with.
struct Header {
    /// The object made before this one.
    previous: Option<NonNull<Header>>,
    /// Frees the object as the type it was made with.
    free: unsafe fn(NonNull<Header>),
}

#[repr(C)]
struct Object<T> {
    header: Header,
    body: T,
}

unsafe fn free<T>(header: NonNull<Header>) {
    // SAFETY: `Heap::add` stored this function in an object of this very type,
    // which it had boxed.
    drop(unsafe { Box::from_raw(header.cast::<Object<T>>().as_ptr()) });
}

/// Every object of one interpreter.
///
/// Nothing is reclaimed before the interpreter goes away. The collector that
/// changes that is the next part of the plan, and this is where it goes.
#[derive(Default)]
pub(crate) struct Heap {
    newest: Option<NonNull<Header>>,
}

impl Heap {
    pub fn add<T>(&mut self, body: T) -> Gc<T> {
        let header = Header { previous: self.newest, free: free::<T> };
        let object = NonNull::from(Box::leak(Box::new(Object { header, body })));
        self.newest = Some(object.cast());
        Gc(object)
    }

    pub fn string(&mut self, text: impl Into<Box<str>>) -> Value {
        Value::String(self.add(Str { text: text.into(), hash: Cell::new(0) }))
    }

    pub fn list(&mut self, items: Vec<Value>) -> Value {
        Value::List(self.add(List(UnsafeCell::new(items))))
    }
}

impl Drop for Heap {
    fn drop(&mut self) {
        let mut next = self.newest.take();
        while let Some(object) = next {
            // SAFETY: every object is on the chain once, and values are copied
            // freely, so dropping one never touches another.
            unsafe {
                next = object.as_ref().previous;
                (object.as_ref().free)(object);
            }
        }
    }
}

/// A string.
pub(crate) struct Str {
    text: Box<str>,
    /// Worked out the first time it is needed. Nought until then.
    hash: Cell<usize>,
}

impl Str {
    #[inline(always)]
    pub fn hash(&self) -> usize {
        match self.hash.get() {
            0 => self.work_out_hash(),
            hash => hash,
        }
    }

    #[cold]
    fn work_out_hash(&self) -> usize {
        // Different in every process, so that nobody can send a server a
        // thousand names that all land in one place.
        static KEYS: OnceLock<RandomState> = OnceLock::new();
        let hash = KEYS.get_or_init(RandomState::new).hash_one(&*self.text) as usize;
        self.hash.set(hash.max(1));
        self.hash.get()
    }
}

impl Deref for Str {
    type Target = str;

    #[inline(always)]
    fn deref(&self) -> &str {
        &self.text
    }
}

/// A list.
pub(crate) struct List(UnsafeCell<Vec<Value>>);

impl List {
    #[inline(always)]
    fn items(&self) -> &Vec<Value> {
        // SAFETY: see the top of this file. No caller in this module keeps it.
        unsafe { &*self.0.get() }
    }

    #[inline(always)]
    #[allow(clippy::mut_from_ref)]
    fn items_mut(&self) -> &mut Vec<Value> {
        // SAFETY: as above, and one thread runs the interpreter.
        unsafe { &mut *self.0.get() }
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        self.items().len()
    }

    #[inline(always)]
    pub fn get(&self, index: usize) -> Option<Value> {
        self.items().get(index).copied()
    }

    /// Copies an element to `to`, answering false when there is none.
    ///
    /// # Safety
    ///
    /// As for [`Value::copy`].
    #[inline(always)]
    pub unsafe fn copy(&self, index: usize, to: *mut Value) -> bool {
        match self.items().get(index) {
            Some(item) => {
                // SAFETY: up to the caller.
                unsafe { Value::copy(item, to) };
                true
            }
            None => false,
        }
    }

    /// Replaces an element, answering false when there is none to replace.
    #[inline(always)]
    pub fn set(&self, index: usize, value: Value) -> bool {
        match self.items_mut().get_mut(index) {
            Some(place) => {
                *place = value;
                true
            }
            None => false,
        }
    }

    /// Adds nulls up to a length.
    pub fn grow(&self, length: usize) {
        self.items_mut().resize(length, Value::Null);
    }

    #[inline(always)]
    pub fn push(&self, value: Value) {
        self.items_mut().push(value);
    }

    /// Puts an element in front of another, or at the end. The place has to be
    /// inside the list or just past it.
    pub fn insert(&self, index: usize, value: Value) {
        self.items_mut().insert(index, value);
    }

    /// Takes an element out, if there is one there.
    pub fn remove(&self, index: usize) -> Option<Value> {
        (index < self.len()).then(|| self.items_mut().remove(index))
    }

    pub fn pop(&self) -> Option<Value> {
        self.items_mut().pop()
    }

    /// Copies a run of elements, which has to be inside the list.
    pub fn slice(&self, range: std::ops::Range<usize>) -> Vec<Value> {
        self.items()[range].to_vec()
    }

    /// The elements as they are now.
    pub fn snapshot(&self) -> Vec<Value> {
        self.items().clone()
    }
}

/// A map, which keeps its keys in the order they were first set.
#[derive(Default)]
pub(crate) struct Map(UnsafeCell<Entries>);

/// The first whole number too large to hold, as a decimal.
const LIMIT: f64 = 9_223_372_036_854_775_808.0;

/// The whole number a decimal is equal to, if there is one.
pub(crate) fn whole(value: f64) -> Option<i64> {
    (value.trunc() == value && (-LIMIT..LIMIT).contains(&value)).then_some(value as i64)
}

impl Map {
    #[inline(always)]
    fn entries(&self) -> &Entries {
        // SAFETY: as for `List`. Comparing and hashing keys runs no Ghost code.
        unsafe { &*self.0.get() }
    }

    #[inline(always)]
    #[allow(clippy::mut_from_ref)]
    fn entries_mut(&self) -> &mut Entries {
        // SAFETY: as above.
        unsafe { &mut *self.0.get() }
    }

    pub fn len(&self) -> usize {
        self.entries().len()
    }

    #[inline(always)]
    pub fn get(&self, key: Key) -> Option<Value> {
        self.entries().get(key)
    }

    pub fn set(&self, key: Key, value: Value) {
        self.entries_mut().set(key, value);
    }

    /// Where a key is, for [`Map::at`] and [`Map::set_at`].
    pub fn find(&self, key: Key) -> Option<usize> {
        self.entries().find(key)
    }

    #[inline(always)]
    pub fn at(&self, place: usize, name: Gc<Str>) -> Option<Value> {
        self.entries().at(place, name)
    }

    #[inline(always)]
    pub fn set_at(&self, place: usize, name: Gc<Str>, value: Value) -> bool {
        self.entries_mut().set_at(place, name, value)
    }

    pub fn remove(&self, key: Key) -> Option<Value> {
        self.entries_mut().remove(key)
    }

    /// The first pair at or after a place, which moves past it.
    pub fn next(&self, place: &mut usize) -> Option<(Value, Value)> {
        self.entries().next(place)
    }

    /// The pairs as they are now.
    pub fn snapshot(&self) -> Vec<(Value, Value)> {
        let mut place = 0;
        std::iter::from_fn(|| self.next(&mut place)).collect()
    }
}

/// An instance of a class.
pub(crate) struct Instance {
    pub class: Gc<Class>,
    layout: Cell<Gc<Layout>>,
    /// As many as the layout has names. One that has not been given its first
    /// value yet holds the marker.
    fields: UnsafeCell<Vec<Value>>,
}

impl Instance {
    pub fn new(class: Gc<Class>) -> Instance {
        let mut fields = Vec::with_capacity(class.size.get());
        fields.extend_from_slice(&class.template);
        Instance { class, layout: Cell::new(class.layout), fields: UnsafeCell::new(fields) }
    }

    #[inline(always)]
    pub fn layout(&self) -> Gc<Layout> {
        self.layout.get()
    }

    #[inline(always)]
    fn fields(&self) -> &Vec<Value> {
        // SAFETY: as for `List`.
        unsafe { &*self.fields.get() }
    }

    #[inline(always)]
    #[allow(clippy::mut_from_ref)]
    fn fields_mut(&self) -> &mut Vec<Value> {
        // SAFETY: as above.
        unsafe { &mut *self.fields.get() }
    }

    #[inline(always)]
    pub fn get(&self, place: u32) -> Value {
        self.fields()[place as usize]
    }

    /// Copies a field to `to`, answering false when it has no value yet.
    ///
    /// # Safety
    ///
    /// As for [`Value::copy`].
    #[inline(always)]
    pub unsafe fn copy(&self, place: u32, to: *mut Value) -> bool {
        let field = &self.fields()[place as usize];
        // SAFETY: up to the caller.
        unsafe { Value::copy(field, to) };
        !field.is_unset()
    }

    #[inline(always)]
    pub fn set(&self, place: u32, value: Value) {
        self.fields_mut()[place as usize] = value;
    }

    /// Adds a field, going on to the layout that has it.
    #[inline(always)]
    pub fn add(&self, value: Value, layout: Gc<Layout>) {
        let fields = self.fields_mut();
        if fields.len() == fields.capacity() {
            // The next one can make room from the start.
            self.class.size.set(self.class.size.get().max(fields.len() + 1));
        }
        fields.push(value);
        self.layout.set(layout);
    }
}

/// A function and the variables it shares with where it was made.
#[derive(Clone)]
pub(crate) struct Function {
    pub chunk: Rc<Chunk>,
    pub cells: Box<[Gc<Cell<Value>>]>,
    /// The names of the file it was written in.
    pub globals: Gc<Globals>,
    /// The class whose method it is, or is inside, which `super` starts from.
    pub home: Cell<Option<Gc<Class>>>,
    /// The instance a method was read from as a value.
    pub receiver: Option<Gc<Instance>>,
}

/// A function written in Rust.
pub(crate) struct Native {
    /// What messages call it, as in `math.sin()`.
    pub name: &'static str,
    pub arity: Arity,
    pub run: fn(&mut Machine, Args) -> Outcome,
}

/// How many arguments something written in Rust takes.
#[derive(Clone, Copy)]
pub(crate) struct Arity(pub u8, pub u8);

impl Arity {
    /// Takes as many as it is given.
    pub const ANY: Arity = Arity(0, u8::MAX);
}

/// A module written in Rust.
pub(crate) struct Module {
    pub name: &'static str,
    pub members: Vec<(Symbol, Member)>,
    pub methods: Symbols<Gc<Native>>,
}

/// What a module written in Rust offers.
#[derive(Clone, Copy)]
pub(crate) enum Member {
    Method(Gc<Native>),
    /// Worked out each time it is read.
    Property(fn(&mut Machine) -> Outcome),
}

impl Module {
    pub fn new(name: &'static str, members: Vec<(Symbol, Member)>) -> Module {
        let methods = members.iter().filter_map(|&(name, member)| match member {
            Member::Method(native) => Some((name, native)),
            Member::Property(_) => None,
        });
        Module { name, methods: methods.collect(), members }
    }

    pub fn member(&self, name: Symbol) -> Option<Member> {
        self.members.iter().find(|member| member.0 == name).map(|member| member.1)
    }
}

/// The names a file declares outside any block or function.
#[derive(Default)]
pub(crate) struct Globals {
    names: UnsafeCell<Vec<Symbol>>,
    places: UnsafeCell<HashMap<Symbol, u32>>,
    values: UnsafeCell<Vec<Value>>,
}

impl Globals {
    /// Makes room for a name and answers its place, the same one every time.
    pub fn place(&self, name: Symbol) -> u32 {
        // SAFETY: as for `List`.
        let (names, places, values) =
            unsafe { (&mut *self.names.get(), &mut *self.places.get(), &mut *self.values.get()) };
        *places.entry(name).or_insert_with(|| {
            names.push(name);
            values.push(Value::Unset);
            names.len() as u32 - 1
        })
    }

    /// The place of a name that has one.
    pub fn find(&self, name: Symbol) -> Option<u32> {
        // SAFETY: as above.
        unsafe { &*self.places.get() }.get(&name).copied()
    }

    pub fn len(&self) -> usize {
        // SAFETY: as above.
        unsafe { &*self.names.get() }.len()
    }

    pub fn name(&self, place: u32) -> Symbol {
        // SAFETY: as above.
        let names = unsafe { &*self.names.get() };
        names[place as usize]
    }

    pub fn is_set(&self, place: u32) -> bool {
        // SAFETY: as above.
        let values = unsafe { &*self.values.get() };
        !values[place as usize].is_unset()
    }

    pub fn get(&self, place: u32) -> Value {
        // SAFETY: as above.
        let values = unsafe { &*self.values.get() };
        values[place as usize]
    }

    /// Where a name's value is. It moves when a name is added.
    ///
    /// # Safety
    ///
    /// The place has to be one `place` answered.
    #[inline(always)]
    pub unsafe fn at(&self, place: u32) -> *mut Value {
        // SAFETY: there are as many values as names, and neither ever shrinks.
        unsafe { (*self.values.get()).as_mut_ptr().add(place as usize) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decimal_at_the_edge_is_not_a_whole_number() {
        assert_eq!(whole(-LIMIT), Some(i64::MIN));
        assert_eq!(whole(LIMIT), None);
        assert_eq!(whole(1.5), None);
        assert_eq!(whole(f64::INFINITY), None);
        assert_eq!(whole(f64::NAN), None);
    }

    #[test]
    fn a_long_chain_of_lists_is_freed_without_recursion() {
        let mut heap = Heap::default();
        let mut list = heap.list(Vec::new());
        for _ in 0..if cfg!(miri) { 200 } else { 200_000 } {
            list = heap.list(vec![list]);
        }
    }
}
