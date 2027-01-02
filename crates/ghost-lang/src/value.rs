//! What a Ghost program works with.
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

use crate::bytecode::{Chunk, WrittenType};
pub(crate) use crate::bytes::Bytes;
use crate::class::{Body, CASE_NAME, Class};
use crate::date::{Date, Duration};
use crate::fault::Fault;
pub(crate) use crate::heap::{Gc, Heap};
use crate::heap::{Marker, Trace};
use crate::host::{Answer, Call, HostClass, HostObject};
use crate::items::Items;
use crate::library::Args;
use crate::library::error::Raised;
pub(crate) use crate::library::pattern::Pattern;
use crate::library::terminal::look::Look;
use crate::machine::Machine;
use crate::machine::reload::Renewal;
use crate::machine::wait::{Generator, Promise};
use crate::map::Entries;
pub(crate) use crate::map::Key;
pub(crate) use crate::matrix::Matrix;
use crate::names::{Symbol, Symbols};
pub(crate) use crate::text::Str;
use crate::tree::Sort;
use std::cell::{Cell, RefCell, UnsafeCell};
use std::collections::HashMap;
use std::mem::MaybeUninit;
use std::ptr::{self, NonNull};
use std::rc::Rc;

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
    /// A trait or an interface.
    Trait(Gc<Body>),
    Instance(Gc<Instance>),
    Date(Gc<Date>),
    Duration(Gc<Duration>),
    /// A set, which is a map with only keys.
    Set(Gc<Map>),
    Bytes(Gc<Bytes>),
    Pattern(Gc<Pattern>),
    /// What tags of HTML make: text in which nothing is escaped any more.
    Html(Gc<Str>),
    /// A class that is written in Rust, by the host or in the library.
    Maker(Gc<HostClass>),
    /// An instance of one of the host's.
    Object(Gc<HostObject>),
    /// A variable shared with a closure. No program ever sees one.
    Cell(Gc<Cell<Value>>),
    /// What an error knows. No program ever sees one.
    Raised(Gc<Raised>),
    /// What a promise knows. No program ever sees one.
    Promise(Gc<Promise>),
    /// What a generator knows. No program ever sees one.
    Generator(Gc<Generator>),
    /// Rows and columns of decimals.
    Matrix(Gc<Matrix>),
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

    /// Only `false` and `null` count as false.
    #[inline(always)]
    pub fn is_true(self) -> bool {
        match self {
            Value::Bool(value) => value,
            Value::Unset | Value::Null => false,
            _ => true,
        }
    }

    pub fn is_unset(self) -> bool {
        matches!(self, Value::Unset)
    }

    /// What `type()` answers and what messages call it.
    pub fn type_name(self) -> &'static str {
        match self {
            Value::Unset
            | Value::Null
            | Value::Cell(_)
            | Value::Raised(_)
            | Value::Promise(_)
            | Value::Generator(_) => "null",
            Value::Bool(_) => "boolean",
            Value::Integer(_) | Value::Decimal(_) => "number",
            Value::String(_) => "string",
            Value::List(_) => "list",
            Value::Map(_) => "map",
            Value::Function(_) | Value::Native(_) => "function",
            Value::Module(_) => "library_module",
            Value::Class(class) if class.is_enum() => "enum",
            Value::Class(_) | Value::Maker(_) => "class",
            Value::Trait(body) if body.sort == Sort::Interface => "interface",
            Value::Trait(body) if body.sort == Sort::Type => "type",
            Value::Trait(_) => "trait",
            Value::Instance(_) => "instance",
            Value::Date(_) => "date",
            Value::Duration(_) => "duration",
            Value::Set(_) => "set",
            Value::Bytes(_) => "bytes",
            Value::Pattern(_) => "pattern",
            Value::Html(_) => "html",
            Value::Matrix(_) => "matrix",
            Value::Object(object) => object.class.type_name(),
        }
    }

    /// What it is, as a sentence says it: `a number`, `null`.
    pub fn described(self) -> String {
        match self {
            Value::Instance(instance) => match instance.case() {
                Some(case) => format!("`{case}`"),
                None if let Some(what) = instance.waits() => what.into(),
                None => format!("an instance of `{}`", instance.class.body.name),
            },
            Value::Module(_) => "a module".into(),
            Value::Object(object) => object.class.article.into(),
            _ => match self.type_name() {
                name @ ("null" | "bytes") => name.into(),
                "html" => "HTML".into(),
                name @ ("interface" | "enum") => format!("an {name}"),
                name => format!("a {name}"),
            },
        }
    }
}

