//! What a program can use without writing it: modules, `type()`, and the methods of values.
//!
//! A function here may allocate as it likes, but one that calls back into the
//! program has to keep what it is still using with [`Machine::hold`].

pub(crate) mod arguments;
mod base64;
pub(crate) mod bytes;
mod console;
mod csv;
mod date;
pub(crate) mod error;
mod file;
mod ghost;
mod hex;
mod html;
#[cfg(feature = "http")]
pub(crate) mod http;
pub(crate) mod json;
mod list;
mod map;
pub(crate) mod math;
pub(crate) mod matrix;
mod number;
pub(crate) mod options;
mod os;
mod path;
pub(crate) mod pattern;
pub(crate) mod process;
pub(crate) mod promise;
pub(crate) mod random;
mod reflect;
mod set;
pub(crate) mod string;
pub(crate) mod terminal;
pub(crate) mod test;
pub(crate) mod timer;
mod toml;
mod url;

pub(crate) use arguments::Args;
pub(crate) use pattern::Patterns;

use crate::date::Duration;
use crate::fault::{Fault, Kind};
use crate::host::{HostClass, Own};
use crate::machine::Machine;
use crate::names::{Names, Symbol};
use crate::ops::{self, fault};
use crate::value::{
    Arity, Bytes, Gc, Heap, Key, List, Map, Matrix, Member, Module, Native, Outcome, Part, Run,
    Str, Value,
};
use std::collections::HashMap;

/// The modules a program can import as `ghost:name`.
pub(crate) const MODULES: [&str; 20] = [
    "base64", "console", "csv", "date", "file", "ghost", "hex", "http", "json", "math", "os",
    "path", "process", "random", "reflect", "terminal", "test", "timer", "toml", "url",
];

/// What a method is called in Ghost that other languages have another name for.
pub(crate) fn known_as(object: Value, name: &str) -> Option<&'static str> {
    let has_methods = matches!(
        object,
        Value::List(_)
            | Value::Map(_)
            | Value::Set(_)
            | Value::String(_)
            | Value::Bytes(_)
            | Value::Matrix(_)
    );
    if !has_methods {
        return None;
    }
    Some(match (object, name) {
        (Value::Matrix(_), "get" | "at") => "read",
        (Value::Matrix(_), "set") => "write",
        (Value::Matrix(_), "take" | "gather" | "row") => "pickRows",
        (Value::Matrix(_), _) => return None,
        (Value::List(_) | Value::Set(_) | Value::String(_) | Value::Bytes(_), "includes")
        | (Value::List(_) | Value::Set(_), "has") => "contains",
        (Value::Map(_), "contains" | "containsKey" | "hasKey" | "includes") => "has",
        (_, "size" | "len") | (Value::Map(_) | Value::Set(_), "count") => "length",
        (Value::Map(_) | Value::Set(_), "delete" | "discard") => "remove",
        (Value::Set(_), "push" | "append" | "insert") => "add",
        (Value::List(_), "append" | "add") => "push",
        (Value::List(_), "forEach") => "each",
        (Value::List(_), "any") => "some",
        (Value::List(_), "all") => "every",
        (Value::List(_), "skip") => "drop",
        (Value::List(_), "where" | "select") => "filter",
        (Value::List(_), "fold" | "inject") => "reduce",
        (Value::Map(_), "items" | "pairs") => "entries",
        (Value::String(_), "substring" | "substr" | "sub") => "slice",
        (Value::String(_), "toUpper" | "upper" | "uppercase") => "toUpperCase",
        (Value::String(_), "toLower" | "lower" | "lowercase") => "toLowerCase",
        (Value::String(_), "match" | "exec") => "groups",
        (Value::String(_), "matchAll") => "allGroups",
        (Value::String(_), "replaceAll") => "replace",
        (Value::String(_), "bytes") => "toBytes",
        (Value::Bytes(_), "decode") => "toText",
        _ => return None,
    })
}

/// What to write instead of a method that a module had before 1.0.
pub(crate) fn moved(module: &str, name: &str) -> Option<&'static str> {
    match (module, name) {
        ("math", "randomInt") => Some("`ghost:random` has it: `random.integer(low, high)`"),
        ("math", "randomSeed") => Some("`ghost:random` has it: `random.seed(number)`"),
        ("http", "handle") => {
            Some("write `Route.get(path, (request) => …)`, which gives back what to answer")
        }
        ("os", "wait") => Some("`ghost:timer` has it: `await timer.wait(milliseconds)`"),
        _ => None,
    }
}

