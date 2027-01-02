//! What a program written in Rust adds to Ghost, and what the two hand each
//! other.
//!
//! A [`Module`] is what a Ghost program imports. It has functions, properties
//! that are worked out each time they are read, and [`Class`]es, whose instances
//! are Rust values that the program makes with `new`.
//!
//! ```
//! use ghost_lang::Interpreter;
//! use ghost_lang::host::{Class, Module, Value};
//! use std::cell::Cell;
//!
//! struct Door {
//!     is_open: Cell<bool>,
//! }
//!
//! let door = Class::<Door>::new("Door", "a door")
//!     .made_by(0, |_| Ok(Door { is_open: Cell::new(false) }))
//!     .method("open", 0, |door, _| {
//!         door.is_open.set(true);
//!         Ok(Value::Null)
//!     })
//!     .property("isOpen", |door, _| Ok(door.is_open.get().into()));
//!
//! let house = Module::new("house")
//!     .function("area", 2, |call| {
//!         let [width, depth] = call.numbers()?;
//!         Ok((width * depth).into())
//!     })
//!     .class(door);
//!
//! let mut ghost = Interpreter::new(std::io::stdout());
//! ghost.add_module("home", house);
//! ghost.run("main.gs", r#"
//!     import { Door } from "home:house";
//!     import "home:house";
//!
//!     let door = new Door();
//!
//!     function visit(times) {
//!         door.open();
//!         return house.area(times, 4);
//!     }
//! "#).unwrap();
//!
//! assert_eq!(ghost.call("visit", &[Value::Integer(3)]).unwrap(), Value::Decimal(12.0));
//! ```
//!
//! # What crosses over
//!
//! A [`Value`] is a copy. Whatever cannot be copied, such as a function, comes over
//! as a [`Kept`]: Ghost keeps the original until the last clone of that is dropped,
//! and a host can hand it back or call it at any later time.
//!
//! Everything here belongs to the thread of its interpreter. Work done on another
//! thread hands its result over in whatever way the host likes, and the host then
//! calls the program with it, between two other calls.
//!
//! # Letting go of what a value holds
//!
//! A program that no longer uses an instance does not free it at once: the
//! collector finds it some time later. One that holds something scarce should have
//! a method that lets go of it. [`Class::weight`] tells the collector about memory
//! that it cannot see, so that it comes round sooner.

use crate::bytes::MAX_BYTES;
use crate::display;
use crate::fault::{Fault, Kind, Part};
use crate::heap::{Gc, Marker, Trace};
use crate::library::arguments::check_count;
use crate::library::{self, Args, Scheme};
use crate::machine::Machine;
use crate::machine::wait::Promise;
use crate::names::{Symbol, Symbols};
use crate::ops::MAX_ITEMS;
use crate::suggest;
use crate::value::{self, Arity, Globals, Key, Map, Member, Native, Outcome, Run};
use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::{RangeFrom, RangeInclusive};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock, PoisonError};

pub use crate::tree::BinaryOp;

/// How a function that a program calls answers.
pub type Answer<T = Value> = Result<T, Box<Fault>>;

/// How deeply lists and maps that cross over can be inside each other.
const MAX_DEPTH: usize = 100;

// Values

/// A value on its way into a program or out of it.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `null`
    Null,
    /// `true` or `false`
    Bool(bool),
    /// A whole number.
    Integer(i64),
    /// Any other number.
    Decimal(f64),
    /// A string.
    String(String),
    /// The bytes in a `Bytes`.
    Bytes(Vec<u8>),
    /// A list.
    List(Vec<Value>),
    /// The pairs of a map, in their order.
    Map(Vec<(Value, Value)>),
    /// An instance of a [`Class`].
    Object(Object),
    /// Something that only Ghost can hold.
    Kept(Kept),
}

impl Value {
    /// An instance of a class, which has to be in a module of the interpreter that
    /// is given this.
    pub fn object<T: Any>(object: Rc<T>) -> Value {
        Value::Object(Object(object))
    }

    /// Whether a condition takes it for true: anything but `null` and `false`.
    pub fn is_true(&self) -> bool {
        !matches!(self, Value::Null | Value::Bool(false))
    }
}

macro_rules! from {
    ($($from:ty => |$value:ident| $made:expr;)*) => {
        $(impl From<$from> for Value {
            fn from($value: $from) -> Value {
                $made
            }
        })*
    };
}

from! {
    () => |_value| Value::Null;
    bool => |value| Value::Bool(value);
    i32 => |value| Value::Integer(value.into());
    u32 => |value| Value::Integer(value.into());
    i64 => |value| Value::Integer(value);
    f32 => |value| Value::Decimal(value.into());
    f64 => |value| Value::Decimal(value);
    &str => |value| Value::String(value.into());
    String => |value| Value::String(value);
    Vec<u8> => |value| Value::Bytes(value);
    Vec<Value> => |value| Value::List(value);
    Kept => |value| Value::Kept(value);
}

impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(value: Option<T>) -> Value {
        value.map_or(Value::Null, Into::into)
    }
}

/// An instance of a [`Class`], as part of a [`Value`].
#[derive(Clone)]
pub struct Object(Rc<dyn Any>);

impl Object {
    /// The Rust value, if it is of this type.
    pub fn get<T: Any>(&self) -> Option<Rc<T>> {
        self.0.clone().downcast().ok()
    }
}

impl fmt::Debug for Object {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Object")
    }
}

impl PartialEq for Object {
    /// Whether they are the same one.
    fn eq(&self, other: &Object) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// A value that Ghost keeps for a host, such as a function to be called later.
///
/// The program's own value, and everything that leads to, stays in memory until the
/// last clone is dropped. An instance of a host's class that has one of these can
/// therefore keep itself alive, if what is kept leads back to it.
#[derive(Clone)]
pub struct Kept {
    place: Rc<Place>,
    is_function: bool,
}

impl Kept {
    /// Whether it can be called.
    pub fn is_function(&self) -> bool {
        self.is_function
    }
}

impl fmt::Debug for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Kept")
    }
}

impl PartialEq for Kept {
    /// Whether one was cloned from the other.
    fn eq(&self, other: &Kept) -> bool {
        Rc::ptr_eq(&self.place, &other.place)
    }
}

