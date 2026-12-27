//! The instructions the machine runs.
//!
//! A function compiles to a [`Chunk`]. Its variables and working values live in
//! numbered registers, and an instruction names the registers it reads and
//! writes. The format is private: nothing saves or loads it.
//!
//! Between any two instructions a function's whole state is in its registers.
//! Code that takes over at an instruction, or gives up at one, needs nothing
//! else, and that is what will let machine code be added under the interpreter
//! without changing it.

use crate::class::Class;
use crate::class::Site;
use crate::heap::Marker;
use crate::names::Symbol;
use crate::source::{Position, SourceId, Span};
use crate::tree::{BinaryOp, Name, Sort, Type};
use crate::value::{Gc, Kinds, Value};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// The number of a register.
pub(crate) type Reg = u16;

/// The most registers a function can use, which leaves room to count them.
pub(crate) const MAX_REGISTERS: usize = Reg::MAX as usize - 1;

/// Stands where an instruction could name a register and does not.
pub(crate) const NO_REGISTER: Reg = Reg::MAX;

/// An instruction. Where it writes comes first.
///
/// Distances are counted from the instruction after the one that jumps. An
/// instruction whose operands do not fit is followed by a [`Op::Jump`] or an
/// [`Op::Site`] that completes it and is never run by itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Op {
    // Values
    Constant(Reg, u32),
    Integer(Reg, i32),
    Null(Reg),
    Bool(Reg, bool),
    Move(Reg, Reg),
    Function(Reg, u32),
    /// Text from a run of registers, joined.
    Template(Reg, Reg, u16),

    // Variables
    /// Marks a variable as not assigned yet.
    Unset(Reg),
    /// Faults when the name has no value yet.
    GetGlobal(Reg, u32),
    /// Gets the marker when the name has no value yet.
    PeekGlobal(Reg, u32),
    SetGlobal(Reg, u32),
    /// Assigns and takes the jump that follows, if the name has a value already.
    TrySetGlobal(Reg, u32),
    /// Makes a shared variable with nothing assigned to it.
    NewCell(Reg),
    /// Moves a register's value into a shared variable that takes its place.
    Share(Reg),
    /// Gives a shared variable a fresh copy of itself, for the next iteration.
    Renew(Reg),
    GetCell(Reg, Reg),
    /// The shared variable, then the value.
    SetCell(Reg, Reg),
    GetUpvalue(Reg, u16),
    /// The number of the shared variable, then the value.
    SetUpvalue(u16, Reg),
    /// Faults: a name is not defined.
    Undefined(Symbol),
    /// Faults with one of the chunk's own messages.
    Fail(u32),
    /// Faults with an error of the program's own.
    Throw(Reg),
    /// Faults: what was asserted of two values is not so, or is although it should not
    /// be.
    Unmet(Reg, Reg, bool),
    /// Faults: what was asserted is not true, or not false. Then what a method was
    /// called on, if there is one to show.
    Untrue(Reg, Reg),

    // Arithmetic. The forms ending in `K` take the right side from a constant.
    Add(Reg, Reg, Reg),
    Subtract(Reg, Reg, Reg),
    Multiply(Reg, Reg, Reg),
    Divide(Reg, Reg, Reg),
    Remainder(Reg, Reg, Reg),
    AddK(Reg, Reg, u16),
    SubtractK(Reg, Reg, u16),
    MultiplyK(Reg, Reg, u16),
    DivideK(Reg, Reg, u16),
    RemainderK(Reg, Reg, u16),
    Range(Reg, Reg, Reg),
    /// Without its end.
    RangeBelow(Reg, Reg, Reg),
    Negate(Reg, Reg),
    /// Adds or takes away one, in place.
    Step(Reg, bool),

    // Jumps
    Jump(i32),
    JumpTrue(Reg, i32),
    JumpFalse(Reg, i32),
    /// Jumps if the register does not hold the marker.
    JumpSet(Reg, i32),
    JumpNull(Reg, i32),
    JumpNotNull(Reg, i32),
    // Comparisons take the jump that follows when their answer is the one given.
    JumpEqual(Reg, Reg, bool),
    JumpLess(Reg, Reg, bool),
    JumpLessEqual(Reg, Reg, bool),
    JumpGreater(Reg, Reg, bool),
    JumpGreaterEqual(Reg, Reg, bool),
    JumpEqualK(Reg, u16, bool),
    JumpLessK(Reg, u16, bool),
    JumpLessEqualK(Reg, u16, bool),
    JumpGreaterK(Reg, u16, bool),
    JumpGreaterEqualK(Reg, u16, bool),
    /// As `JumpEqual`, for `!=`, which has its own message.
    JumpNotEqual(Reg, Reg, bool),
    /// Takes the jump that follows if a `case` matches. Any two values compare.
    JumpSame(Reg, Reg),
    /// As `JumpEqual`, for `value is Type`.
    JumpIs(Reg, Reg, bool),

    // Collections
    /// From a run of registers.
    List(Reg, Reg, u16),
    /// Adds a run of registers to a list being written out.
    Append(Reg, Reg, u16),
    /// Adds a run of registers to the children of a tag. What is null is left out, the
    /// elements of a list are children by themselves, and several that belong together are
    /// one text or a list of their own.
    Children(Reg, Reg, u16),
    /// Makes a page of one of the chunk's plans and the values from a register on, which
    /// gets it.
    Page(Reg, u32),
    /// Adds the elements of the second list to the first, or what is in the second
    /// map to the first.
    Spread(Reg, Reg),
    Map(Reg),
    /// Map, key, value.
    SetEntry(Reg, Reg, Reg),
    /// Makes a map of so many values, which stand behind the register that gets it. The last
    /// is which of the chunk's records has their names.
    Record(Reg, u16, u16),
    GetIndex(Reg, Reg, Reg),
    /// Object, index, value.
    SetIndex(Reg, Reg, Reg),
    /// Followed by the property.
    GetProperty(Reg, Reg),
    /// Object, value. Followed by the property.
    SetProperty(Reg, Reg),
    /// The same where a `readonly` field gets its value: in what declares it, or as
    /// `this.name = …` in a constructor.
    InitProperty(Reg, Reg),
    /// The start of a run, the list, and how many of its elements to put there.
    Unpack(Reg, Reg, u16),
    /// Checks that a function takes what the tag that calls it has.
    Tag(Reg, u32),
    /// Makes a list of the elements of a list after the first `count`.
    RestOfList(Reg, Reg, u16),
    /// Makes a map of what is in a map, without the `count` keys that are in the registers
    /// after the first.
    RestOfMap(Reg, Reg, u16),
    /// Faults unless the value is a map, for a pattern that expects one.
    ExpectMap(Reg),
    /// Faults unless the value is of one of these kinds. What for is in
    /// [`Chunk::checks`].
    Expect(Reg, Kinds),
    /// The same for one of the chunk's types, which has names of classes in it.
    ExpectType(Reg, u32),
    /// The same if something that the type names is in a register of this call.
    ExpectHere(Reg, u32),
    /// The same for every item of a list.
    ExpectAll(Reg, u32),
    /// `Expect` and then `Return`.
    ReturnKind(Reg, Kinds),
    /// `ExpectType` and then `Return`.
    ReturnType(Reg, u32),

    // Loops over items, which keep their place in three registers
    /// The first of the three, and what to walk.
    Walk(Reg, Reg),
    /// The same for `first .. last`, without making a list of it.
    WalkRange(Reg, Reg, Reg),
    /// The same for `first ..< last`.
    WalkRangeBelow(Reg, Reg, Reg),
    /// The first of the three, then where the value and the key go. Takes the
    /// jump that follows, back into the loop, unless there are no more.
    Next(Reg, Reg, Reg),

    // Calls. What is called is in the first register, its arguments in the ones
    // after, and the answer replaces the first.
    Call(Reg, u16),
    /// The arguments are a list in the next register.
    CallSpread(Reg),
    /// The register holds the object. Followed by the method.
    CallMethod(Reg, u16),
    CallMethodSpread(Reg),
    /// As `CallMethod`, for `super.name()`. The register holds `this`.
    CallSuper(Reg, u16),
    CallSuperSpread(Reg),
    /// Where the instance goes, the class with the arguments after it, and how
    /// many of those there are.
    New(Reg, Reg, u16),
    NewSpread(Reg, Reg),
    Return(Reg),
    ReturnNull,

    // Waiting. See `machine/wait.rs`.
    /// Begins an `async` function by making its promise.
    Begin(Reg),
    /// Begins a function with a `yield`: makes its generator and answers that. The
    /// function goes on from here once somebody wants a value.
    Generate(Reg),
    /// Where the value of a promise goes, and the promise. Anything else is a value
    /// already.
    Await(Reg, Reg),
    /// Ends an `async` function, whose promise gets the value.
    Settle(Reg),
    /// Hands a value to whoever wants the next one.
    Yield(Reg),
    /// Ends a function with a `yield`.
    Over,

    /// Ends a getter or a setter. It was called by an instruction that uses a
    /// property, and that says where the answer goes.
    Answer(Reg),

    // Classes
    /// The first of a run: where the class, trait or interface goes, the class it
    /// extends, then the traits it uses, and the interfaces it implements.
    Class(Reg, u32),
    /// Works out a new class's static fields. The register after it is free.
    SetUp(Reg),
    /// Faults unless there is a class for `super` to mean. The register holds
    /// `this`.
    Super(Reg),
    /// As `GetProperty` and `SetProperty`, for `super.name`.
    GetSuper(Reg, Reg),
    SetSuper(Reg, Reg),

    // Imports. The module goes in the first register, and what is taken from it
    // in the ones after.
    /// Finds the module, running its file if nothing has yet.
    Import(Reg, u32),
    /// Fills in the registers. Always follows `Import`.
    Imported(Reg, u32),

    /// Completes the instruction before it, saying which name it uses.
    Site(u32),
}