/// Some of the kinds of value there are, each of which is a bit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kinds(u32);

impl Kinds {
    pub const NONE: Kinds = Kinds(0);
    pub const NULL: Kinds = Kinds(1 << 1);
    pub const ALL: Kinds = Kinds(u32::MAX);

    /// The one of a value.
    #[inline(always)]
    pub fn of(value: &Value) -> Kinds {
        // Counting them as the type itself does lets the compiler leave this out.
        Kinds(
            1 << match value {
                Value::Unset => 0,
                Value::Null => 1,
                Value::Bool(_) => 2,
                Value::Integer(_) => 3,
                Value::Decimal(_) => 4,
                Value::String(_) => 5,
                Value::List(_) => 6,
                Value::Map(_) => 7,
                Value::Function(_) => 8,
                Value::Native(_) => 9,
                Value::Module(_) => 10,
                Value::Class(_) => 11,
                Value::Trait(_) => 12,
                Value::Instance(_) => 13,
                Value::Date(_) => 14,
                Value::Duration(_) => 15,
                Value::Maker(_) => 16,
                Value::Object(_) => 17,
                Value::Cell(_) => 18,
                Value::Raised(_) => 19,
                Value::Promise(_) => 20,
                Value::Generator(_) => 21,
                Value::Set(_) => 22,
                Value::Bytes(_) => 23,
                Value::Pattern(_) => 24,
                Value::Html(_) => 25,
                Value::Matrix(_) => 26,
            },
        )
    }

    pub const LIST: Kinds = Kinds(1 << 6);
    pub const MAP: Kinds = Kinds(1 << 7);
    pub const NUMBER: Kinds = Kinds(1 << 3 | 1 << 4);
    pub const SET: Kinds = Kinds(1 << 22);
    pub const BYTES: Kinds = Kinds(1 << 23);
    pub const PATTERN: Kinds = Kinds(1 << 24);
    pub const HTML: Kinds = Kinds(1 << 25);
    pub const MATRIX: Kinds = Kinds(1 << 26);

    /// Those that a type in a program means by a name, unless that is one of a class.
    pub fn named(name: Symbol) -> Option<Kinds> {
        Some(Kinds(match name {
            Symbol::NULL => 1 << 1,
            Symbol::BOOLEAN => 1 << 2,
            Symbol::NUMBER => 1 << 3 | 1 << 4,
            Symbol::STRING => 1 << 5,
            Symbol::LIST => 1 << 6,
            Symbol::MAP => 1 << 7,
            Symbol::FUNCTION => 1 << 8 | 1 << 9,
            Symbol::DATE => 1 << 14,
            Symbol::DURATION => 1 << 15,
            _ => return None,
        }))
    }

    pub fn and(self, other: Kinds) -> Kinds {
        Kinds(self.0 | other.0)
    }

    /// The kind of value whose tag, the number that Rust gives it, is this one.
    #[allow(dead_code)]
    pub fn by_number(number: u32) -> Kinds {
        Kinds(
            1 << match number {
                16..=19 => number + 6,
                20..=25 => number - 4,
                _ => number,
            },
        )
    }

    /// Whether all of the others are among them.
    #[inline(always)]
    pub fn has(self, other: Kinds) -> bool {
        self.0 & other.0 == other.0
    }
}

impl Heap {
    pub fn string(&mut self, text: impl AsRef<str> + Into<Box<str>>) -> Value {
        Value::String(self.add(Str::new(text)))
    }

    /// Two strings, one behind the other.
    pub fn joined(&mut self, left: Gc<Str>, right: &str) -> Value {
        let text = left.join(right);
        Value::String(self.add(text))
    }

    /// A string of one character.
    pub fn character(&mut self, character: char) -> Value {
        self.string(&*character.encode_utf8(&mut [0; 4]))
    }