/// Where in an interpreter a kept value is.
struct Place {
    shelf: Rc<RefCell<Shelf>>,
    index: usize,
    /// Whether it is what a call answered, so that nobody else has to know of it.
    is_answer: Cell<bool>,
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut shelf = self.shelf.borrow_mut();
        let value = std::mem::replace(&mut shelf.values[self.index], value::Value::Unset);
        if self.is_answer.get() {
            shelf.dropped.push(value);
        }
        shelf.free.push(self.index);
    }
}

#[derive(Default)]
struct Shelf {
    values: Vec<value::Value>,
    free: Vec<usize>,
    /// Promises of calls whose answer the host has thrown away.
    dropped: Vec<value::Value>,
}

/// What a machine knows about its host.
#[derive(Default)]
pub(crate) struct Host {
    /// The values the host keeps.
    shelf: Rc<RefCell<Shelf>>,
    classes: HashMap<TypeId, Gc<HostClass>>,
    /// What it has written in Ghost, for each module that has something.
    written: Vec<Written>,
}

/// A part of a module that is written in Ghost.
struct Written {
    module: &'static str,
    code: &'static str,
    /// The functions that only it can call.
    inside: Vec<(Symbol, Gc<Native>)>,
    /// What it declares, once a program has asked for any of it.
    globals: Option<Gc<Globals>>,
}

impl Host {
    pub fn trace(&self, marker: &mut Marker) {
        marker.mark_all(self.written.iter().filter_map(|written| written.globals.as_ref()));
        let shelf = self.shelf.borrow();
        marker.values(&shelf.values);
        marker.values(&shelf.dropped);
    }

    /// Takes the promises that the host has got as an answer and thrown away.
    pub fn take_dropped(&self) -> Vec<value::Value> {
        std::mem::take(&mut self.shelf.borrow_mut().dropped)
    }

    fn keep(&self, value: value::Value) -> Kept {
        let mut shelf = self.shelf.borrow_mut();
        let index = match shelf.free.pop() {
            Some(index) => {
                shelf.values[index] = value;
                index
            }
            None => {
                shelf.values.push(value);
                shelf.values.len() - 1
            }
        };
        let is_function = matches!(value, value::Value::Function(_) | value::Value::Native(_));
        let place = Place { shelf: self.shelf.clone(), index, is_answer: Cell::default() };
        Kept { place: Rc::new(place), is_function }
    }

    fn kept(&self, kept: &Kept) -> Outcome {
        if !Rc::ptr_eq(&self.shelf, &kept.place.shelf) {
            let message = "a value that another interpreter keeps was used in this one";
            return Err(Fault::new(Kind::Internal, message).into());
        }
        Ok(self.shelf.borrow().values[kept.place.index])
    }
}

// Declaring modules and classes

/// How many arguments something takes: `2`, `1..=3`, or `2..` for that many or
/// more.
#[derive(Clone, Copy, Debug)]
pub struct Takes(u8, u8);

impl From<Takes> for Arity {
    fn from(Takes(low, high): Takes) -> Arity {
        Arity(low, high)
    }
}

impl From<u8> for Takes {
    fn from(count: u8) -> Takes {
        Takes(count, count)
    }
}

impl From<RangeInclusive<u8>> for Takes {
    fn from(range: RangeInclusive<u8>) -> Takes {
        Takes(*range.start(), *range.end())
    }
}

impl From<RangeFrom<u8>> for Takes {
    fn from(range: RangeFrom<u8>) -> Takes {
        Takes(range.start, u8::MAX)
    }
}

type Function = Box<dyn Fn(&mut Call) -> Answer>;
/// Tells something of an instance.
type About<T> = Box<dyn Fn(&dyn Any) -> T>;
type MethodOf = Box<dyn Fn(&Rc<dyn Any>, &mut Call) -> Answer>;
/// Works something out with an instance on at least one side, if it can.
type Arithmetic = Box<dyn Fn(BinaryOp, [Value; 2]) -> Answer<Option<Value>>>;
type Negated = Box<dyn Fn(&dyn Any) -> Answer>;