const _: () = assert!(size_of::<Op>() == 8);

/// Where a name's value is while a function runs, for suggesting it when
/// another is misspelled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Location {
    Register(Reg),
    Cell(Reg),
    /// Shared by a function around this one.
    Upvalue(u16),
    /// In a function around this one, which may or may not have set it.
    Outside,
}

/// The names one block declares.
#[derive(Debug, Default)]
pub(crate) struct Scope {
    pub outer: Option<u32>,
    /// Each name, where it is, and the first instruction that could see it.
    pub names: Vec<(Symbol, Location, u32)>,
    /// Which of them cannot be assigned to.
    pub constants: Vec<Symbol>,
    /// Which of the chunk's types each of them has, if it has one.
    pub typed: Vec<(Symbol, u32)>,
}

/// A compiled function.
#[derive(Default)]
pub(crate) struct Chunk {
    pub source: Option<SourceId>,
    /// For text that a program runs, where that was: what can be used there can be
    /// used in the text. The nearest comes first.
    pub outside: Rc<[Position]>,
    pub code: Vec<Op>,
    /// What a fault at each instruction points at.
    pub spans: Vec<Span>,
    pub constants: Vec<Value>,
    /// Each use of a property or method.
    pub sites: Vec<Site>,
    pub classes: Vec<ClassPlan>,
    pub imports: Vec<ImportPlan>,
    pub tags: Vec<TagPlan>,
    pub pages: Vec<PagePlan>,
    /// The names in each small map that is written out, all of them different strings that are
    /// there as long as the interpreter.
    pub records: Vec<Box<[Value]>>,
    /// The functions written inside this one.
    pub functions: Vec<Rc<Chunk>>,
    /// What it is called, if it has a name.
    pub name: Option<Symbol>,
    /// The types it names, for its parameters and for what it gives back.
    pub types: Vec<TypePlan>,
    /// Its parameters, for programs that ask about them.
    pub given: Vec<Given>,
    /// Which of them is that of what it gives back.
    pub gives: Option<u32>,
    /// What each instruction that checks a type does that for, in order.
    pub checks: Vec<(u32, Check)>,
    /// How many registers it uses, the function itself being in the first.
    pub registers: usize,
    /// How many parameters it has, not counting `...rest`.
    pub parameters: usize,
    /// How many arguments it has to be given.
    pub required: usize,
    pub rest: bool,
    /// For one that takes its only parameter apart, and for one without any, the names that
    /// it looks for.
    pub takes: Option<Vec<Symbol>>,
    /// Whether it is a method, with `this` in its first register.
    pub is_method: bool,
    /// Whether it is what sets the fields of an instance, which nobody calls.
    pub is_initializer: bool,
    /// Whether it is a file, or some text, and not a function.
    pub is_file: bool,
    pub nature: Nature,
    /// Where the promise or the generator of a call is.
    pub own: Reg,
    /// The calls whose answer nobody looks at, by where they end, in order.
    pub dropped: Vec<u32>,
    /// Where each shared variable comes from when the function is made: a
    /// register of the function around it, or one of that function's own.
    pub shared: Vec<Shared>,
    /// Problems known when compiling that only matter if they are reached.
    pub failures: Vec<&'static str>,
    /// What to do where something fails, the innermost first.
    pub handlers: Vec<Handler>,
    pub scopes: Vec<Scope>,
    /// The scope in force from each instruction on.
    pub scope_starts: Vec<(u32, Option<u32>)>,
    /// The last round of collecting that got here.
    pub round: Cell<u32>,
    /// What is known about running it as machine code.
    pub own_code: crate::machine::code::Own,
}