/// What a value has that is read without a call.
pub(crate) fn properties_of(value: Value) -> &'static [&'static str] {
    if let Value::Matrix(_) = value { &matrix::PROPERTIES } else { &[] }
}

pub(crate) const KEY_HELP: &str =
    "a map key has to be a string, a number, a boolean, a date, a class or an instance";

/// A function of a module: its name, what messages call it, how many arguments it takes, and
/// what it does.
type Function = (&'static str, &'static str, Arity, fn(&mut Machine, Args) -> Outcome);
type Functions = &'static [Function];

/// What a module has besides: each one's name, and how to work it out.
type Properties = &'static [(&'static str, fn(&mut Machine) -> Outcome)];

/// A method of a built-in type, given the value it was called on.
pub(crate) struct Method<T> {
    pub name: &'static str,
    pub arity: Arity,
    pub run: fn(&mut Machine, T, Args) -> Outcome,
}

impl<T> Clone for Method<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Method<T> {}

/// Methods as each type lists them, laid out like [`Functions`].
type Listed<T> =
    &'static [(&'static str, &'static str, Arity, fn(&mut Machine, T, Args) -> Outcome)];

/// The methods of one type, by the number of their name. Those names are the
/// first ones made, so there is one short table and nothing to hash.
pub(crate) struct Table<T>(Vec<Option<Method<T>>>);

impl<T> Table<T> {
    fn new(methods: Listed<T>, names: &mut Names) -> Self {
        let mut table = Vec::new();
        for &(short, name, arity, run) in methods {
            let index = names.intern(short).index();
            if index >= table.len() {
                table.resize_with(index + 1, || None);
            }
            table[index] = Some(Method { name, arity, run });
        }
        Table(table)
    }

    #[inline(always)]
    pub fn get(&self, name: Symbol) -> Option<Method<T>> {
        self.0.get(name.index()).copied().flatten()
    }

    /// The same, for as long as the interpreter is there.
    #[allow(dead_code)]
    pub fn find(&self, name: Symbol) -> Option<&Method<T>> {
        self.0.get(name.index())?.as_ref()
    }

    /// What the methods are called, without their type and brackets.
    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        let methods = self.0.iter().flatten();
        methods.filter_map(|method| Some(method.name.split_once('.')?.1.trim_end_matches("()")))
    }
}

/// The methods of the built-in types.
pub(crate) struct Methods {
    pub list: Table<Gc<List>>,
    pub map: Table<Gc<Map>>,
    pub string: Table<Gc<Str>>,
    pub number: Table<Value>,
    pub duration: Table<Gc<Duration>>,
    pub set: Table<Gc<Map>>,
    pub bytes: Table<Gc<Bytes>>,
    pub matrix: Table<Gc<Matrix>>,
}

impl Methods {
    pub fn new(names: &mut Names) -> Methods {
        Methods {
            list: Table::new(list::METHODS, names),
            map: Table::new(map::METHODS, names),
            string: Table::new(string::METHODS, names),
            number: Table::new(number::METHODS, names),
            duration: Table::new(date::DURATION_METHODS, names),
            set: Table::new(set::METHODS, names),
            bytes: Table::new(bytes::METHODS, names),
            matrix: Table::new(matrix::METHODS, names),
        }
    }
}

impl Methods {
    /// What messages call a method of a value, and how many arguments it takes.
    pub fn arity(&self, value: Value, name: Symbol) -> Option<(&'static str, Arity)> {
        fn of<T>(table: &Table<T>, name: Symbol) -> Option<(&'static str, Arity)> {
            table.get(name).map(|method| (method.name, method.arity))
        }
        match value {
            Value::List(_) => of(&self.list, name),
            Value::Map(_) => of(&self.map, name),
            Value::String(_) => of(&self.string, name),
            Value::Integer(_) | Value::Decimal(_) => of(&self.number, name),
            Value::Duration(_) => of(&self.duration, name),
            Value::Set(_) => of(&self.set, name),
            Value::Bytes(_) => of(&self.bytes, name),
            Value::Matrix(_) => of(&self.matrix, name),
            _ => None,
        }
    }