/// A module that programs import as `scheme:name`, once it has been given to
/// [`Interpreter::add_module`](crate::Interpreter::add_module).
pub struct Module {
    name: &'static str,
    functions: Vec<(&'static str, Takes, Function)>,
    properties: Vec<(&'static str, Function)>,
    classes: Vec<Parts>,
    repeated: Vec<&'static str>,
    written: Option<(&'static str, &'static [&'static str])>,
    inside: Vec<(&'static str, Takes, Function)>,
}

impl Module {
    /// A module with nothing in it.
    pub fn new(name: &'static str) -> Module {
        Module {
            name,
            functions: Vec::new(),
            properties: Vec::new(),
            classes: Vec::new(),
            repeated: Vec::new(),
            written: None,
            inside: Vec::new(),
        }
    }

    /// Adds a function.
    pub fn function(
        mut self,
        name: &'static str,
        takes: impl Into<Takes>,
        run: impl Fn(&mut Call) -> Answer + 'static,
    ) -> Module {
        self.functions.push((name, takes.into(), Box::new(run)));
        self
    }

    /// Adds a property, which is worked out each time a program reads it. One that is
    /// imported by its name is read once, by the import.
    pub fn property(
        mut self,
        name: &'static str,
        read: impl Fn(&mut Call) -> Answer + 'static,
    ) -> Module {
        self.properties.push((name, Box::new(read)));
        self
    }

    /// Says that a function only sets something up, so that nothing is wrong with calling it
    /// again. When a program is changed with [`Interpreter::reload`](crate::Interpreter::reload),
    /// the calls of it that are outside of any function are made again.
    pub fn repeated(mut self, function: &'static str) -> Module {
        self.repeated.push(function);
        self
    }

    /// Adds a class.
    pub fn class<T: Any>(mut self, class: Class<T>) -> Module {
        self.classes.push(class.parts);
        self
    }

    /// Adds what is written in Ghost: the functions, classes and constants in `code` that are
    /// named in `names`. A program can extend such a class, which it can't do with a [`Class`].
    ///
    /// The code is run once, when a program first asks for any of it. It can import what has a
    /// scheme, such as `ghost:math` and other modules of the host, but no files. Reports never
    /// show it, and a mistake in it is an internal error, so a host tries all of it in its tests.
    ///
    /// # Panics
    ///
    /// If the module has such code already.
    pub fn written(mut self, code: &'static str, names: &'static [&'static str]) -> Module {
        assert!(self.written.is_none(), "`{}` has code in Ghost already", self.name);
        self.written = Some((code, names));
        self
    }

    /// Adds a function that only the code of [`Module::written`] can call.
    pub fn inside(
        mut self,
        name: &'static str,
        takes: impl Into<Takes>,
        run: impl Fn(&mut Call) -> Answer + 'static,
    ) -> Module {
        self.inside.push((name, takes.into(), Box::new(run)));
        self
    }
}

/// A class whose instances are Rust values.
///
/// A program makes them with `new`, calls their methods and reads their properties.
/// It cannot set a property, nor extend the class. [`Module::written`] is for classes that it can.
pub struct Class<T> {
    parts: Parts,
    of: std::marker::PhantomData<fn(&T)>,
}

struct Parts {
    of: TypeId,
    name: &'static str,
    article: &'static str,
    make: Option<(Takes, Function)>,
    methods: Vec<(&'static str, Takes, MethodOf)>,
    properties: Vec<(&'static str, MethodOf)>,
    text: Option<About<String>>,
    weight: Option<About<usize>>,
    arithmetic: Option<Arithmetic>,
    negated: Option<Negated>,
}

/// What a class was made for, which its own functions are only ever given.
fn known<T: Any>(object: &dyn Any) -> &T {
    object.downcast_ref().expect("a class only has instances of its own type")
}

impl<T: Any> Class<T> {
    /// A class with a name, and what messages call an instance, with its article:
    /// `a door`. What `type()` answers is that without the article.
    ///
    /// # Panics
    ///
    /// If there is no article.
    pub fn new(name: &'static str, instance: &'static str) -> Class<T> {
        assert!(instance.contains(' '), "`{instance}` should begin with `a` or `an`");
        let parts = Parts {
            of: TypeId::of::<T>(),
            name,
            article: instance,
            make: None,
            methods: Vec::new(),
            properties: Vec::new(),
            text: None,
            weight: None,
            arithmetic: None,
            negated: None,
        };
        Class { parts, of: std::marker::PhantomData }
    }

    /// Says what `new` does. Without this only the host can make instances.
    pub fn made_by<M: Into<Rc<T>>>(
        mut self,
        takes: impl Into<Takes>,
        make: impl Fn(&mut Call) -> Answer<M> + 'static,
    ) -> Class<T> {
        let make = move |call: &mut Call| Ok(Value::object(make(call)?.into()));
        self.parts.make = Some((takes.into(), Box::new(make)));
        self
    }

    /// Adds a method.
    pub fn method(
        mut self,
        name: &'static str,
        takes: impl Into<Takes>,
        run: impl Fn(&Rc<T>, &mut Call) -> Answer + 'static,
    ) -> Class<T> {
        self.parts.methods.push((name, takes.into(), Self::typed(run)));
        self
    }

    /// Adds a property, which is worked out each time a program reads it.
    pub fn property(
        mut self,
        name: &'static str,
        read: impl Fn(&Rc<T>, &mut Call) -> Answer + 'static,
    ) -> Class<T> {
        self.parts.properties.push((name, Self::typed(read)));
        self
    }

    fn typed(run: impl Fn(&Rc<T>, &mut Call) -> Answer + 'static) -> MethodOf {
        Box::new(move |object, call| {
            let object = object.clone().downcast::<T>();
            run(&object.expect("a class only has instances of its own type"), call)
        })
    }

    /// Says how an instance is written by `console.log()` and in a template. It is
    /// the name of the class if nothing does.
    pub fn text(mut self, text: impl Fn(&T) -> String + 'static) -> Class<T> {
        self.parts.text = Some(Box::new(move |object| text(known(object))));
        self
    }

    /// Says how many bytes an instance holds that the collector cannot see, such as
    /// the pixels of a picture.
    pub fn weight(mut self, weight: impl Fn(&T) -> usize + 'static) -> Class<T> {
        self.parts.weight = Some(Box::new(move |object| weight(known(object))));
        self
    }

    /// Says what `+`, `-`, `*`, `/` and `%` do when an instance is on either side. This is
    /// for arithmetic, which is all that these mean in Ghost: joining two things, or adding
    /// something to a collection, is a method.
    ///
    /// Both sides come in the order they were written. `None` means that the class has no
    /// answer to this operator with these sides. An instance of another class on the right is
    /// then asked, and if there is none that knows either, Ghost reports that it can't be done.
    ///
    /// ```
    /// use ghost_lang::Interpreter;
    /// use ghost_lang::host::{BinaryOp, Class, Module, Value};
    /// use std::rc::Rc;
    ///
    /// struct Meters(f64);
    ///
    /// let meters = Class::<Meters>::new("Meters", "a length")
    ///     .made_by(1, |call| Ok(Meters(call.number(0)?)))
    ///     .property("value", |meters, _| Ok(meters.0.into()))
    ///     .arithmetic(|operator, [left, right]| {
    ///         let (Value::Object(left), Value::Object(right)) = (left, right) else {
    ///             return Ok(None);
    ///         };
    ///         let (Some(a), Some(b)) = (left.get::<Meters>(), right.get::<Meters>()) else {
    ///             return Ok(None);
    ///         };
    ///         let length = match operator {
    ///             BinaryOp::Add => a.0 + b.0,
    ///             BinaryOp::Subtract => a.0 - b.0,
    ///             _ => return Ok(None),
    ///         };
    ///         Ok(Some(Value::object(Rc::new(Meters(length)))))
    ///     });
    ///
    /// let mut ghost = Interpreter::new(std::io::stdout());
    /// ghost.add_module("app", Module::new("units").class(meters));
    /// ghost.run("main.gs", "import { Meters } from \"app:units\";").unwrap();
    /// let sum = ghost.evaluate("main.gs", "(new Meters(2) + new Meters(3)).value").unwrap();
    /// assert_eq!(sum.as_deref(), Some("5"));
    /// ```
    pub fn arithmetic(
        mut self,
        work_out: impl Fn(BinaryOp, [Value; 2]) -> Answer<Option<Value>> + 'static,
    ) -> Class<T> {
        self.parts.arithmetic = Some(Box::new(work_out));
        self
    }

    /// Says what `-` before an instance makes.
    pub fn negated(mut self, negated: impl Fn(&T) -> Answer + 'static) -> Class<T> {
        self.parts.negated = Some(Box::new(move |object| negated(known(object))));
        self
    }
}

/// A text that is there as long as the process. Each one is only ever kept once, so
/// that making many interpreters does not take more and more memory.
fn permanent(text: String) -> &'static str {
    static TEXTS: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut texts =
        TEXTS.get_or_init(Mutex::default).lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = texts.get(&*text) {
        return known;
    }
    let text: &'static str = Box::leak(text.into_boxed_str());
    texts.insert(text);
    text
}

// The same, as the machine has them

/// A class of the host's.
pub(crate) struct HostClass {
    pub name: &'static str,
    /// What messages call an instance, with an article.
    pub article: &'static str,
    make: Option<Gc<Native>>,
    methods: Symbols<HostMethod>,
    properties: Symbols<HostMethod>,
    text: Option<About<String>>,
    weight: Option<About<usize>>,
    arithmetic: Option<Arithmetic>,
    negated: Option<Negated>,
    /// The values that it makes, if it is one of the library's. Those are no [`HostObject`]s.
    pub own: Option<Own>,
}

/// The values that are made with `new` by a class of the library's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Own {
    Set,
    Bytes,
    Matrix,
    Pattern,
    Html,
}

impl Own {
    pub fn kinds(self) -> value::Kinds {
        match self {
            Own::Set => value::Kinds::SET,
            Own::Bytes => value::Kinds::BYTES,
            Own::Matrix => value::Kinds::MATRIX,
            Own::Pattern => value::Kinds::PATTERN,
            Own::Html => value::Kinds::HTML,
        }
    }
}

/// What an instance of the host's can do.
pub(crate) struct HostMethod {
    name: &'static str,
    pub arity: Arity,
    run: MethodOf,
}

impl HostClass {
    /// One of its methods, for as long as the interpreter is there.
    #[allow(dead_code)]
    pub fn method(&self, name: Symbol) -> Option<&HostMethod> {
        self.methods.get(&name)
    }

    pub fn of_library(name: &'static str, own: Own, make: Gc<Native>) -> HostClass {
        HostClass {
            name,
            article: "",
            make: Some(make),
            methods: Symbols::default(),
            properties: Symbols::default(),
            text: None,
            weight: None,
            arithmetic: None,
            negated: None,
            own: Some(own),
        }
    }

    /// The class of something that only the library's own code ever holds.
    #[cfg(feature = "http")]
    pub fn hidden(name: &'static str) -> HostClass {
        HostClass {
            name,
            article: "",
            make: None,
            methods: Symbols::default(),
            properties: Symbols::default(),
            text: None,
            weight: None,
            arithmetic: None,
            negated: None,
            own: None,
        }
    }

    /// Whether a value is one of those that it makes, and no object of a host's.
    pub fn makes(&self, value: &value::Value) -> bool {
        self.own.is_some_and(|own| own.kinds().has(value::Kinds::of(value)))
    }

    /// How many arguments `new` takes, if there can be one.
    pub fn arity(&self) -> Option<Arity> {
        self.make.map(|make| make.arity)
    }

    /// Whether its instances can stand beside `+` and the like.
    pub fn has_arithmetic(&self) -> bool {
        self.arithmetic.is_some()
    }

    /// Whether `-` can stand before one.
    pub fn has_negated(&self) -> bool {
        self.negated.is_some()
    }

    /// Whether an instance has a member.
    pub fn has(&self, name: crate::names::Symbol) -> bool {
        self.methods.contains_key(&name) || self.properties.contains_key(&name)
    }

    /// What `type()` answers for an instance.
    pub fn type_name(&self) -> &'static str {
        self.article.split_once(' ').map_or(self.article, |parts| parts.1)
    }
}

impl Trace for HostClass {
    /// Its functions are as permanent as it is.
    const IS_LEAF: bool = true;

    fn trace(&self, _: usize, _: &mut Marker) -> Option<usize> {
        None
    }
}

/// An instance of one.
pub(crate) struct HostObject {
    pub class: Gc<HostClass>,
    object: Rc<dyn Any>,
}

impl HostObject {
    #[cfg(feature = "http")]
    pub fn new(class: Gc<HostClass>, object: Rc<dyn Any>) -> HostObject {
        HostObject { class, object }
    }

    /// What it is in Rust, if it is one of these.
    #[cfg(feature = "http")]
    pub fn read<T: Any>(&self) -> Option<Rc<T>> {
        self.object.clone().downcast().ok()
    }

    pub fn is(&self, other: &HostObject) -> bool {
        Rc::ptr_eq(&self.object, &other.object)
    }

    pub fn text(&self) -> String {
        match &self.class.text {
            Some(text) => text(&*self.object),
            None => self.class.name.into(),
        }
    }
}

impl Trace for HostObject {
    /// Its class is permanent, and what a host keeps is marked for itself.
    const IS_LEAF: bool = true;

    fn extra(&self) -> usize {
        self.class.weight.as_ref().map_or(0, |weight| weight(&*self.object))
    }

    fn trace(&self, _: usize, _: &mut Marker) -> Option<usize> {
        None
    }
}

/// Runs something of the host's. Nothing in it should panic, and if it does the
/// program is told of a bug that is not its own.
fn unless_it_panics<A>(name: &str, run: impl FnOnce() -> Answer<A>) -> Answer<A> {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| {
        let message = format!("`{name}` stopped unexpectedly");
        let help = "this is a bug in what runs your program, not in the program itself";
        Err(Box::new(Fault::new(Kind::Internal, message).with_help(help)).finally())
    })
}

/// The same for what a program calls, whose answer is for the program.
fn guarded(machine: &mut Machine, args: Args, run: impl FnOnce(&mut Call) -> Answer) -> Outcome {
    let answer = unless_it_panics(args.name, || run(&mut Call { machine, args }))?;
    // Most answer nothing, or something as plain.
    Ok(match answer {
        Value::Null => value::Value::Null,
        Value::Bool(value) => value::Value::Bool(value),
        Value::Integer(value) => value::Value::Integer(value),
        Value::Decimal(value) => value::Value::Decimal(value),
        answer => return machine.take_in(answer, 0),
    })
}

impl Machine {
    pub fn call_host(&mut self, run: &Function, args: Args) -> Outcome {
        guarded(self, args, run)
    }

    /// Reads a property of an instance, if there is one of that name.
    pub fn host_property(&mut self, object: Gc<HostObject>, name: Symbol) -> Option<Outcome> {
        let class = object.class;
        let property = class.properties.get(&name)?;
        let own = object.object.clone();
        let args = Args { name: property.name, start: 0, count: 0 };
        Some(guarded(self, args, |call| (property.run)(&own, call)))
    }

    /// Calls a method of an instance, if there is one of that name.
    pub fn host_method(
        &mut self,
        object: Gc<HostObject>,
        name: Symbol,
        start: usize,
        count: usize,
    ) -> Option<Outcome> {
        let class = object.class;
        let method = class.methods.get(&name)?;
        Some(self.call_host_method(object, method, start, count))
    }

    /// The same, of one that was found before.
    pub fn call_host_method(
        &mut self,
        object: Gc<HostObject>,
        method: &HostMethod,
        start: usize,
        count: usize,
    ) -> Outcome {
        check_count(method.name, method.arity, count)?;
        let own = object.object.clone();
        let args = Args { name: method.name, start, count };
        let held = self.held.len();
        let answer = guarded(self, args, |call| (method.run)(&own, call));
        self.held.truncate(held);
        answer
    }

    /// Works out `left + right` and the like with an instance of the host's on one side, if
    /// its class can. The left one is asked first.
    pub fn host_arithmetic(
        &mut self,
        operator: BinaryOp,
        left: value::Value,
        right: value::Value,
    ) -> Outcome<Option<value::Value>> {
        let class = |side| match side {
            value::Value::Object(object) => Some(object.class),
            _ => None,
        };
        let first = class(left);
        let second = class(right).filter(|class| Some(*class) != first);
        for class in [first, second].into_iter().flatten() {
            let Some(work_out) = &class.arithmetic else { continue };
            let sides = [self.hand_over(left, 0)?, self.hand_over(right, 0)?];
            let answer = unless_it_panics(operator.symbol(), || work_out(operator, sides));
            let Some(answer) = answer.map_err(|fault| {
                Box::new(fault.about(Part::Left, left).about(Part::Right, right))
            })?
            else {
                continue;
            };
            return self.take_in(answer, 0).map(Some);
        }
        Ok(None)
    }

    /// Works out `-value` for an instance of the host's, if its class can.
    pub fn host_negated(&mut self, value: value::Value) -> Outcome<Option<value::Value>> {
        let value::Value::Object(object) = value else { return Ok(None) };
        let Some(negated) = &object.class.negated else { return Ok(None) };
        let answer = unless_it_panics("-", || negated(&*object.object))?;
        self.take_in(answer, 0).map(Some)
    }

    /// What `new` answers for a class of the host's.
    pub fn make_host(&mut self, class: Gc<HostClass>, start: usize, count: usize) -> Outcome {
        let Some(native) = class.make else {
            let message = format!("`{}` can't be made with `new`", class.name);
            return Err(Box::new(Fault::new(Kind::Type, message)));
        };
        self.call_rust(&native, Args { name: native.name, start, count })
    }

    /// The methods of a class, and how many arguments each takes.
    pub fn host_methods(&self, class: Gc<HostClass>) -> Vec<(&str, Arity)> {
        class.methods.iter().map(|(name, method)| (self.names.text(*name), method.arity)).collect()
    }

    /// The members of an instance, for a report.
    pub fn host_names(&self, class: Gc<HostClass>, methods: bool) -> Vec<&str> {
        let members = if methods { &class.methods } else { &class.properties };
        members.keys().map(|name| self.names.text(*name)).collect()
    }

    /// Makes what a host hands over into a value of the program's.
    pub fn take_in(&mut self, value: Value, depth: usize) -> Outcome {
        if depth > MAX_DEPTH {
            return Err(too_deep());
        }
        Ok(match value {
            Value::Null => value::Value::Null,
            Value::Bool(value) => value::Value::Bool(value),
            Value::Integer(value) => value::Value::Integer(value),
            Value::Decimal(value) => value::Value::Decimal(value),
            Value::String(text) => return self.text(text),
            Value::Bytes(bytes) if bytes.len() > MAX_BYTES => {
                return Err(library::bytes::too_long());
            }
            Value::Bytes(bytes) => self.heap.bytes(bytes),
            Value::List(items) => {
                if items.len() > MAX_ITEMS {
                    return Err(library::too_long());
                }
                let items: Outcome<Vec<_>> =
                    items.into_iter().map(|item| self.take_in(item, depth + 1)).collect();
                self.heap.list(items?)
            }
            Value::Map(pairs) => {
                let map = self.heap.add(Map::default());
                for (key, value) in pairs {
                    let key = self.take_in(key, depth + 1)?;
                    let key = Key::new(key).ok_or_else(|| {
                        let message = format!("{} can't be the key of a map", key.described());
                        Box::new(Fault::new(Kind::Type, message).with_help(library::KEY_HELP))
                    })?;
                    let value = self.take_in(value, depth + 1)?;
                    map.set(&mut self.heap, key, value);
                }
                value::Value::Map(map)
            }
            Value::Object(Object(object)) => {
                let Some(class) = self.host.classes.get(&(*object).type_id()).copied() else {
                    let message = "an instance was handed over whose class is in no module";
                    return Err(Box::new(Fault::new(Kind::Internal, message)));
                };
                value::Value::Object(self.heap.add(HostObject { class, object }))
            }
            Value::Kept(kept) => self.host.kept(&kept)?,
        })
    }

    /// Copies a value of the program's for the host.
    pub fn hand_over(&self, value: value::Value, depth: usize) -> Answer {
        if depth > MAX_DEPTH {
            return Err(too_deep());
        }
        Ok(match value {
            value::Value::Null | value::Value::Unset => Value::Null,
            value::Value::Bool(value) => Value::Bool(value),
            value::Value::Integer(value) => Value::Integer(value),
            value::Value::Decimal(value) => Value::Decimal(value),
            value::Value::String(text) | value::Value::Html(text) => {
                Value::String((*text).to_owned())
            }
            value::Value::Bytes(bytes) => Value::Bytes(bytes.read().clone()),
            value::Value::List(list) => {
                let items = list.snapshot().into_iter();
                Value::List(
                    items.map(|item| self.hand_over(item, depth + 1)).collect::<Answer<_>>()?,
                )
            }
            value::Value::Map(map) => {
                let pairs = map.snapshot().into_iter().map(|(key, value)| {
                    Ok((self.hand_over(key, depth + 1)?, self.hand_over(value, depth + 1)?))
                });
                Value::Map(pairs.collect::<Answer<_>>()?)
            }
            value::Value::Object(object) => Value::Object(Object(object.object.clone())),
            other => Value::Kept(self.host.keep(other)),
        })
    }

    /// Makes a module of the host's something that can be imported.
    pub fn add_module(&mut self, scheme: &'static str, module: Module) {
        assert!(scheme != library::SCHEME, "`{scheme}:` is for Ghost's own modules");
        let Module { name, functions, properties, classes, repeated, written, inside } = module;
        let mut members = Vec::new();
        for (short, takes, run) in functions {
            let native = self.host_native(permanent(format!("{name}.{short}()")), takes, run);
            members.push((self.names.intern(short), Member::Method(native)));
            self.repeated.extend(repeated.contains(&short).then_some(native));
        }
        for (short, read) in properties {
            let native = self.host_native(permanent(format!("{name}.{short}")), 0.into(), read);
            members.push((self.names.intern(short), Member::Host(native)));
        }
        for parts in classes {
            let short = self.names.intern(parts.name);
            members.push((short, Member::Class(self.add_class(parts))));
        }
        if let Some((code, names)) = written {
            let inside = inside.into_iter().map(|(short, takes, run)| {
                let full = permanent(format!("{name}.{short}()"));
                (self.names.intern(short), self.host_native(full, takes, run))
            });
            let inside = inside.collect();
            let which = self.host.written.len();
            self.host.written.push(Written { module: name, code, inside, globals: None });
            for short in names {
                let short = self.names.intern(short);
                members.push((short, Member::Part(value::Part::Host(which, short))));
            }
        }
        let module = self.heap.add_permanent(value::Module::new(name, members));
        let scheme = match self.schemes.iter_mut().find(|known| known.name == scheme) {
            Some(known) => known,
            None => {
                self.schemes.push(Scheme { name: scheme, entries: Vec::new() });
                self.schemes.last_mut().expect("it was added just now")
            }
        };
        let is_there = scheme.entries.iter().any(|entry| entry.0 == name);
        assert!(!is_there, "there is a module `{}:{name}` already", scheme.name);
        scheme.entries.push((name, value::Value::Module(module)));
    }

    /// What the host has written in Ghost for a module, which is run the first time.
    fn load_host_part(&mut self, which: usize) -> Outcome<Gc<Globals>> {
        let written = &self.host.written[which];
        if let Some(globals) = written.globals {
            return Ok(globals);
        }
        let (module, code) = (written.module, written.code);
        let mut helpers = self.builtins.clone();
        let inside = written.inside.iter();
        helpers.extend(inside.map(|(name, native)| (*name, value::Value::Native(*native))));
        let globals = self.run_written(module, code, &helpers)?;
        Ok(*self.host.written[which].globals.insert(globals))
    }

    pub fn load_host_parts(&mut self) -> Outcome<()> {
        (0..self.host.written.len()).try_for_each(|which| self.load_host_part(which).map(drop))
    }

    /// One of the parts that the host has written in Ghost.
    pub fn host_part(&mut self, which: usize, name: Symbol) -> Outcome {
        let globals = self.load_host_part(which)?;
        let place = globals.find(name).filter(|place| globals.is_set(*place));
        let place = place.unwrap_or_else(|| {
            panic!(
                "`{}` doesn't declare `{}`",
                self.host.written[which].module,
                self.names.text(name)
            )
        });
        Ok(globals.get(place))
    }

    /// The same, if it has been loaded.
    pub fn known_host_part(&self, which: usize, name: Symbol) -> Option<value::Value> {
        self.host.written[which].globals?.known(name)
    }

    fn host_native(&mut self, name: &'static str, takes: Takes, run: Function) -> Gc<Native> {
        self.heap.add_permanent(Native { name, arity: takes.into(), run: Run::Host(run) })
    }

    fn add_class(&mut self, parts: Parts) -> Gc<HostClass> {
        let Parts { of, name, article, make, methods, properties, text, weight, .. } = parts;
        let (arithmetic, negated) = (parts.arithmetic, parts.negated);
        let make = make
            .map(|(takes, make)| self.host_native(permanent(format!("new {name}()")), takes, make));
        let kind = article.split_once(' ').map_or(article, |parts| parts.1);
        let methods = methods.into_iter().map(|(short, takes, run)| {
            let name = permanent(format!("{kind}.{short}()"));
            (self.names.intern(short), HostMethod { name, arity: takes.into(), run })
        });
        let methods = methods.collect();
        let properties = properties.into_iter().map(|(short, run)| {
            let name = permanent(format!("{kind}.{short}"));
            (self.names.intern(short), HostMethod { name, arity: Arity(0, 0), run })
        });
        let properties = properties.collect();
        let class = HostClass {
            name,
            article,
            make,
            methods,
            properties,
            text,
            weight,
            arithmetic,
            negated,
            own: None,
        };
        let class = self.heap.add_permanent(class);
        let before = self.host.classes.insert(of, class);
        assert!(before.is_none(), "`{name}` is a second class for one type");
        class
    }

    /// Calls a function that a host keeps, with nothing else in progress.
    pub fn call_kept(&mut self, kept: &Kept, given: &[Value]) -> Answer {
        let function = self.host.kept(kept)?;
        self.call_from_host(function, "the function", given)
    }

    /// The same, by the name the last program declared it under.
    pub fn call_declared(&mut self, name: &str, given: &[Value]) -> Answer {
        match self.declared(name) {
            Some(function) => self.call_from_host(function, &format!("`{name}()`"), given),
            None => Err(Box::new(Fault::unknown(name))),
        }
    }

    fn call_from_host(&mut self, function: value::Value, name: &str, given: &[Value]) -> Answer {
        let given = given.iter().map(|value| self.take_in(value.clone(), 0));
        let given: Vec<_> = given.collect::<Outcome<_>>()?;
        let answer = self.start(function, name, &given)?;
        let handed = self.hand_over(answer, 0)?;
        if let Value::Kept(kept) = &handed
            && self.promise_in(answer).is_some()
        {
            kept.place.is_answer.set(true);
        }
        Ok(handed)
    }

    /// Settles a promise that the host keeps.
    pub fn settle_kept(&mut self, kept: &Kept, outcome: Answer) -> Outcome<bool> {
        let promise = self.kept_promise(kept, "settled")?;
        let outcome = outcome.and_then(|value| self.take_in(value, 0));
        Ok(self.settle_with(promise, outcome))
    }

    /// Stops one, and all that it was waiting for.
    pub fn stop_kept(&mut self, kept: &Kept) -> Outcome<bool> {
        let promise = self.kept_promise(kept, "stopped")?;
        Ok(self.stop(promise))
    }

    fn kept_promise(&self, kept: &Kept, done: &str) -> Outcome<Gc<Promise>> {
        let value = self.host.kept(kept)?;
        self.promise_in(value).ok_or_else(|| {
            let message =
                format!("{} was to be {done}, and only a promise can be", value.described());
            Box::new(Fault::new(Kind::Internal, message))
        })
    }

    /// What a promise that the host keeps has come to, if it is settled.
    pub fn outcome_of(&mut self, kept: &Kept) -> Option<Answer> {
        let value = match self.host.kept(kept) {
            Ok(value) => value,
            Err(fault) => return Some(Err(fault)),
        };
        let outcome = match self.promise_in(value) {
            Some(promise) => self.come_to(promise)?,
            None => Ok(value),
        };
        self.thrown = None;
        Some(outcome.and_then(|value| self.hand_over(value, 0)).map_err(|mut fault| {
            fault.is_thrown = false;
            fault
        }))
    }

    pub fn keep_declared(&self, name: &str) -> Option<Kept> {
        Some(self.host.keep(self.declared(name)?))
    }

    /// A function that the last program declared outside any other.
    pub fn declared(&self, name: &str) -> Option<value::Value> {
        let globals = self.session?;
        let place = globals.find(self.names.find(name)?)?;
        let value = globals.get(place);
        matches!(value, value::Value::Function(_) | value::Value::Native(_)).then_some(value)
    }
}

fn too_deep() -> Box<Fault> {
    let message = format!("lists and maps can't be more than {MAX_DEPTH} deep here");
    Box::new(Fault::new(Kind::Value, message))
}

// Being called

/// A call that a program makes, with its arguments. How many there are has been
/// checked.
pub struct Call<'a> {
    machine: &'a mut Machine,
    args: Args,
}

impl Call<'_> {
    /// What messages call the function, as in `canvas.print()`.
    pub fn name(&self) -> &'static str {
        self.args.name
    }

    /// How many arguments there are.
    pub fn count(&self) -> usize {
        self.args.count
    }

    /// Whether an argument is `null` or was left out.
    pub fn is_null(&self, index: usize) -> bool {
        matches!(self.machine.argument(self.args, index), value::Value::Null)
    }

    /// A copy of any argument. One that was left out is null.
    pub fn value(&self, index: usize) -> Answer {
        self.machine.hand_over(self.machine.argument(self.args, index), 0)
    }

    /// An argument that has to be a number.
    #[inline]
    pub fn number(&self, index: usize) -> Answer<f64> {
        match self.machine.argument(self.args, index) {
            value::Value::Decimal(number) => Ok(number),
            value::Value::Integer(number) => Ok(number as f64),
            _ => self.machine.number(self.args, index).map(decimal),
        }
    }

    /// The same, if it is there.
    #[inline]
    pub fn number_or(&self, index: usize, otherwise: f64) -> Answer<f64> {
        if index < self.args.count { self.number(index) } else { Ok(otherwise) }
    }

    /// The first arguments, which all have to be numbers.
    #[inline]
    pub fn numbers<const N: usize>(&self) -> Answer<[f64; N]> {
        let mut numbers = [0.0; N];
        for (index, number) in numbers.iter_mut().enumerate() {
            *number = self.number(index)?;
        }
        Ok(numbers)
    }

    /// Every argument, all of which have to be numbers.
    pub fn all_numbers(&self) -> Answer<Vec<f64>> {
        (0..self.args.count).map(|index| self.number(index)).collect()
    }

    /// An argument that has to be a list of numbers.
    pub fn list_of_numbers(&self, index: usize) -> Answer<Vec<f64>> {
        let list = self.machine.list(self.args, index)?;
        let mut numbers = Vec::with_capacity(list.len());
        for place in 0..list.len() {
            match list.get(place).unwrap_or(value::Value::Null) {
                item @ (value::Value::Integer(_) | value::Value::Decimal(_)) => {
                    numbers.push(decimal(item));
                }
                other => {
                    let got = format!("{} at index {place}", other.described());
                    let list = value::Value::List(list);
                    return Err(self.args.refuse_for(index, "a list of numbers", &got, list));
                }
            }
        }
        Ok(numbers)
    }

    /// An argument that has to be a whole number.
    pub fn integer(&self, index: usize) -> Answer<i64> {
        self.machine.integer(self.args, index)
    }

    /// An argument that has to be true or false.
    pub fn boolean(&self, index: usize) -> Answer<bool> {
        self.machine.boolean(self.args, index)
    }

    /// An argument that has to be a string.
    pub fn string(&self, index: usize) -> Answer<&str> {
        match self.machine.argument(self.args, index) {
            // It is in a register that nothing changes while `self` is borrowed.
            value::Value::String(_) => match &self.machine.stack[self.args.start + index] {
                value::Value::String(text) => Ok(text),
                _ => unreachable!("it is a string"),
            },
            other => Err(self.args.refuse(index, "a string", other)),
        }
    }

    /// Any argument as `console.log()` would write it, which can run a `toString()`
    /// of the program's.
    pub fn text(&mut self, index: usize) -> Answer<String> {
        let mut text = String::new();
        let value = self.machine.argument(self.args, index);
        self.machine.write(self.args, &mut text, value)?;
        Ok(text)
    }

    /// An argument that has to be a function, to be called now or later.
    pub fn function(&self, index: usize) -> Answer<Kept> {
        Ok(self.machine.host.keep(self.machine.function(self.args, index)?))
    }

    /// An argument that has to be an instance of a class of the host's.
    ///
    /// # Panics
    ///
    /// If there is no class for that type.
    pub fn object<T: Any>(&self, index: usize) -> Answer<Rc<T>> {
        self.try_object(index).ok_or_else(|| {
            let class = self.machine.host.classes.get(&TypeId::of::<T>());
            self.refuse(index, class.expect("the type has a class").article)
        })
    }

    /// The same, or `None` for anything else.
    pub fn try_object<T: Any>(&self, index: usize) -> Option<Rc<T>> {
        match self.machine.argument(self.args, index) {
            value::Value::Object(object) => object.object.clone().downcast().ok(),
            _ => None,
        }
    }

    /// An argument that has to be one of some names. It answers which.
    pub fn one_of(&self, index: usize, names: &[&str]) -> Answer<usize> {
        let given = self.string(index)?;
        names.iter().position(|name| *name == given).ok_or_else(|| {
            let value = self.machine.argument(self.args, index);
            let wanted = listed(names);
            let message =
                format!("`{}` expects {wanted}, got {}", self.name(), display::brief(value));
            let fault = Fault::new(Kind::Value, message).about(Part::Argument(index), value);
            Box::new(match suggest::nearest(given, names.iter().copied()) {
                Some(meant) => fault.with_help(format!("did you mean {meant:?}?")),
                None => fault,
            })
        })
    }

    /// The fault of an argument that is not what it has to be: `wanted`, with its
    /// article.
    pub fn refuse(&self, index: usize, wanted: &str) -> Box<Fault> {
        self.args.refuse(index, wanted, self.machine.argument(self.args, index))
    }

    /// A fault about the call. The message goes on where the name of the function
    /// ends: `can't open the door`.
    pub fn fault(&self, kind: Kind, message: impl fmt::Display) -> Fault {
        Fault::new(kind, format!("`{}` {message}", self.name()))
    }

    /// The same, which also shows the argument it is about.
    pub fn fault_about(&self, index: usize, kind: Kind, message: impl fmt::Display) -> Fault {
        let value = self.machine.argument(self.args, index);
        self.fault(kind, message).about(Part::Argument(index), value)
    }

    /// Calls a function of the program's.
    pub fn call(&mut self, function: &Kept, given: &[Value]) -> Answer {
        let function = self.machine.host.kept(function)?;
        let given = given.iter().map(|value| self.machine.take_in(value.clone(), 0));
        let given: Vec<_> = given.collect::<Outcome<_>>()?;
        let answer = self.machine.call(self.args, function, &given)?;
        self.machine.hand_over(answer, 0)
    }

    /// Imports a file of the program, as `import { name } from "path"` does in the folder of the
    /// program, and answers what that gives. The file runs if nothing has imported it before.
    pub fn import(&mut self, path: &str, name: &str) -> Answer {
        let found = self.machine.import_for_host(self.args, path, name)?;
        self.machine.hand_over(found, 0)
    }

    /// Sets a property of an instance that is kept, as `instance.name = value` does outside of
    /// its class: a private or a readonly one can't be set, and one with a type takes only
    /// values of that.
    pub fn set(&mut self, instance: &Kept, name: &str, value: Value) -> Answer<()> {
        let object = self.machine.host.kept(instance)?;
        let value = self.machine.take_in(value, 0)?;
        self.machine.held.push(value);
        let name = self.machine.names.intern(name);
        self.machine.assign_for_host(self.args, object, name, value)
    }

    /// The class of an instance that is kept, and after it each one that it extends, with their
    /// names. There are none for anything else that can be kept.
    pub fn classes_of(&self, instance: &Kept) -> Vec<(String, Value)> {
        let class = match self.machine.host.kept(instance) {
            Ok(value::Value::Instance(instance)) => Some(instance.class),
            _ => None,
        };
        let all = std::iter::successors(class, |class| class.parent);
        all.map(|class| {
            let kept = self.machine.host.keep(value::Value::Class(class));
            (class.body.name.to_string(), Value::Kept(kept))
        })
        .collect()
    }

    /// A promise for the program to wait for, which the host settles later with
    /// [`Interpreter::settle`](crate::Interpreter::settle) or [`Call::settle`].
    pub fn promise(&mut self) -> Kept {
        let (promise, _) = self.machine.new_promise(false);
        self.machine.held.push(promise);
        self.machine.host.keep(promise)
    }

    /// Settles one, and answers false if that was done already.
    pub fn settle(&mut self, promise: &Kept, outcome: Answer) -> Answer<bool> {
        self.machine.settle_kept(promise, outcome)
    }

    /// Does work that takes long on a thread of its own, and answers a promise of what comes
    /// of it. The program goes on meanwhile. `finish` makes a value of what `job` has found
    /// out, once the program waits.
    pub fn work<T: Any + Send>(
        &mut self,
        job: impl FnOnce() -> T + Send + 'static,
        finish: impl FnOnce(T) -> Answer + 'static,
    ) -> Value {
        let promise = self.machine.work(
            move || Box::new(job()),
            move |machine, found| {
                let found = found.downcast().expect("it is what the job made");
                finish(*found).and_then(|value| machine.take_in(value, 0))
            },
        );
        self.machine.held.push(promise);
        Value::Kept(self.machine.host.keep(promise))
    }

    /// The folder of the program.
    pub fn directory(&mut self) -> PathBuf {
        self.machine.files.root().to_owned()
    }
}

fn decimal(number: value::Value) -> f64 {
    match number {
        value::Value::Integer(value) => value as f64,
        value::Value::Decimal(value) => value,
        _ => unreachable!("it is a number"),
    }
}

/// `"a"`, `"a" or "b"`, `"a", "b" or "c"`.
fn listed(names: &[&str]) -> String {
    let quoted: Vec<_> = names.iter().map(|name| format!("{name:?}")).collect();
    match quoted.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        Some((only, _)) => only.clone(),
        None => "another value".into(),
    }
}

/// The candidate closest to a name, if one is close enough to be worth mentioning.
pub fn nearest<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    suggest::nearest(name, candidates)
}