/// What a call of a function answers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Nature {
    /// What the function gives back.
    #[default]
    Plain,
    /// A promise of it.
    Async,
    /// A generator, for a function with a `yield`.
    Generator,
}

/// What to do if something fails between two instructions.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Handler {
    pub start: u32,
    /// The first instruction it does not cover.
    pub end: u32,
    /// Where to go on.
    pub target: u32,
    /// Where to put the error.
    pub error: Reg,
}

/// What a class, a trait or an interface declares. The functions are among those of
/// the chunk it is in.
pub(crate) struct ClassPlan {
    pub sort: Sort,
    pub name: Name,
    /// All of it.
    pub whole: Span,
    pub parent: Option<Name>,
    pub traits: Vec<Name>,
    pub interfaces: Vec<Name>,
    pub members: Vec<MemberPlan>,
    /// The function that sets the fields, if there are any.
    pub initializer: Option<u32>,
    /// The same for the static ones.
    pub statics: Option<u32>,
    /// One that is never called, and has the types of the fields.
    pub types: Option<u32>,
}

pub(crate) struct MemberPlan {
    pub name: Name,
    pub what: Planned,
    pub private: bool,
    pub is_static: bool,
    pub readonly: bool,
    /// Which of the types it is that the values of a field have to be of.
    pub wanted: Option<u32>,
}

/// What a member is. Methods are numbers of functions.
#[derive(Clone, Copy)]
pub(crate) enum Planned {
    /// A field and its first value, if that is known now.
    Field(Option<Value>),
    /// A case of an enum and its value.
    Case(Value),
    /// A field unless there is one already.
    Assigned,
    Method(u32),
    Get(u32),
    Set(u32),
    /// A method that has to be there. The function only says how it is called.
    Required(u32),
}

impl Planned {
    fn function(self) -> Option<u32> {
        match self {
            Planned::Method(index)
            | Planned::Get(index)
            | Planned::Set(index)
            | Planned::Required(index) => Some(index),
            _ => None,
        }
    }
}

/// A type, as a function or a class names it.
#[derive(Clone)]
pub(crate) struct TypePlan {
    /// The kinds of value that fit, whatever else there is to know about them.
    pub kinds: Kinds,
    pub written: Type,
    /// Those of the names that stand for classes and the like, and where that is found.
    pub classes: Vec<(Symbol, Wanted)>,
    /// What else fits, which takes a look inside of the value.
    pub shapes: Vec<Shape>,
    /// Whether one of the names stands for something in the same call.
    pub is_here: bool,
    /// The source that it is written in, if that is not the function's own.
    pub elsewhere: Option<SourceId>,
    pub met: Met,
}