    /// The names of the methods a value has. For reports, so not fast.
    pub fn names_for(&self, value: Value) -> Vec<&'static str> {
        let mut names: Vec<_> = match value {
            Value::List(_) => self.list.names().collect(),
            Value::Map(_) => self.map.names().collect(),
            Value::String(_) => self.string.names().collect(),
            Value::Integer(_) | Value::Decimal(_) => self.number.names().collect(),
            Value::Duration(_) => self.duration.names().collect(),
            Value::Set(_) => self.set.names().collect(),
            Value::Bytes(_) => self.bytes.names().collect(),
            Value::Matrix(_) => self.matrix.names().collect(),
            _ => Vec::new(),
        };
        names.push("toString");
        names
    }
}

/// `value.toString()`, for a value with no method of its own by that name.
pub(crate) fn to_string(machine: &mut Machine, value: Value, args: Args) -> Outcome {
    if args.count > 0 {
        let name = format!("{}.toString()", value.type_name());
        arguments::check_count(&name, Arity(0, 0), args.count)?;
    }
    let mut text = std::mem::take(&mut machine.scratch);
    text.clear();
    machine.write(args, &mut text, value)?;
    let made = machine.copied(&text);
    machine.keep_scratch(text);
    made
}

/// The scheme of the library itself, as in `ghost:math`.
pub(crate) const SCHEME: &str = "ghost";

