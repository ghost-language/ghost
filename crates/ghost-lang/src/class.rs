//! Classes, traits and interfaces, and what their members are.
//!
//! Every instance of a class has the same fields in the same places for as long as
//! it lives. Code that uses a member remembers the last class it met and what it
//! found there, in a [`Site`], so that the next instance needs no looking up. Who
//! may use a member is settled when it is looked up, and depends only on where the
//! code is, so what is remembered can be used without asking again.

use crate::bytecode::TypePlan;
use crate::heap::{Marker, Trace};
use crate::names::{Symbol, Symbols};
use crate::source::{Position, Span};
use crate::tree::Sort;
use crate::value::{Function, Gc, Kinds, Module, Native, Str, Value};
use std::cell::Cell;
use std::rc::Rc;

/// What is written between the braces of a class, a trait or an interface.
pub(crate) struct Body {
    pub sort: Sort,
    pub name: Rc<str>,
    /// All of the declaration. The code in there can use what is private.
    pub at: Option<Position>,
    /// Where it was before the program was changed while it ran. Code from then may
    /// still be there.
    pub was: Vec<Position>,
    pub members: Vec<Declared>,
    /// The interfaces it implements, or that an interface extends.
    pub interfaces: Vec<Gc<Body>>,
    /// Sets the fields of a new instance.
    pub initializer: Option<Gc<Function>>,
    /// Sets the static fields.
    pub statics: Option<Gc<Function>>,
    /// Has the types of the fields, and is never called.
    pub types: Option<Gc<Function>>,
}

/// A member as a body declares it.
pub(crate) struct Declared {
    pub name: Symbol,
    pub span: Span,
    pub what: What,
    pub private: bool,
    pub is_static: bool,
    pub readonly: bool,
    /// Which of the types it is that the values of a field have to be of.
    pub wanted: Option<u32>,
}

#[derive(Clone, Copy)]
pub(crate) enum What {
    /// A field and its first value, if that is known beforehand.
    Field(Option<Value>),
    /// A case of an enum and its value.
    Case(Value),
    /// A field that the constructor assigns to, unless there is one already.
    Assigned,
    Method(Gc<Function>),
    Get(Gc<Function>),
    Set(Gc<Function>),
    /// A method that has to be there. The function only says how it is called.
    Required(Gc<Function>),
}

impl What {
    pub fn function(&self) -> Option<Gc<Function>> {
        match *self {
            What::Method(function) | What::Get(function) | What::Set(function) => Some(function),
            _ => None,
        }
    }

    /// What messages call it.
    pub fn sort(&self) -> &'static str {
        match self {
            What::Field(_) | What::Assigned => "field",
            What::Case(_) => "case",
            What::Method(_) | What::Required(_) => "method",
            What::Get(_) => "getter",
            What::Set(_) => "setter",
        }
    }
}

impl Body {
    /// Where it declares a member.
    pub fn declares(&self, name: Symbol) -> Option<Position> {
        let found = self.members.iter().find(|member| member.name == name)?;
        self.at.map(|at| Position { span: found.span, ..at })
    }
}

impl Trace for Body {
    fn trace(&self, _: usize, marker: &mut Marker) -> Option<usize> {
        for member in &self.members {
            marker.mark_all(&member.what.function());
            if let What::Required(function) = member.what {
                marker.mark(function);
            }
            if let What::Field(Some(value)) | What::Case(value) = member.what {
                marker.value(value);
            }
        }
        marker.mark_all(&self.interfaces);
        marker.mark_all(&self.initializer);
        marker.mark_all(&self.statics);
        marker.mark_all(&self.types);
        None
    }
}

/// Who declared a member, and whether only the code there can use it.
#[derive(Clone, Copy)]
pub(crate) struct By {
    pub body: Gc<Body>,
    pub private: bool,
}

/// The type of a field, in the function that has the types of a class.
#[derive(Clone, Copy)]
pub(crate) struct Typed {
    pub types: Gc<Function>,
    pub plan: u32,
}

impl Typed {
    pub fn plan(&self) -> &TypePlan {
        &self.types.chunk.types[self.plan as usize]
    }
}

/// A member as an instance has it, or a class if it is static.
#[derive(Clone, Copy)]
pub(crate) enum Member {
    /// Where each instance has it.
    Field {
        place: u32,
        readonly: bool,
        by: By,
        wanted: Option<Typed>,
    },
    /// A static field. A class that inherits it has the same one.
    Static {
        cell: Gc<Cell<Value>>,
        readonly: bool,
        by: By,
        wanted: Option<Typed>,
    },
    Method {
        function: Gc<Function>,
        by: By,
    },
    Accessor {
        get: Option<(Gc<Function>, By)>,
        set: Option<(Gc<Function>, By)>,
    },
}