/// Values that are told by what they are, or by what is in them.
#[derive(Clone)]
pub(crate) enum Shape {
    Exact(Value),
    /// Everything in the list is of a type.
    List(TypePlan),
    Set(TypePlan),
    /// The keys of the map and its values are.
    Map(Box<[TypePlan; 2]>),
    /// The map has these keys. A key that is missing counts as one with null.
    Fields(Vec<Field>),
}

/// A key that a type names.
#[derive(Clone)]
pub(crate) struct Field {
    pub name: Symbol,
    pub key: Value,
    pub wanted: TypePlan,
}

impl Shape {
    /// The kinds that its values are among.
    pub fn kinds(&self) -> Kinds {
        match self {
            Shape::Exact(value) if Kinds::NUMBER.has(Kinds::of(value)) => Kinds::NUMBER,
            Shape::Exact(value) => Kinds::of(value),
            Shape::List(_) => Kinds::LIST,
            Shape::Set(_) => Kinds::SET,
            Shape::Map(_) | Shape::Fields(_) => Kinds::MAP,
        }
    }

    /// The types in it.
    pub fn parts(&self) -> Vec<&TypePlan> {
        match self {
            Shape::Exact(_) => Vec::new(),
            Shape::List(inner) | Shape::Set(inner) => vec![inner],
            Shape::Map(both) => both.iter().collect(),
            Shape::Fields(fields) => fields.iter().map(|field| &field.wanted).collect(),
        }
    }
}

impl TypePlan {
    /// Whether the kind of a value says whether it fits.
    pub fn is_plain(&self) -> bool {
        self.classes.is_empty() && self.shapes.is_empty()
    }

    /// Marks what it remembers, and the values that it was given.
    pub fn trace(&self, marker: &mut Marker) {
        marker.mark_all(&self.met.class.get());
        marker.mark_all(&self.met.known.get());
        for (_, wanted) in &self.classes {
            if let Wanted::Known(value) = wanted {
                marker.value(*value);
            }
        }
        for shape in &self.shapes {
            shape.parts().into_iter().for_each(|part| part.trace(marker));
        }
    }

    /// It with every name in it standing for what it does now.
    pub fn settled(&self, stands_for: &impl Fn(Wanted) -> Value) -> TypePlan {
        let inside = |part: &TypePlan| part.settled(stands_for);
        let shapes = self.shapes.iter().map(|shape| match shape {
            Shape::Exact(value) => Shape::Exact(*value),
            Shape::List(inner) => Shape::List(inside(inner)),
            Shape::Set(inner) => Shape::Set(inside(inner)),
            Shape::Map(both) => Shape::Map(Box::new([inside(&both[0]), inside(&both[1])])),
            Shape::Fields(fields) => {
                let settled = |field: &Field| Field { wanted: inside(&field.wanted), ..*field };
                Shape::Fields(fields.iter().map(settled).collect())
            }
        });
        let settled =
            |(name, wanted): &(Symbol, Wanted)| (*name, Wanted::Known(stands_for(*wanted)));
        TypePlan {
            kinds: self.kinds,
            written: self.written.clone(),
            classes: self.classes.iter().map(settled).collect(),
            shapes: shapes.collect(),
            is_here: false,
            elsewhere: self.elsewhere,
            met: Met::default(),
        }
    }
}

/// The type of a variable as it is written, and in which source.
#[derive(Debug)]
pub(crate) struct WrittenType {
    pub wanted: Type,
    pub source: SourceId,
}

/// What the last instance was that fitted a type.
#[derive(Clone, Default)]
pub(crate) struct Met {
    pub class: Cell<Option<Gc<Class>>>,
    /// What the name that it fitted stood for, and which place that is of a file.
    pub known: Cell<Option<Gc<Class>>>,
    pub place: Cell<u32>,
}

/// Where a function finds what a name in a type stands for.
#[derive(Clone, Copy)]
pub(crate) enum Wanted {
    Global(u32),
    /// Shared by a function around it.
    Upvalue(u16),
    /// In a cell that a register of the same call has.
    Cell(Reg),
    /// Something that needs no import.
    Known(Value),
}

/// What a type is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Subject {
    /// An argument, by its number.
    Argument(u16),
    /// What a parameter is when no argument is given.
    Default(u16),
    /// Any of the arguments that `...rest` gathers.
    Rest(u16),
    /// What the function gives back.
    Answer,
    /// That it gives something back at all.
    End,
    /// What a variable is given.
    Variable,
}

/// A parameter, as a function declares it.
pub(crate) struct Given {
    pub name: Symbol,
    /// Which of the chunk's types it has.
    pub wanted: Option<u32>,
    pub is_optional: bool,
    /// What it is without an argument, unless that has to be worked out. No value
    /// that is written out is ever freed.
    pub default: Option<Value>,
}

/// A check of a type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Check {
    pub subject: Subject,
    /// The name of a parameter.
    pub name: Symbol,
    /// Which of the chunk's types it is.
    pub plan: u32,
}