    /// A string that is there as long as the interpreter.
    pub fn permanent_string(&mut self, text: impl AsRef<str> + Into<Box<str>>) -> Value {
        Value::String(self.add_permanent(Str::new(text)))
    }

    pub fn html(&mut self, text: String) -> Value {
        Value::Html(self.add(Str::new(text)))
    }

    pub fn bytes(&mut self, bytes: Vec<u8>) -> Value {
        Value::Bytes(self.add(Bytes::new(bytes)))
    }

    /// A set of some values, all of which can be in one.
    pub fn set(&mut self, items: impl IntoIterator<Item = Key>) -> Value {
        let set = self.add(Map::default());
        items.into_iter().for_each(|item| set.set(self, item, Value::Null));
        Value::Set(set)
    }

    pub fn list(&mut self, items: Vec<Value>) -> Value {
        Value::List(self.add(List(UnsafeCell::new(items.into()))))
    }
}

impl Trace for Date {
    const IS_LEAF: bool = true;

    fn trace(&self, _: usize, _: &mut Marker) -> Option<usize> {
        None
    }
}

impl Trace for Duration {
    const IS_LEAF: bool = true;

    fn trace(&self, _: usize, _: &mut Marker) -> Option<usize> {
        None
    }
}

/// How many elements of a list or map are traced at once.
const PART: usize = 512;

/// A list.
pub(crate) struct List(UnsafeCell<Items>);

impl Trace for List {
    fn extra(&self) -> usize {
        self.items().capacity() * size_of::<Value>()
    }

    fn trace(&self, from: usize, marker: &mut Marker) -> Option<usize> {
        let rest = self.items().get(from..)?;
        marker.values(&rest[..rest.len().min(PART)]);
        (rest.len() > PART).then_some(from + PART)
    }
}

impl List {
    #[inline(always)]
    fn items(&self) -> &Items {
        // SAFETY: see the top of this file. No caller in this module keeps it.
        unsafe { &*self.0.get() }
    }

    #[inline(always)]
    #[allow(clippy::mut_from_ref)]
    fn items_mut(&self) -> &mut Items {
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
    pub fn set(&self, heap: &mut Heap, index: usize, value: Value) -> bool {
        match self.items_mut().get_mut(index) {
            Some(place) => {
                heap.lose(*place);
                *place = value;
                true
            }
            None => false,
        }
    }

    /// Adds nulls up to a length.
    pub fn grow(&self, heap: &mut Heap, length: usize) {
        heap.count(length.saturating_sub(self.len()) * size_of::<Value>());
        self.items_mut().grow(length);
    }

    /// Adds an element at the end. The heap should be told if it is one of many.
    #[inline(always)]
    pub fn push(&self, value: Value) {
        self.items_mut().push(value);
    }

    /// Copies a run of elements, which has to be inside the list.
    pub fn slice(&self, range: std::ops::Range<usize>) -> Vec<Value> {
        self.items()[range].to_vec()
    }

    /// The elements as they are now.
    pub fn snapshot(&self) -> Vec<Value> {
        self.items().to_vec()
    }
}

impl Gc<List> {
    /// Puts an element in front of another, or at the end. The place has to be
    /// inside the list or just past it.
    pub fn insert(self, heap: &mut Heap, index: usize, value: Value) {
        heap.count(size_of::<Value>());
        self.items_mut().insert(index, value);
        if let Some(traced) = heap.progress(self).filter(|traced| index < **traced) {
            *traced += 1;
        }
    }

    /// Takes an element out, if there is one there.
    pub fn remove(self, heap: &mut Heap, index: usize) -> Option<Value> {
        let removed = self.items_mut().remove(index)?;
        heap.lose(removed);
        if let Some(traced) = heap.progress(self).filter(|traced| index < **traced) {
            *traced -= 1;
        }
        Some(removed)
    }