impl Member {
    /// Who declared it. Each half of a getter and setter has its own.
    pub fn by(&self) -> By {
        match *self {
            Member::Field { by, .. } | Member::Static { by, .. } | Member::Method { by, .. } => by,
            Member::Accessor { get, set } => get.or(set).expect("one of them is there").1,
        }
    }

    pub fn sort(&self) -> &'static str {
        match self {
            Member::Field { .. } | Member::Static { .. } => "field",
            Member::Method { .. } => "method",
            Member::Accessor { get: Some(_), .. } => "getter",
            Member::Accessor { .. } => "setter",
        }
    }

    fn trace(&self, marker: &mut Marker) {
        match self {
            Member::Field { by, wanted, .. } => {
                marker.mark(by.body);
                marker.mark_all(wanted.iter().map(|wanted| &wanted.types));
            }
            Member::Static { cell, by, wanted, .. } => {
                marker.mark(*cell);
                marker.mark_all(wanted.iter().map(|wanted| &wanted.types));
                marker.mark(by.body);
            }
            Member::Method { function, by } => {
                marker.mark(*function);
                marker.mark(by.body);
            }
            Member::Accessor { get, set } => {
                for (function, by) in get.iter().chain(set) {
                    marker.mark(*function);
                    marker.mark(by.body);
                }
            }
        }
    }
}

/// A method that a class has to have because something it is built on says so.
#[derive(Clone, Copy)]
pub(crate) struct Promise {
    pub name: Symbol,
    /// How it is called. This one is never run.
    pub function: Gc<Function>,
    pub by: Gc<Body>,
}

/// A class.
pub(crate) struct Class {
    pub body: Gc<Body>,
    pub parent: Option<Gc<Class>>,
    /// What its instances have, inherited or not.
    pub members: Symbols<Member>,
    /// What it has itself.
    pub statics: Symbols<Member>,
    pub constructor: Option<Gc<Function>>,
    /// Whether not everyone can make an instance of it: it is abstract, or its
    /// constructor is private.
    pub is_guarded: bool,
    /// The fields of a new instance. One that is worked out for each instance
    /// starts as null.
    pub template: Vec<Value>,
    /// What works those out, in the order they run.
    pub initializers: Vec<Gc<Function>>,
    pub promises: Vec<Promise>,
    /// Everything that its instances are, for `is`.
    pub kinds: Vec<Gc<Body>>,
}

/// Where a case of an enum has its name and its value.
pub(crate) const CASE_NAME: u32 = 0;
pub(crate) const CASE_VALUE: u32 = 1;

impl Class {
    /// The members of its instances, or its own.
    pub fn table(&self, is_static: bool) -> &Symbols<Member> {
        if is_static { &self.statics } else { &self.members }
    }

    pub fn is_enum(&self) -> bool {
        self.body.sort == Sort::Enum
    }

    /// The names of the cases of an enum, in order.
    pub fn cases(&self) -> impl Iterator<Item = Symbol> {
        let is_case = |member: &&Declared| matches!(member.what, What::Case(_));
        self.body.members.iter().filter(is_case).map(|member| member.name)
    }
}

impl Trace for Class {
    fn trace(&self, _: usize, marker: &mut Marker) -> Option<usize> {
        marker.mark(self.body);
        marker.mark_all(&self.parent);
        self.members.values().chain(self.statics.values()).for_each(|member| member.trace(marker));
        marker.mark_all(&self.constructor);
        marker.values(&self.template);
        marker.mark_all(&self.initializers);
        marker.mark_all(self.promises.iter().map(|promise| &promise.by));
        marker.mark_all(self.promises.iter().map(|promise| &promise.function));
        marker.mark_all(&self.kinds);
        None
    }
}

/// A member of a class itself that a place in a program found.
#[derive(Clone, Copy)]
pub(crate) enum Static {
    Field(Gc<Cell<Value>>),
    Method(Gc<Function>),
}

/// A place in a program that uses a property or method by name, and what it
/// found the last time.
///
/// What is remembered depends on the instruction, and is only ever what the code
/// there may use in that way.
#[derive(Default)]
pub(crate) struct Site {
    pub name: Symbol,
    /// Where a field is.
    place: Cell<u32>,
    /// The class of the last instance that had such a field or method.
    class: Cell<Option<Gc<Class>>>,
    method: Cell<Option<Gc<Function>>>,
    accessor: Cell<Option<(Gc<Class>, Gc<Function>)>>,
    on_class: Cell<Option<(Gc<Class>, Static)>>,
    native: Cell<Option<(Gc<Module>, Gc<Native>)>>,
    entry: Cell<Option<(Gc<Str>, usize)>>,
    /// Where a field is that has a type. Then `class` is not that of its instance.
    typed: Cell<Option<Gc<Class>>>,
    typed_place: Cell<u32>,
    kinds: Cell<Kinds>,
    wanted: Cell<Option<Typed>>,
}