/// What is written in a tag.
pub(crate) struct TagPlan {
    /// What it calls.
    pub span: Span,
    /// The names of its attributes, and `children` if anything is in it.
    pub names: Vec<(Symbol, Span)>,
    /// The last function that was found to take all of them.
    pub known: RefCell<Weak<Chunk>>,
}

/// A piece of a page: elements of HTML with what is in them.
pub(crate) struct PagePlan {
    pub pieces: Vec<Piece>,
    /// What comes after the last of them.
    pub after: Box<str>,
    /// About how long it will be.
    pub size: usize,
}

/// A value in a page, and the text before it.
pub(crate) struct Piece {
    pub before: Box<str>,
    pub put: Put,
    /// Where the value is, counted from the first.
    pub value: Reg,
    /// The element that it is in.
    pub of: Symbol,
    pub span: Span,
}

/// How a value is put into a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Put {
    /// As text between tags. If it is alone on its line, the items of a list are as well.
    Child {
        is_alone: bool,
    },
    /// As an attribute, or not at all.
    Attribute(Symbol),
    /// All attributes of an element, in a map.
    Attributes,
    /// What the same map has as `children`.
    Children,
    /// As JavaScript would write it.
    Script,
    ScriptInAttribute,
    Style,
}

/// What an import asks for.
pub(crate) struct ImportPlan {
    pub path: Symbol,
    /// Whether the module itself is given a name.
    pub whole: bool,
    /// What is taken out of it.
    pub names: Vec<Symbol>,
    /// Whether that was written `*`.
    pub everything: bool,
}

/// Where a function finds a variable it shares.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Shared {
    Register(Reg),
    Upvalue(u16),
}

impl Chunk {
    /// What the instruction at a place checks a type for.
    pub fn check_at(&self, at: u32) -> Option<Check> {
        let found = self.checks.binary_search_by_key(&at, |check| check.0).ok()?;
        Some(self.checks[found].1)
    }

    /// Checks everything the machine takes for granted: that every register,
    /// constant and name is there, that jumps land on instructions, and that
    /// the code cannot run off its end. `globals` is how many names the file has.
    pub fn verify(&self, globals: usize) -> Result<(), String> {
        let wrong = |at: usize, what: &str| Err(format!("instruction {at}: {what}"));
        if self.spans.len() != self.code.len() {
            return Err("spans and instructions do not match".into());
        }
        if self.registers > MAX_REGISTERS
            || self.registers < 1 + self.parameters + usize::from(self.rest)
            || self.required > self.parameters
        {
            return Err("the registers do not add up".into());
        }
        let mut follows = false;
        for (at, op) in self.code.iter().enumerate() {
            let completed = std::mem::replace(&mut follows, false);
            if matches!(op, Op::Site(_)) && !completed {
                return wrong(at, "a site completes nothing");
            }
            let needs = match op {
                Op::Begin(own) if *own == self.own => Nature::Async,
                Op::Settle(_) => Nature::Async,
                Op::Generate(own) if *own == self.own => Nature::Generator,
                Op::Yield(_) | Op::Over => Nature::Generator,
                Op::Begin(_) | Op::Generate(_) => return wrong(at, "it is made somewhere else"),
                _ => self.nature,
            };
            if needs != self.nature || self.own as usize >= self.registers {
                return wrong(at, "this is another kind of function");
            }
            let operands = op.operands();
            for (first, count) in operands.registers {
                if first as usize + count as usize > self.registers {
                    return wrong(at, "no such register");
                }
            }
            if operands.constant.is_some_and(|index| index as usize >= self.constants.len()) {
                return wrong(at, "no such constant");
            }
            if operands.global.is_some_and(|index| index as usize >= globals) {
                return wrong(at, "no such name");
            }
            if operands.upvalue.is_some_and(|index| index as usize >= self.shared.len()) {
                return wrong(at, "no such shared variable");
            }
            if let Some(distance) = operands.jump {
                let target = at as i64 + 1 + i64::from(distance);
                if !(0..self.code.len() as i64).contains(&target) {
                    return wrong(at, "a jump leaves the function");
                }
                let completes = target > 0
                    && matches!(
                        self.code[target as usize - 1].operands().next,
                        Follow::Jump | Follow::Site
                    );
                if completes {
                    return wrong(at, "a jump lands inside an instruction");
                }
            }
            match *op {
                Op::Function(_, index) if index as usize >= self.functions.len() => {
                    return wrong(at, "no such function");
                }
                Op::Site(index) if index as usize >= self.sites.len() => {
                    return wrong(at, "no such site");
                }
                Op::Class(first, index) => {
                    let Some(plan) = self.classes.get(index as usize) else {
                        return wrong(at, "no such class");
                    };
                    let run = 2 + plan.traits.len() + plan.interfaces.len();
                    if first as usize + run > self.registers {
                        return wrong(at, "no such register");
                    }
                    let methods = plan.members.iter().filter_map(|member| member.what.function());
                    let mut functions =
                        methods.chain(plan.initializer).chain(plan.statics).chain(plan.types);
                    if functions.any(|index| index as usize >= self.functions.len()) {
                        return wrong(at, "no such function");
                    }
                }
                Op::Import(first, index) | Op::Imported(first, index) => {
                    let Some(plan) = self.imports.get(index as usize) else {
                        return wrong(at, "no such import");
                    };
                    if first as usize + 1 + plan.names.len() > self.registers {
                        return wrong(at, "no such register");
                    }
                }
                Op::Fail(index) if index as usize >= self.failures.len() => {
                    return wrong(at, "no such failure");
                }
                Op::ExpectType(_, index)
                | Op::ExpectHere(_, index)
                | Op::ExpectAll(_, index)
                | Op::ReturnType(_, index)
                    if index as usize >= self.types.len() =>
                {
                    return wrong(at, "no such type");
                }
                Op::Expect(..)
                | Op::ExpectType(..)
                | Op::ExpectHere(..)
                | Op::ExpectAll(..)
                | Op::ReturnKind(..)
                | Op::ReturnType(..)
                    if self.check_at(at as u32).is_none() =>
                {
                    return wrong(at, "nobody knows what it checks");
                }
                _ => {}
            }
            let next = self.code.get(at + 1);
            let fine = match operands.next {
                Follow::Anything => next.is_some(),
                Follow::Nothing => true,
                Follow::Jump => matches!(next, Some(Op::Jump(_))),
                Follow::Site => matches!(next, Some(Op::Site(_))),
            };
            if !fine {
                return wrong(at, "what has to follow does not");
            }
            follows = operands.next == Follow::Site;
        }
        if self.code.is_empty() {
            return Err("there is no code".into());
        }
        for handler in &self.handlers {
            let target = handler.target as usize;
            let completes = target > 0
                && self
                    .code
                    .get(target - 1)
                    .is_some_and(|op| matches!(op.operands().next, Follow::Jump | Follow::Site));
            if target >= self.code.len()
                || completes
                || handler.end as usize > self.code.len()
                || handler.error as usize >= self.registers
            {
                return Err("a handler is not sound".into());
            }
        }
        for function in &self.functions {
            for shared in &function.shared {
                let fine = match *shared {
                    Shared::Register(register) => (register as usize) < self.registers,
                    Shared::Upvalue(index) => (index as usize) < self.shared.len(),
                };
                if !fine {
                    return Err("a function shares a variable that is not there".into());
                }
            }
        }
        Ok(())
    }
}

