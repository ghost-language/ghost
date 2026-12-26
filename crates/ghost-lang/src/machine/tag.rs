//! What is true of a tag and not of any other call: it is given what the function takes,
//! and what is in it becomes a list.

use std::rc::Rc;

use super::{Machine, list};
use crate::bytecode::{Chunk, Op, Reg, TagPlan};
use crate::fault::{Fault, Kind};
use crate::library::options::listed;
use crate::names::{Names, Symbol};
use crate::source::Position;
use crate::suggest::nearest;
use crate::value::{Outcome, Value};

impl Machine {
    /// Checks that what a tag calls takes the attributes that are written there.
    #[inline(never)]
    pub(super) fn check_tag(&mut self, callee: Reg, plan: &TagPlan) -> Outcome<()> {
        let function = match self.get(callee) {
            Value::Function(function) => function,
            Value::Class(class) if !class.is_enum() => {
                return Err(class_in_tag(&class.body.name));
            }
            Value::Maker(class) => return Err(class_in_tag(class.name)),
            _ => return Ok(()),
        };
        let chunk = &function.chunk;
        if let Some(taken) = &chunk.takes
            && let Some((name, span)) = plan.names.iter().find(|(name, _)| !taken.contains(name))
        {
            let source = self.frames.last().and_then(|frame| frame.function.chunk.source);
            let position = source.map(|source| Position { source, span: *span });
            let written = source.map_or("", |source| plan.span.of(self.sources.text(source)));
            let mut fault = not_taken(&self.names, written, *name, taken);
            fault.position = position;
            return Err(fault);
        }
        plan.known.replace(Rc::downgrade(chunk));
        Ok(())
    }

    /// Where the attribute that a fault is about is written, if the call that failed is a tag.
    pub(super) fn attribute_at_fault(&self, fault: &Fault) -> Option<Position> {
        let option = fault.option.as_ref()?;
        let chunk = &self.frames.last()?.function.chunk;
        let before = (self.reached() as usize).checked_sub(1)?;
        let Op::Tag(_, index) = *chunk.code.get(before)? else { return None };
        let names = &chunk.tags[index as usize].names;
        let (_, span) = names.iter().find(|(name, _)| self.names.text(*name) == option)?;
        Some(Position { source: chunk.source?, span: *span })
    }

    /// Adds what touches each other in a tag. Nothing stands for null, a list for all that is
    /// in it, and what is only text becomes one text, as in a template.
    #[inline(never)]
    pub(super) fn add_children(&mut self, to: Reg, first: Reg, count: u16) -> Outcome<()> {
        let mut parts = Vec::with_capacity(count as usize);
        for register in first..first + count {
            match self.get(register) {
                Value::List(list) => {
                    let items = list.snapshot().into_iter();
                    parts.extend(items.filter(|part| !matches!(part, Value::Null)));
                }
                Value::Null => {}
                part => parts.push(part),
            }
        }
        let children = list(self.get(to));
        if count > 1 && parts.len() > 1 {
            let is_plain = |part: &Value| match part {
                Value::String(text) => !text.contains('\n'),
                Value::Integer(_) | Value::Decimal(_) | Value::Bool(_) => true,
                _ => false,
            };
            let together = if parts.iter().all(is_plain) {
                self.text(parts.iter().map(|part| crate::display::text(*part)).collect())?
            } else {
                self.heap.list(parts)
            };
            parts = vec![together];
        }
        self.heap.count(parts.len() * size_of::<Value>());
        parts.into_iter().for_each(|part| children.push(part));
        Ok(())
    }
}

impl TagPlan {
    /// Whether a function was already found to take all that is given here.
    #[inline]
    pub fn is_known(&self, chunk: &Rc<Chunk>) -> bool {
        self.known.borrow().as_ptr() == Rc::as_ptr(chunk)
    }
}

/// The fault of an attribute that a function does not take. `written` is the name of the tag.
#[cold]
pub(crate) fn not_taken(
    names: &Names,
    written: &str,
    name: Symbol,
    taken: &[Symbol],
) -> Box<Fault> {
    if name == Symbol::CHILDREN {
        let message = format!("`<{written}>` takes nothing between its tags");
        let help = if taken.is_empty() {
            "to show it, take it as a parameter: `{ children }`".to_string()
        } else {
            let taken: Vec<_> = taken.iter().map(|name| names.text(*name).to_string()).collect();
            format!("to show it, take it as well: `{{ {}, children }}`", taken.join(", "))
        };
        return Box::new(Fault::new(Kind::Argument, message).with_help(help));
    }
    let name = names.text(name);
    let taken: Vec<_> = taken.iter().map(|name| names.text(*name)).collect();
    let help = match nearest(name, taken.iter().copied()) {
        Some(meant) => format!("did you mean `{meant}`?"),
        None if taken.is_empty() => format!("`{written}` is a function without parameters"),
        None => format!("it has {}", listed(&taken, "and")),
    };
    let message = format!("`<{written}>` has no attribute `{name}`");
    Box::new(Fault::new(Kind::Argument, message).with_help(help))
}

/// The fault of a tag with the name of a class.
#[cold]
pub(crate) fn class_in_tag(name: &str) -> Box<Fault> {
    let message = format!("`{name}` is a class, and a tag calls a function");
    let help = format!("keep a `new {name}()` in a variable or a field, and put that in: `{{…}}`");
    Box::new(Fault::new(Kind::Type, message).with_help(help))
}