impl Site {
    pub fn new(name: Symbol) -> Site {
        Site { name, ..Site::default() }
    }

    /// Forgets what was found, which is not so any more.
    pub fn forget(&self) {
        self.class.set(None);
        self.method.set(None);
        self.accessor.set(None);
        self.on_class.set(None);
        self.typed.set(None);
        self.wanted.set(None);
    }

    /// Marks what is remembered. Another object could be where one of these was
    /// if it were freed, and it would be taken for the one that is remembered.
    /// The strings, modules and functions in Rust are permanent.
    pub fn trace(&self, marker: &mut Marker) {
        marker.mark_all(&self.class.get());
        marker.mark_all(&self.method.get());
        marker.mark_all(&self.typed.get());
        marker.mark_all(self.wanted.get().iter().map(|wanted| &wanted.types));
        if let Some((class, function)) = self.accessor.get() {
            marker.mark(class);
            marker.mark(function);
        }
        if let Some((class, found)) = self.on_class.get() {
            marker.mark(class);
            match found {
                Static::Field(cell) => marker.mark(cell),
                Static::Method(function) => marker.mark(function),
            }
        }
    }

    /// Where the field is in an instance of a class, if that is known.
    #[inline(always)]
    pub fn place(&self, class: Gc<Class>) -> Option<u32> {
        (self.class.get() == Some(class)).then(|| self.place.get())
    }

    /// Where a field with a type is, and which kinds of value are sure to fit.
    #[inline(always)]
    pub fn typed_place(&self, class: Gc<Class>) -> Option<(u32, Kinds)> {
        (self.typed.get() == Some(class)).then(|| (self.typed_place.get(), self.kinds.get()))
    }

    #[inline(always)]
    pub fn is_typed(&self, class: Gc<Class>) -> bool {
        self.typed.get() == Some(class)
    }

    /// Where it is, with its type.
    #[inline(always)]
    pub fn typed(&self, class: Gc<Class>) -> Option<(u32, Typed)> {
        let wanted = self.wanted.get().filter(|_| self.typed.get() == Some(class));
        wanted.map(|wanted| (self.typed_place.get(), wanted))
    }

    pub fn found_typed(&self, class: Gc<Class>, place: u32, wanted: Typed) {
        self.typed.set(Some(class));
        self.typed_place.set(place);
        self.kinds.set(wanted.plan().kinds);
        self.wanted.set(Some(wanted));
    }

    /// The method that an instance of a class has, if that is known.
    #[inline(always)]
    pub fn method(&self, class: Gc<Class>) -> Option<Gc<Function>> {
        if self.class.get() == Some(class) { self.method.get() } else { None }
    }

    /// The getter or setter that an instance of a class has, if that is known.
    #[inline(always)]
    pub fn accessor(&self, class: Gc<Class>) -> Option<Gc<Function>> {
        self.accessor.get().filter(|known| known.0 == class).map(|known| known.1)
    }

    /// What a class itself has, if that is known.
    #[inline(always)]
    pub fn on_class(&self, class: Gc<Class>) -> Option<Static> {
        self.on_class.get().filter(|known| known.0 == class).map(|known| known.1)
    }

    /// The function that a module written in Rust has, if that is known.
    #[inline(always)]
    pub fn native(&self, module: Gc<Module>) -> Option<Gc<Native>> {
        self.native.get().filter(|known| known.0 == module).map(|known| known.1)
    }

    pub fn found_native(&self, module: Gc<Module>, native: Gc<Native>) {
        self.native.set(Some((module, native)));
    }

    /// The name as the key of a map, and where it was in the last one. Maps
    /// written the same way have it in the same place.
    #[inline(always)]
    pub fn entry(&self) -> Option<(Gc<Str>, usize)> {
        self.entry.get()
    }

    pub fn found_entry(&self, name: Gc<Str>, place: usize) {
        self.entry.set(Some((name, place)));
    }

    pub fn found_field(&self, class: Gc<Class>, place: u32) {
        self.class.set(Some(class));
        self.place.set(place);
    }

    pub fn found_method(&self, class: Gc<Class>, method: Gc<Function>) {
        self.class.set(Some(class));
        self.method.set(Some(method));
    }

    pub fn found_accessor(&self, class: Gc<Class>, function: Gc<Function>) {
        self.accessor.set(Some((class, function)));
    }

    pub fn found_on_class(&self, class: Gc<Class>, found: Static) {
        self.on_class.set(Some((class, found)));
    }
}