/// What may come after an instruction.
#[derive(Clone, Copy, PartialEq)]
enum Follow {
    Anything,
    /// It never carries on to the next one.
    Nothing,
    Jump,
    Site,
}

/// What an instruction refers to, for checking it.
struct Operands {
    /// Runs of registers.
    registers: [(Reg, u16); 3],
    constant: Option<u32>,
    global: Option<u32>,
    upvalue: Option<u16>,
    jump: Option<i32>,
    next: Follow,
}

impl Op {
    fn operands(&self) -> Operands {
        let mut operands = Operands {
            registers: [(0, 1); 3],
            constant: None,
            global: None,
            upvalue: None,
            jump: None,
            next: Follow::Anything,
        };
        let registers = &mut operands.registers;
        match *self {
            Op::Null(a)
            | Op::Bool(a, _)
            | Op::Integer(a, _)
            | Op::Unset(a)
            | Op::NewCell(a)
            | Op::Share(a)
            | Op::Renew(a)
            | Op::Step(a, _)
            | Op::Map(a)
            | Op::ExpectMap(a)
            | Op::Expect(a, _)
            | Op::ExpectType(a, _)
            | Op::ExpectHere(a, _)
            | Op::ExpectAll(a, _)
            | Op::Begin(a)
            | Op::Generate(a)
            | Op::Yield(a)
            | Op::Page(a, _)
            | Op::Function(a, _) => registers[0].0 = a,
            Op::Constant(a, index) => {
                registers[0].0 = a;
                operands.constant = Some(index);
            }
            Op::GetGlobal(a, index) | Op::PeekGlobal(a, index) | Op::SetGlobal(a, index) => {
                registers[0].0 = a;
                operands.global = Some(index);
            }
            Op::TrySetGlobal(a, index) => {
                registers[0].0 = a;
                operands.global = Some(index);
                operands.next = Follow::Jump;
            }
            Op::GetUpvalue(a, index) | Op::SetUpvalue(index, a) => {
                registers[0].0 = a;
                operands.upvalue = Some(index);
            }
            Op::Move(a, b)
            | Op::Await(a, b)
            | Op::GetCell(a, b)
            | Op::SetCell(a, b)
            | Op::Negate(a, b)
            | Op::Spread(a, b) => {
                registers[0].0 = a;
                registers[1].0 = b;
            }
            Op::Add(a, b, c)
            | Op::Subtract(a, b, c)
            | Op::Multiply(a, b, c)
            | Op::Divide(a, b, c)
            | Op::Remainder(a, b, c)
            | Op::Range(a, b, c)
            | Op::RangeBelow(a, b, c)
            | Op::SetEntry(a, b, c)
            | Op::GetIndex(a, b, c)
            | Op::SetIndex(a, b, c) => {
                registers[0].0 = a;
                registers[1].0 = b;
                registers[2].0 = c;
            }
            Op::AddK(a, b, index)
            | Op::SubtractK(a, b, index)
            | Op::MultiplyK(a, b, index)
            | Op::DivideK(a, b, index)
            | Op::RemainderK(a, b, index) => {
                registers[0].0 = a;
                registers[1].0 = b;
                operands.constant = Some(index.into());
            }
            Op::JumpEqualK(a, index, _)
            | Op::JumpLessK(a, index, _)
            | Op::JumpLessEqualK(a, index, _)
            | Op::JumpGreaterK(a, index, _)
            | Op::JumpGreaterEqualK(a, index, _) => {
                registers[0].0 = a;
                operands.constant = Some(index.into());
                operands.next = Follow::Jump;
            }
            Op::JumpEqual(a, b, _)
            | Op::JumpNotEqual(a, b, _)
            | Op::JumpLess(a, b, _)
            | Op::JumpLessEqual(a, b, _)
            | Op::JumpGreater(a, b, _)
            | Op::JumpGreaterEqual(a, b, _)
            | Op::JumpIs(a, b, _)
            | Op::JumpSame(a, b) => {
                registers[0].0 = a;
                registers[1].0 = b;
                operands.next = Follow::Jump;
            }
            Op::Jump(distance) => {
                operands.jump = Some(distance);
                operands.next = Follow::Nothing;
            }
            Op::JumpTrue(a, distance)
            | Op::JumpFalse(a, distance)
            | Op::JumpSet(a, distance)
            | Op::JumpNull(a, distance)
            | Op::JumpNotNull(a, distance) => {
                registers[0].0 = a;
                operands.jump = Some(distance);
            }
            Op::Template(a, first, count)
            | Op::List(a, first, count)
            | Op::Append(a, first, count)
            | Op::Children(a, first, count) => {
                registers[0].0 = a;
                registers[1] = (first, count);
            }
            Op::Tag(a, _) => registers[0].0 = a,
            Op::RestOfList(a, b, _) => {
                registers[0].0 = a;
                registers[1].0 = b;
            }
            Op::RestOfMap(a, b, count) => {
                registers[0] = (a, count + 1);
                registers[1].0 = b;
            }
            Op::Record(first, count, _) => registers[0] = (first, count.saturating_add(1)),
            Op::Unpack(first, list, count) => {
                registers[0] = (first, count);
                registers[1].0 = list;
            }
            Op::GetProperty(a, b)
            | Op::SetProperty(a, b)
            | Op::InitProperty(a, b)
            | Op::GetSuper(a, b)
            | Op::SetSuper(a, b) => {
                registers[0].0 = a;
                registers[1].0 = b;
                operands.next = Follow::Site;
            }
            Op::Walk(first, items) => {
                registers[0] = (first, 3);
                registers[1].0 = items;
            }
            Op::WalkRange(first, a, b) | Op::WalkRangeBelow(first, a, b) => {
                registers[0] = (first, 3);
                registers[1].0 = a;
                registers[2].0 = b;
            }
            Op::Next(first, value, key) => {
                registers[0] = (first, 3);
                registers[1].0 = value;
                if key != NO_REGISTER {
                    registers[2].0 = key;
                }
                operands.next = Follow::Jump;
            }
            // One register more than the arguments, for what is called.
            Op::Call(first, count) => registers[0] = (first, count.saturating_add(1)),
            Op::CallSpread(first) => registers[0] = (first, 2),
            Op::CallMethod(first, count) | Op::CallSuper(first, count) => {
                registers[0] = (first, count.saturating_add(1));
                operands.next = Follow::Site;
            }
            Op::CallMethodSpread(first) | Op::CallSuperSpread(first) => {
                registers[0] = (first, 2);
                operands.next = Follow::Site;
            }
            Op::New(a, first, count) => {
                registers[0].0 = a;
                registers[1] = (first, count.saturating_add(1));
            }
            Op::NewSpread(a, first) => {
                registers[0].0 = a;
                registers[1] = (first, 2);
            }
            Op::SetUp(first) => registers[0] = (first, 2),
            // The rest is checked with what they refer to.
            Op::Class(a, _) | Op::Super(a) | Op::Import(a, _) | Op::Imported(a, _) => {
                registers[0].0 = a
            }
            Op::Return(a)
            | Op::ReturnKind(a, _)
            | Op::ReturnType(a, _)
            | Op::Answer(a)
            | Op::Settle(a)
            | Op::Throw(a) => {
                registers[0].0 = a;
                operands.next = Follow::Nothing;
            }
            Op::Unmet(a, b, _) => {
                registers[0].0 = a;
                registers[1].0 = b;
                operands.next = Follow::Nothing;
            }
            Op::Untrue(a, b) => {
                registers[0].0 = a;
                if b != NO_REGISTER {
                    registers[1].0 = b;
                }
                operands.next = Follow::Nothing;
            }
            Op::ReturnNull | Op::Over | Op::Undefined(_) | Op::Fail(_) => {
                operands.next = Follow::Nothing;
            }
            Op::Site(_) => {}
        }
        operands
    }