    pub fn pop(self, heap: &mut Heap) -> Option<Value> {
        let removed = self.items_mut().pop()?;
        heap.lose(removed);
        Some(removed)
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
    /// How far its pairs are inside of it, for machine code.
    #[allow(dead_code)]
    pub(crate) const PAIRS: usize = std::mem::offset_of!(Map, 0) + Entries::PAIRS;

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

    /// One of a few pairs, whose keys are all different.
    pub fn of_few(pairs: Vec<(Value, Value)>) -> Map {
        Map(UnsafeCell::new(Entries::of_few(pairs)))
    }

    pub fn len(&self) -> usize {
        self.entries().len()
    }

    #[inline(always)]
    pub fn get(&self, key: Key) -> Option<Value> {
        self.entries().get(key)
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
    pub fn set_at(&self, heap: &mut Heap, place: usize, name: Gc<Str>, value: Value) -> bool {
        match self.entries_mut().at_mut(place, name) {
            Some(place) => {
                heap.lose(*place);
                *place = value;
                true
            }
            None => false,
        }
    }

    /// The first pair at or after a place, which moves past it.
    pub fn next(&self, place: &mut usize) -> Option<(Value, Value)> {
        self.entries().next(place)
    }

    /// The keys as they are now.
    pub fn keys(&self) -> Vec<Value> {
        let mut place = 0;
        std::iter::from_fn(|| self.next(&mut place)).map(|pair| pair.0).collect()
    }

    /// The pairs as they are now.
    pub fn snapshot(&self) -> Vec<(Value, Value)> {
        let mut place = 0;
        std::iter::from_fn(|| self.next(&mut place)).collect()
    }
}

impl Gc<Map> {
    pub fn set(self, heap: &mut Heap, key: Key, value: Value) {
        let entries = self.entries_mut();
        let gaps = entries.gaps();
        match entries.set(key, value) {
            Some((key, value)) => {
                heap.lose(key);
                heap.lose(value);
            }
            None => heap.count(2 * size_of::<Value>() + size_of::<u64>()),
        }
        self.closed(heap, gaps);
    }

    pub fn remove(self, heap: &mut Heap, key: Key) -> Option<Value> {
        let entries = self.entries_mut();
        let gaps = entries.gaps();
        let (key, value) = entries.remove(key)?;
        heap.lose(key);
        heap.lose(value);
        self.closed(heap, gaps);
        Some(value)
    }

    /// Traces the map from the start again if closing its gaps has moved pairs.
    /// One small enough to have none is traced all at once.
    fn closed(self, heap: &mut Heap, gaps: usize) {
        if self.entries().gaps() < gaps {
            heap.progress(self).into_iter().for_each(|traced| *traced = 0);
        }
    }
}

impl Trace for Map {
    fn extra(&self) -> usize {
        self.entries().size()
    }

    fn trace(&self, from: usize, marker: &mut Marker) -> Option<usize> {
        let rest = self.entries().pairs().get(from..)?;
        for (key, value) in &rest[..rest.len().min(PART)] {
            marker.value(*key);
            marker.value(*value);
        }
        (rest.len() > PART).then_some(from + PART)
    }
}

/// An instance of a class.
pub(crate) struct Instance {
    pub class: Gc<Class>,
    /// Where the class says each is, and never any more or fewer. They are right behind
    /// this, or in a box if it is not on the heap yet or its class has changed.
    fields: NonNull<Cell<Value>>,
    len: u32,
    /// How many there is room for behind it, with [`BOXED`] if they are not there.
    behind: u32,
}

/// That the fields of an instance are in a box of their own.
const BOXED: u32 = 1 << 31;

impl Drop for Instance {
    fn drop(&mut self) {
        if self.behind & BOXED != 0 {
            let fields = ptr::slice_from_raw_parts_mut(self.fields.as_ptr(), self.len as usize);
            // SAFETY: `boxed` made it from one.
            drop(unsafe { Box::from_raw(fields) });
        }
    }
}

impl Instance {
    /// How far the pointer to its fields is inside of it, for machine code.
    #[allow(dead_code)]
    pub(crate) const FIELDS: usize = std::mem::offset_of!(Instance, fields);

    /// One that is about to be changed. [`Heap::instance`] makes others.
    pub fn new(class: Gc<Class>) -> Instance {
        Self::boxed(class, class.template.iter().map(|value| Cell::new(*value)).collect(), 0)
    }

    fn boxed(class: Gc<Class>, fields: Box<[Cell<Value>]>, behind: u32) -> Instance {
        let len = fields.len() as u32;
        let fields = NonNull::from(Box::leak(fields)).cast();
        Instance { class, fields, len, behind: behind | BOXED }
    }

    /// One whose fields are there already.
    ///
    /// # Safety
    ///
    /// They have to be as many, and be right behind where it is put.
    #[inline(always)]
    pub unsafe fn with(class: Gc<Class>, fields: NonNull<Cell<Value>>, count: usize) -> Instance {
        Instance { class, fields, len: count as u32, behind: count as u32 }
    }

    #[inline(always)]
    fn fields(&self) -> &[Cell<Value>] {
        // SAFETY: there are that many, and they are there as long as it is.
        unsafe { std::slice::from_raw_parts(self.fields.as_ptr(), self.len as usize) }
    }

    /// What it is called in a program, if it is a case of an enum.
    pub fn case(&self) -> Option<String> {
        match self.class.is_enum().then(|| self.get(CASE_NAME)) {
            Some(Value::String(name)) => Some(format!("{}.{}", self.class.body.name, &**name)),
            _ => None,
        }
    }

    #[inline(always)]
    pub fn get(&self, place: u32) -> Value {
        self.fields()[place as usize].get()
    }

    /// The first of its fields, which is all that Rust looks at in some classes.
    pub fn first(&self) -> Value {
        self.fields().first().map_or(Value::Unset, Cell::get)
    }

    /// Copies a field to `to`.
    ///
    /// # Safety
    ///
    /// As for [`Value::copy`].
    #[inline(always)]
    pub unsafe fn copy(&self, place: u32, to: *mut Value) {
        // SAFETY: up to the caller.
        unsafe { Value::copy(self.fields()[place as usize].as_ptr(), to) };
    }

    #[inline(always)]
    pub fn set(&self, heap: &mut Heap, place: u32, value: Value) {
        heap.assign(&self.fields()[place as usize], value);
    }
}

impl Trace for Instance {
    fn extra(&self) -> usize {
        size_of_val(self.fields())
    }

    fn behind(&self) -> usize {
        (self.behind & !BOXED) as usize * size_of::<Value>()
    }

    fn trace(&self, _: usize, marker: &mut Marker) -> Option<usize> {
        marker.mark(self.class);
        self.fields().iter().for_each(|field| marker.value(field.get()));
        None
    }

    fn renewed(&self, me: Gc<Instance>, renewal: &mut Renewal) -> Option<Instance> {
        let fields = renewal.fields(me)?;
        Some(Instance::boxed(self.class, fields, self.behind & !BOXED))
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
    /// What a method was read from as a value, or null.
    pub receiver: Value,
}

impl Trace for Function {
    fn extra(&self) -> usize {
        size_of_val(&*self.cells)
    }

    fn trace(&self, _: usize, marker: &mut Marker) -> Option<usize> {
        marker.chunk(&self.chunk);
        marker.mark_all(&self.cells);
        marker.mark(self.globals);
        marker.mark_all(&self.home.get());
        marker.value(self.receiver);
        None
    }

    fn renewed(&self, _: Gc<Function>, renewal: &mut Renewal) -> Option<Function> {
        let chunk = renewal.chunk(&self.chunk);
        renewal.forget(chunk.as_ref().unwrap_or(&self.chunk));
        chunk.map(|chunk| Function { chunk, ..self.clone() })
    }
}

impl Trace for Cell<Value> {
    fn trace(&self, _: usize, marker: &mut Marker) -> Option<usize> {
        marker.value(self.get());
        None
    }
}

/// A function written in Rust.
pub(crate) struct Native {
    /// What messages call it, as in `math.sin()`.
    pub name: &'static str,
    pub arity: Arity,
    pub run: Run,
}

/// What one does.
pub(crate) enum Run {
    Own(fn(&mut Machine, Args) -> Outcome),
    /// Something of the host's.
    Host(Box<dyn Fn(&mut Call) -> Answer>),
    /// Gives a text a look, as `style()` of `ghost:terminal` says.
    Style(Rc<Look>),
}

impl Trace for Native {
    const IS_LEAF: bool = true;

    fn trace(&self, _: usize, _: &mut Marker) -> Option<usize> {
        None
    }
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

impl Trace for Module {
    /// Its functions are as permanent as it is.
    const IS_LEAF: bool = true;

    fn trace(&self, _: usize, _: &mut Marker) -> Option<usize> {
        None
    }
}

/// What a module written in Rust offers.
#[derive(Clone, Copy)]
pub(crate) enum Member {
    Method(Gc<Native>),
    /// Worked out each time it is read.
    Property(fn(&mut Machine) -> Outcome),
    /// A function or a class that is written in Ghost, which is loaded once it is asked for.
    Part(Part),
    /// The same, by something of the host's.
    Host(Gc<Native>),
    /// A class of the host's.
    Class(Gc<HostClass>),
}

/// Where a part is that is written in Ghost.
#[derive(Clone, Copy)]
pub(crate) enum Part {
    /// In the library, which says itself how to get it.
    Own(fn(&mut Machine) -> Outcome),
    /// In what a host has added: which of those, and what it is called there.
    Host(usize, Symbol),
}

impl Part {
    pub fn get(self, machine: &mut Machine) -> Outcome {
        match self {
            Part::Own(get) => get(machine),
            Part::Host(which, name) => machine.host_part(which, name),
        }
    }
}

impl Module {
    pub fn new(name: &'static str, members: Vec<(Symbol, Member)>) -> Module {
        let methods = members.iter().filter_map(|&(name, member)| match member {
            Member::Method(native) => Some((name, native)),
            Member::Property(_) | Member::Part(_) | Member::Host(_) | Member::Class(_) => None,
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
    /// The places that something declares, and whether that was a `const`.
    declared: RefCell<HashMap<u32, bool>>,
    /// The types of those that have one.
    types: RefCell<HashMap<u32, Rc<WrittenType>>>,
}

impl Globals {
    /// How far the values are inside of it, for machine code.
    #[allow(dead_code)]
    pub(crate) const VALUES: usize = std::mem::offset_of!(Globals, values);

    /// Notes a declaration, for text that comes later.
    pub fn declare(&self, place: u32, constant: bool, wanted: Option<Rc<WrittenType>>) {
        self.declared.borrow_mut().insert(place, constant);
        let mut types = self.types.borrow_mut();
        match wanted {
            Some(wanted) => types.insert(place, wanted),
            None => types.remove(&place),
        };
    }

    /// What a variable has to be, if that is written.
    pub fn wanted(&self, place: u32) -> Option<Rc<WrittenType>> {
        self.types.borrow().get(&place).cloned()
    }

    pub fn is_declared(&self, place: u32) -> bool {
        self.declared.borrow().contains_key(&place)
    }

    pub fn is_constant(&self, place: u32) -> bool {
        self.declared.borrow().get(&place) == Some(&true)
    }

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

    /// Lets a name mean something new from here on. Code that knows the place keeps it.
    pub fn forget(&self, name: Symbol) {
        // SAFETY: as above.
        unsafe { &mut *self.places.get() }.remove(&name);
    }

    /// Changes the value in a place.
    pub fn set(&self, heap: &mut Heap, place: u32, value: Value) {
        heap.lose(self.get(place));
        // SAFETY: as above. `get` has checked the place.
        unsafe { *self.at(place) = value };
    }

    /// The place of a name that has one.
    pub fn find(&self, name: Symbol) -> Option<u32> {
        // SAFETY: as above.
        unsafe { &*self.places.get() }.get(&name).copied()
    }

    /// The value of a name, if it has one.
    pub fn known(&self, name: Symbol) -> Option<Value> {
        let place = self.find(name)?;
        self.is_set(place).then(|| self.get(place))
    }

    /// Gives a name its first value.
    pub fn fill(&self, name: Symbol, value: Value) {
        let place = self.place(name);
        // SAFETY: as above, and it is one of the places.
        unsafe { *self.at(place) = value };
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

    /// Where a name's value is. It moves when a name is added. The heap has to be
    /// told of a value that is overwritten there.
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

impl Trace for Globals {
    fn trace(&self, _: usize, marker: &mut Marker) -> Option<usize> {
        // SAFETY: as above.
        marker.values(unsafe { &*self.values.get() });
        None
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
