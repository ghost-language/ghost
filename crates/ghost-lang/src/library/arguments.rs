//! Reading the arguments of functions written in Rust.
//!
//! This is the only place a problem with an argument is worded, so that every
//! function describes one in the same way.

use crate::display;
use crate::fault::{Fault, Kind, Part};
use crate::machine::Machine;
use crate::ops::fault;
use crate::value::{Arity, Gc, Key, List, Map, Outcome, Str, Value, whole};

/// The arguments of a call to a function written in Rust. How many there are
/// has been checked.
#[derive(Clone, Copy)]
pub(crate) struct Args {
    /// What messages call the function, as in `list.push()`.
    pub name: &'static str,
    /// Where they are on the machine's stack.
    pub start: usize,
    pub count: usize,
}

impl Args {
    /// Whether the function is one that tags call, and is given a map with attributes.
    pub fn is_tag(self) -> bool {
        self.name.starts_with('<') || self.name == "style(…)"
    }

    #[cold]
    pub fn refuse(self, index: usize, wanted: &str, value: Value) -> Box<Fault> {
        self.refuse_for(index, wanted, &value.described(), value)
    }

    /// The same, where the type of the value does not say what is wrong with it.
    #[cold]
    pub fn refuse_for(self, index: usize, wanted: &str, got: &str, value: Value) -> Box<Fault> {
        let (name, number) = (self.name, index + 1);
        let message = format!("`{name}` expects argument {number} to be {wanted}, got {got}");
        Box::new(Fault::new(Kind::Argument, message).about(Part::Argument(index), value))
    }
}

/// Checks that a call has as many arguments as the function takes.
#[inline(always)]
pub(crate) fn check_count(name: &str, arity: Arity, count: usize) -> Outcome<()> {
    let Arity(low, high) = arity;
    if (low.into()..=high.into()).contains(&count) || high == u8::MAX && count > high.into() {
        return Ok(());
    }
    Err(wrong_count(name, arity, count))
}

#[cold]
fn wrong_count(name: &str, Arity(low, high): Arity, count: usize) -> Box<Fault> {
    let expected = match high {
        _ if low == high => counted(low.into()),
        u8::MAX => format!("at least {}", counted(low.into())),
        _ => format!("between {low} and {high} arguments"),
    };
    fault(Kind::Argument, format!("`{name}` expects {expected}, got {count}"))
}

/// The same for a Ghost function, which ignores any that are too many. `callee`
/// is what messages call it.
#[cold]
pub(crate) fn too_few(callee: &str, count: usize, want: usize) -> Box<Fault> {
    let message = format!("{callee} expects at least {}, got {count}", counted(want));
    fault(Kind::Argument, message)
}

fn counted(count: usize) -> String {
    format!("{count} argument{}", if count == 1 { "" } else { "s" })
}

impl Machine {
    /// Any argument, or null if there are not that many.
    pub fn argument(&self, args: Args, index: usize) -> Value {
        if index < args.count { self.stack[args.start + index] } else { Value::Null }
    }

    /// A number of either kind.
    pub fn number(&self, args: Args, index: usize) -> Outcome {
        match self.argument(args, index) {
            value @ (Value::Integer(_) | Value::Decimal(_)) => Ok(value),
            other => Err(args.refuse(index, "a number", other)),
        }
    }

    /// A whole number, however it is written. One too large to hold becomes the
    /// largest there is, which is as far out of any range.
    pub fn integer(&self, args: Args, index: usize) -> Outcome<i64> {
        match self.number(args, index)? {
            Value::Integer(value) => Ok(value),
            Value::Decimal(value) if whole(value).is_some() || value.trunc() == value => {
                Ok(value as i64)
            }
            other => Err(args.refuse_for(index, "a whole number", &display::text(other), other)),
        }
    }

    pub fn boolean(&self, args: Args, index: usize) -> Outcome<bool> {
        match self.argument(args, index) {
            Value::Bool(value) => Ok(value),
            other => Err(args.refuse(index, "a boolean", other)),
        }
    }

    pub fn string(&self, args: Args, index: usize) -> Outcome<Gc<Str>> {
        match self.argument(args, index) {
            Value::String(text) => Ok(text),
            other => Err(args.refuse(index, "a string", other)),
        }
    }

    /// The bytes of a string, or some bytes.
    pub fn content(&self, args: Args, index: usize) -> Outcome<Vec<u8>> {
        match self.argument(args, index) {
            Value::String(text) => Ok(text.as_bytes().to_vec()),
            Value::Bytes(bytes) => Ok(bytes.read().clone()),
            other => Err(args.refuse(index, "a string or bytes", other)),
        }
    }

    pub fn list(&self, args: Args, index: usize) -> Outcome<Gc<List>> {
        match self.argument(args, index) {
            Value::List(list) => Ok(list),
            other => Err(args.refuse(index, "a list", other)),
        }
    }

    pub fn map(&self, args: Args, index: usize) -> Outcome<Gc<Map>> {
        match self.argument(args, index) {
            Value::Map(map) => Ok(map),
            other => Err(args.refuse(index, "a map", other)),
        }
    }

    /// A set.
    pub fn set_given(&self, args: Args, index: usize) -> Outcome<Gc<Map>> {
        match self.argument(args, index) {
            Value::Set(set) => Ok(set),
            other => Err(args.refuse(index, "a set", other)),
        }
    }

    /// Anything that can be called.
    pub fn function(&self, args: Args, index: usize) -> Outcome {
        match self.argument(args, index) {
            value @ (Value::Function(_) | Value::Native(_)) => Ok(value),
            other => Err(args.refuse(index, "a function", other)),
        }
    }

    pub fn key(&self, args: Args, index: usize) -> Outcome<Key> {
        let value = self.argument(args, index);
        Key::new(value).ok_or_else(|| {
            let name = args.name;
            if let Value::Decimal(_) = value {
                return fault(Kind::Value, format!("`{name}` can't use NaN as a map key"));
            }
            let message = format!("`{name}` can't use {} as a map key", value.described());
            let fault = Fault::new(Kind::Type, message).with_help(crate::library::KEY_HELP);
            Box::new(fault.about(Part::Argument(index), value))
        })
    }
}