    /// The comparison that takes its jump when an operator's answer is `wanted`.
    pub fn compare(operator: BinaryOp, left: Reg, right: Reg, wanted: bool) -> Option<Op> {
        Some(match operator {
            BinaryOp::Equal => Op::JumpEqual(left, right, wanted),
            BinaryOp::NotEqual => Op::JumpNotEqual(left, right, wanted),
            BinaryOp::Less => Op::JumpLess(left, right, wanted),
            BinaryOp::LessEqual => Op::JumpLessEqual(left, right, wanted),
            BinaryOp::Greater => Op::JumpGreater(left, right, wanted),
            BinaryOp::GreaterEqual => Op::JumpGreaterEqual(left, right, wanted),
            BinaryOp::Is => Op::JumpIs(left, right, wanted),
            _ => return None,
        })
    }

    /// The same against a constant number, where there is such a form.
    pub fn compare_constant(operator: BinaryOp, left: Reg, index: u16, wanted: bool) -> Option<Op> {
        Some(match operator {
            BinaryOp::Equal => Op::JumpEqualK(left, index, wanted),
            BinaryOp::Less => Op::JumpLessK(left, index, wanted),
            BinaryOp::LessEqual => Op::JumpLessEqualK(left, index, wanted),
            BinaryOp::Greater => Op::JumpGreaterK(left, index, wanted),
            BinaryOp::GreaterEqual => Op::JumpGreaterEqualK(left, index, wanted),
            _ => return None,
        })
    }