/// What can be imported under one scheme.
pub(crate) struct Scheme {
    pub name: &'static str,
    /// Modules, and functions that stand by themselves.
    pub entries: Vec<(&'static str, Value)>,
}

/// Everything in the library, and the names of it that need no import.
pub(crate) fn everything(heap: &mut Heap, names: &mut Names) -> (Scheme, HashMap<Symbol, Value>) {
    let type_of = Native {
        name: "type()",
        arity: Arity(1, 1),
        run: Run::Own(|machine, args| {
            let name = machine.argument(args, 0).type_name();
            Ok(machine.heap.string(name))
        }),
    };
    let console = module("console", &[console::METHODS], &[], heap, names);
    let math = module("math", &math::ALL, math::CONSTANTS, heap, names);
    let random = module("random", &[random::METHODS], random::PROPERTIES, heap, names);
    let base64 = module("base64", &[base64::METHODS], &[], heap, names);
    let csv = module("csv", &[csv::METHODS], &[], heap, names);
    let hex = module("hex", &[hex::METHODS], &[], heap, names);
    let toml = module("toml", &[toml::METHODS], &[], heap, names);
    let url = module("url", &[url::METHODS], &[], heap, names);
    let date = module("date", &[date::METHODS], &[], heap, names);
    let file = module("file", &[file::METHODS], &[], heap, names);
    let ghost = module("ghost", &[ghost::METHODS], ghost::PROPERTIES, heap, names);
    #[cfg(feature = "http")]
    let http = module("http", &[], &[], heap, names);
    let json = module("json", &[json::METHODS], &[], heap, names);
    let os = module("os", &[os::METHODS], os::PROPERTIES, heap, names);
    let path = module("path", &[path::METHODS], &[], heap, names);
    let process = module("process", &[], &[], heap, names);
    let reflect = module("reflect", &[reflect::METHODS], &[], heap, names);
    let terminal = module("terminal", &[terminal::METHODS], terminal::PROPERTIES, heap, names);
    let test = module("test", &[test::METHODS], &[], heap, names);
    let timer = module("timer", &[timer::METHODS], &[], heap, names);
    let type_of = Value::Native(heap.add_permanent(type_of));
    let globals = [("console", console), ("type", type_of)];
    let mut class = |own: Own, make: Functions| {
        let made = class_of(heap, own, make);
        (made.name, Value::Maker(made))
    };
    let classes = [
        class(Own::Set, set::MAKE),
        class(Own::Bytes, bytes::MAKE),
        class(Own::Pattern, pattern::MAKE),
        class(Own::Html, html::MAKE),
    ];
    let others = [
        ("base64", base64),
        ("csv", csv),
        ("date", date),
        ("file", file),
        ("ghost", ghost),
        ("hex", hex),
        #[cfg(feature = "http")]
        ("http", http),
        ("json", json),
        ("math", math),
        ("os", os),
        ("path", path),
        ("process", process),
        ("random", random),
        ("reflect", reflect),
        ("terminal", terminal),
        ("test", test),
        ("timer", timer),
        ("toml", toml),
        ("url", url),
    ];
    let entries = globals.into_iter().chain(others).collect();
    let globals =
        globals.iter().chain(&classes).map(|(name, value)| (names.intern(name), *value)).collect();
    (Scheme { name: SCHEME, entries }, globals)
}

/// Runs a part of the library that is written in Ghost, and answers the map of what it has.
/// Only it can call `functions`, and `modules` are those that it needs no import for.
fn written(
    machine: &mut Machine,
    code: &str,
    functions: impl Iterator<Item = &'static Function>,
    modules: &[&str],
) -> Outcome<Gc<Map>> {
    let mut helpers = machine.builtins.clone();
    for &module in modules {
        let entry = machine.schemes[0].entries.iter().find(|entry| entry.0 == module);
        helpers.insert(machine.names.intern(module), entry.expect("it is there").1);
    }
    for &(name, full, arity, run) in functions {
        let native = Native { name: full, arity, run: Run::Own(run) };
        let native = Value::Native(machine.heap.add_permanent(native));
        helpers.insert(machine.names.intern(name), native);
    }
    match machine.run_hidden_inside("parts", code, &helpers)? {
        Value::Map(parts) => Ok(parts),
        _ => unreachable!("it is a map"),
    }
}

/// One of what [`written`] has answered.
fn part(machine: &mut Machine, parts: Gc<Map>, name: &str) -> Value {
    let name = Key::new(machine.heap.string(name)).expect("a string is a key");
    parts.get(name).expect("every part is among them")
}

/// A class whose instances are values of a kind of their own.
fn class_of(heap: &mut Heap, own: Own, make: Functions) -> Gc<HostClass> {
    let (name, called, arity, run) = make[0];
    let make = heap.add_permanent(Native { name: called, arity, run: Run::Own(run) });
    heap.add_permanent(HostClass::of_library(name, own, make))
}

fn module(
    name: &'static str,
    methods: &[Functions],
    properties: Properties,
    heap: &mut Heap,
    names: &mut Names,
) -> Value {
    let classes = match name {
        "math" => vec![class_of(heap, Own::Matrix, matrix::MAKE)],
        _ => Vec::new(),
    };
    let classes = classes.into_iter().map(|class| (class.name, Member::Class(class)));
    let methods = methods.iter().copied().flatten().map(|&(short, name, arity, run)| {
        (short, Member::Method(heap.add_permanent(Native { name, arity, run: Run::Own(run) })))
    });
    let properties = properties.iter().map(|&(name, get)| (name, Member::Property(get)));
    let parts = match name {
        "terminal" => terminal::PARTS,
        #[cfg(feature = "http")]
        "http" => http::PARTS,
        "process" => process::PARTS,
        _ => &[],
    };
    let parts = parts.iter().map(|&(name, get)| (name, Member::Part(Part::Own(get))));
    let members = methods.chain(parts).chain(properties).chain(classes);
    let members = members.map(|(name, member)| (names.intern(name), member)).collect();
    Value::Module(heap.add_permanent(Module::new(name, members)))
}

#[cold]
pub(crate) fn too_long() -> Box<Fault> {
    fault(Kind::Value, format!("a list can't have more than {} elements", ops::MAX_ITEMS))
}

/// Where a byte of a text is, for people: a line as an editor counts them, and a character of it.
fn place_in(text: &str, at: usize) -> String {
    let before = &text[..at];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or(before).chars().count() + 1;
    format!("at line {line}, column {column}")
}

/// Checks both ends of a run of elements or characters. `what` is what there are
/// `length` of, with its article.
fn range(args: Args, from: i64, to: i64, length: usize, what: &str) -> Outcome<(usize, usize)> {
    let wrong = |end: &str, index: i64| {
        let name = args.name;
        let range = format!("is out of range for {what} of length {length}");
        fault(Kind::Index, format!("`{name}` {end} index {index} {range}"))
    };
    let start = usize::try_from(from).ok().filter(|&start| start <= length);
    let start = start.ok_or_else(|| wrong("start", from))?;
    let end = usize::try_from(to).ok().filter(|&end| (start..=length).contains(&end));
    Ok((start, end.ok_or_else(|| wrong("end", to))?))
}
