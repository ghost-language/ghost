//! Running text that a program has made, as `ghost.execute()` does.
//!
//! The text can use what the code calling it can. At the outermost level of a
//! file it is as if it stood there. Inside a function or block it becomes a
//! function of its own, which shares the variables there. A variable that is only
//! in a register is lent to it: nothing else runs until the text has finished.

use super::types::Place;
use super::{Machine, Visible, cell};
use crate::bytecode::{Location, Shared, TypePlan};
use crate::compiler::{Outer, Whole};
use crate::library::Args;
use crate::names::Symbol;
use crate::parser;
use crate::value::{Function, Gc, Outcome, Value};
use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

impl Machine {
    /// Runs some text for a function written in Rust, whose arguments are
    /// `caller`, and answers its last value.
    pub fn execute_text(&mut self, caller: Args, text: &str) -> Outcome {
        self.check_callbacks(caller)?;
        let (variables, inside) = self.caller_variables();
        let frame = &self.frames[self.frames.len() - 1];
        let (function, base) = (frame.function, frame.base);

        let source = self.sources.add("ghost.execute", text);
        self.files.belongs_with(source, function.chunk.source);
        let tree = parser::parse(&self.sources, source, &mut self.names)
            .map_err(|faults| Box::new(faults.into_iter().next().expect("there was a fault")))?;
        let here = Place { function: &function, here: &self.stack[base..] };
        let outer = |variable: &Visible| Outer {
            name: variable.name,
            constant: variable.constant,
            wanted: variable.wanted.map(|plan| {
                let plan = &function.chunk.types[plan as usize];
                let source = plan.elsewhere.or(function.chunk.source);
                let settled = plan.settled(&|wanted| here.stands_for(wanted));
                Rc::new(TypePlan { elsewhere: source, ..settled })
            }),
        };
        let names: Vec<_> = variables.iter().map(outer).collect();
        let whole = if inside { Whole::Inside(&names) } else { Whole::Text };
        // What the code around it can use, the text can.
        let around = function.chunk.outside.iter().copied();
        let outside = self.position().into_iter().chain(around).collect();
        let chunk = self.compile(&tree, whole, function.globals, outside)?;

        let mut lent = Vec::new();
        let mut cells = Vec::with_capacity(chunk.shared.len());
        for shared in &chunk.shared {
            let Shared::Register(index) = *shared else {
                unreachable!("nothing is further out than what the text was given")
            };
            cells.push(match variables[index as usize].location {
                Location::Upvalue(index) => function.cells[index as usize],
                Location::Cell(register) => cell(self.stack[base + register as usize]),
                Location::Register(register) => {
                    let place = base + register as usize;
                    let cell = self.heap.add(Cell::new(self.stack[place]));
                    lent.push((place, cell));
                    cell
                }
                Location::Outside => unreachable!("only variables within reach were given"),
            });
        }
        let text = self.heap.add(Function {
            chunk,
            cells: cells.into(),
            globals: function.globals,
            home: function.home.clone(),
            receiver: Value::Null,
        });
        let answer = self.call(caller, Value::Function(text), &[]);
        for (place, cell) in lent {
            self.stack[place] = cell.get();
            self.code.lends();
        }
        answer
    }

    /// The variables of functions and blocks that the call on top can use where
    /// it has got to, and whether it is inside one at all.
    fn caller_variables(&self) -> (Vec<Visible>, bool) {
        let chunk = &self.frames[self.frames.len() - 1].function.chunk;
        let (mut variables, inside) = self.visible_variables(self.reached());
        variables.retain(|variable| variable.location != Location::Outside);
        if chunk.is_method {
            variables.push(Visible {
                name: Symbol::THIS,
                location: Location::Register(0),
                constant: false,
                wanted: None,
            });
        }
        let mut seen = HashSet::new();
        variables.retain(|variable| seen.insert(variable.name));
        (variables, inside)
    }

    /// The names that `ghost.identifiers()` answers with: everything the program
    /// has given a value to that can be used there, the nearest first.
    pub fn identifiers(&mut self) -> Vec<Value> {
        let (variables, _) = self.caller_variables();
        let globals: Gc<_> = self.frames[self.frames.len() - 1].function.globals;
        let set = (0..globals.len() as u32).filter(|place| globals.is_set(*place));
        let names = variables.iter().map(|variable| variable.name);
        let names = names.chain(set.map(|place| globals.name(place)));
        let mut seen = HashSet::from([Symbol::THIS]);
        let names: Vec<_> = names.filter(|name| seen.insert(*name)).collect();
        let strings = names.into_iter();
        strings.map(|name| self.strings.get(name, &self.names, &mut self.heap)).collect()
    }
}