    pub fn arithmetic(operator: BinaryOp, to: Reg, left: Reg, right: Reg) -> Option<Op> {
        Some(match operator {
            BinaryOp::Add => Op::Add(to, left, right),
            BinaryOp::Subtract => Op::Subtract(to, left, right),
            BinaryOp::Multiply => Op::Multiply(to, left, right),
            BinaryOp::Divide => Op::Divide(to, left, right),
            BinaryOp::Remainder => Op::Remainder(to, left, right),
            BinaryOp::Range => Op::Range(to, left, right),
            BinaryOp::RangeBelow => Op::RangeBelow(to, left, right),
            _ => return None,
        })
    }

    pub fn arithmetic_constant(operator: BinaryOp, to: Reg, left: Reg, index: u16) -> Option<Op> {
        Some(match operator {
            BinaryOp::Add => Op::AddK(to, left, index),
            BinaryOp::Subtract => Op::SubtractK(to, left, index),
            BinaryOp::Multiply => Op::MultiplyK(to, left, index),
            BinaryOp::Divide => Op::DivideK(to, left, index),
            BinaryOp::Remainder => Op::RemainderK(to, left, index),
            _ => return None,
        })
    }

    /// Fills in how far a jump goes, once that is known.
    pub fn aim(&mut self, distance: i32) {
        match self {
            Op::Jump(to)
            | Op::JumpTrue(_, to)
            | Op::JumpFalse(_, to)
            | Op::JumpSet(_, to)
            | Op::JumpNull(_, to)
            | Op::JumpNotNull(_, to) => {
                *to = distance;
            }
            _ => unreachable!("only jumps are aimed"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(code: Vec<Op>) -> Chunk {
        Chunk {
            spans: vec![Span::default(); code.len()],
            code,
            registers: 4,
            sites: vec![Site::default()],
            ..Chunk::default()
        }
    }

    #[test]
    fn sound_code_is_accepted() {
        let code = vec![
            Op::Integer(1, 5),
            Op::JumpLess(1, 2, true),
            Op::Jump(1),
            Op::ReturnNull,
            Op::CallMethod(1, 2),
            Op::Site(0),
            Op::Jump(-7),
        ];
        assert_eq!(chunk(code).verify(0), Ok(()));
    }

    #[test]
    fn unsound_handlers_are_refused() {
        for (target, error, is_sound) in
            [(1, 3, true), (3, 3, true), (4, 3, false), (1, 4, false), (2, 3, false)]
        {
            let site = Op::Site(0);
            let code = vec![Op::Null(0), Op::GetProperty(0, 1), site, Op::ReturnNull];
            let mut chunk = chunk(code);
            chunk.handlers = vec![Handler { start: 0, end: 1, target, error }];
            assert_eq!(chunk.verify(0).is_ok(), is_sound, "to {target} with {error}");
        }
    }

    #[test]
    fn unsound_code_is_refused() {
        let site = Op::Site(0);
        for (what, code) in [
            ("no code", vec![]),
            ("a register too many", vec![Op::Null(4), Op::ReturnNull]),
            ("a run that is too long", vec![Op::Call(2, 2), Op::ReturnNull]),
            ("a missing constant", vec![Op::Constant(0, 0), Op::ReturnNull]),
            ("a missing global", vec![Op::GetGlobal(0, 0), Op::ReturnNull]),
            ("a missing function", vec![Op::Function(0, 0), Op::ReturnNull]),
            ("a missing shared variable", vec![Op::GetUpvalue(0, 0), Op::ReturnNull]),
            ("running off the end", vec![Op::Null(0)]),
            ("a comparison without a jump", vec![Op::JumpLess(0, 1, true), Op::ReturnNull]),
            ("a site for nothing", vec![site, Op::ReturnNull]),
            ("a missing site", vec![Op::GetProperty(0, 1), Op::Site(1), Op::ReturnNull]),
            ("a missing class", vec![Op::Class(0, 0), Op::ReturnNull]),
            ("a missing import", vec![Op::Import(0, 0), Op::ReturnNull]),
            ("a jump before the start", vec![Op::Jump(-2)]),
            ("a jump past the end", vec![Op::Jump(0)]),
            ("a jump onto a site", vec![Op::Jump(1), Op::GetProperty(0, 1), site, Op::ReturnNull]),
            (
                "a jump onto the jump of a comparison",
                vec![Op::Jump(1), Op::JumpLess(0, 1, true), Op::Jump(0), Op::ReturnNull],
            ),
        ] {
            assert!(chunk(code).verify(0).is_err(), "{what} was accepted");
        }
    }
}
