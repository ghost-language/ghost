//! `console`: what a program prints and reads.

use super::arguments::Args;
use crate::color::{Profile, Role};
use crate::fault::Kind;
use crate::machine::Machine;
use crate::ops::{MAX_TEXT, fault};
use crate::value::{Arity, Outcome, Value};
use std::io::{BufRead, Write};

pub(super) const METHODS: super::Functions = &[
    ("log", "console.log()", Arity::ANY, |machine, args| print_line(machine, args, None)),
    ("info", "console.info()", Arity::ANY, |machine, args| print_line(machine, args, Some("info"))),
    ("warn", "console.warn()", Arity::ANY, |machine, args| {
        print_line(machine, args, Some("warning"))
    }),
    ("error", "console.error()", Arity::ANY, |machine, args| {
        print_line(machine, args, Some("error"))
    }),
    ("write", "console.write()", Arity::ANY, |machine, args| {
        let text = joined(machine, args)?;
        machine.print(&text)
    }),
    ("newLine", "console.newLine()", Arity::ANY, |machine, _| machine.print("\n")),
    ("read", "console.read()", Arity(0, 1), read),
    ("clear", "console.clear()", Arity::ANY, |machine, _| {
        // Anywhere but on a terminal there is nothing to clear.
        let is_shown = machine.on_terminal && machine.page.is_none();
        machine.print(if is_shown { "\x1b[H\x1b[2J\x1b[3J" } else { "" })
    }),
];

fn joined(machine: &mut Machine, args: Args) -> Outcome<String> {
    let mut text = String::new();
    for index in 0..args.count {
        if index > 0 {
            text.push(' ');
        }
        machine.write(args, &mut text, machine.argument(args, index))?;
    }
    Ok(text)
}

fn print_line(machine: &mut Machine, args: Args, label: Option<&str>) -> Outcome {
    let mut line = joined(machine, args)?;
    if let Some(label) = label
        && args.count > 0
    {
        let profile = match label {
            _ if machine.page.is_some() => Profile::Plain,
            "info" => machine.profile,
            _ => machine.problem_profile(),
        };
        let label = match label {
            "error" => profile.paint(Role::Error, label),
            "warning" => profile.paint(Role::Warning, label),
            _ => profile.paint(Role::Debug, label),
        };
        line.insert_str(0, &format!("{label}: "));
    }
    line.push('\n');
    if matches!(label, Some("error" | "warning")) {
        machine.complain(&line)
    } else {
        machine.print(&line)
    }
}

/// `console.read(prompt)`: a line without its ending, or null after the last.
pub(super) fn read(machine: &mut Machine, args: Args) -> Outcome {
    if args.count == 1 {
        let prompt = machine.string(args, 0)?;
        machine.print(&prompt)?;
    }
    machine.flush();
    let mut line = Vec::new();
    match std::io::stdin().lock().read_until(b'\n', &mut line) {
        Ok(0) => Ok(Value::Null),
        Ok(_) => {
            let line = String::from_utf8_lossy(&line);
            let line = line.strip_suffix('\n').unwrap_or(&line);
            Ok(machine.heap.string(line.strip_suffix('\r').unwrap_or(line)))
        }
        Err(why) => Err(fault(Kind::System, format!("can't read from the terminal: {why}"))),
    }
}

impl Machine {
    /// Writes to wherever the program's output goes.
    pub fn print(&mut self, text: &str) -> Outcome {
        if let Some(page) = &self.page {
            let mut page = page.borrow_mut();
            if page.len() + text.len() > MAX_TEXT {
                return Err(fault(Kind::System, "can't write the output: the page is too long"));
            }
            page.extend_from_slice(text.as_bytes());
            return Ok(Value::Null);
        }
        if self.print_above(text) {
            return Ok(Value::Null);
        }
        match self.out.write_all(text.as_bytes()) {
            Ok(()) => Ok(Value::Null),
            Err(why) => Err(fault(Kind::System, format!("can't write the output: {why}"))),
        }
    }

    /// Whether what goes to where problems go is coloured.
    pub(crate) fn problem_profile(&self) -> Profile {
        let own = self.reports.as_ref().filter(|_| !self.is_drawing());
        own.map_or(self.profile, |(_, look)| look.profile)
    }

    /// Writes to wherever problems go. An app that has the terminal shows them itself.
    pub(crate) fn complain(&mut self, text: &str) -> Outcome {
        self.flush();
        let is_elsewhere = self.page.is_some() || self.is_drawing();
        match &mut self.reports {
            Some((out, _)) if !is_elsewhere => {
                // Without anybody to read it there is nobody to tell.
                let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
                Ok(Value::Null)
            }
            _ => self.print(text),
        }
    }

    /// Sends on anything printed that is still waiting. There is nobody left to
    /// tell if it fails.
    pub fn flush(&mut self) {
        let _ = self.out.flush();
    }
}
