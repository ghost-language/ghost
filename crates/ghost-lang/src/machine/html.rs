//! Putting values into a page, each as its place needs it.

use super::Machine;
use crate::bytecode::{PagePlan, Put, Reg};
use crate::display;
use crate::fault::{Fault, Kind};
use crate::html;
use crate::library::{Args, json};
use crate::names::Symbol;
use crate::ops::MAX_TEXT;
use crate::source::Position;
#[cfg(feature = "http")]
use crate::value::List;
use crate::value::{Gc, Instance, Key, Map, Outcome, Value};

/// How deeply lists may be in lists.
const MAX_DEPTH: usize = 100;

impl Machine {
    /// Makes a page of its plan and the values in registers from one on, which gets it.
    #[inline(never)]
    pub(super) fn make_page(&mut self, first: Reg, plan: &PagePlan) -> Outcome<()> {
        let mut out = String::with_capacity(plan.size);
        let count = plan.pieces.last().map_or(0, |piece| piece.value as usize + 1);
        let args = Args { name: "a tag", start: self.base() + first as usize, count };
        let held = self.held.len();
        for piece in &plan.pieces {
            out.push_str(&piece.before);
            let value = self.get(first + piece.value);
            // Most of what is put in is text.
            if let (Value::String(text), Put::Child { .. }) = (value, piece.put) {
                html::escape(&mut out, &text);
                continue;
            }
            let written = match piece.put {
                Put::Child { is_alone } => {
                    self.write_child(args, &mut out, value, is_alone, piece.of, 0)
                }
                Put::Attribute(name) => {
                    let name = self.names.shared(name);
                    self.write_attribute(args, &mut out, &name, value)
                }
                Put::Attributes => self.write_attributes(args, &mut out, value),
                Put::Children => {
                    let name = Key::new(self.heap.string("children")).expect("it is a string");
                    let children = if let Value::Map(all) = value { all.get(name) } else { None };
                    let children = children.unwrap_or(Value::Null);
                    self.write_child(args, &mut out, children, true, piece.of, 0)
                }
                Put::Script => self.write_script(args, &mut out, value),
                Put::ScriptInAttribute => {
                    let mut script = String::new();
                    self.write_script(args, &mut script, value)
                        .map(|()| html::escape_quoted(&mut out, &script))
                }
                Put::Style => self.write_style(args, &mut out, value),
            };
            if let Err(mut fault) = written {
                // One that comes from the program's own code has its place already.
                if fault.position.is_none() {
                    let source = self.frames.last().and_then(|top| top.function.chunk.source);
                    fault.position = source.map(|source| Position { source, span: piece.span });
                }
                return Err(fault);
            }
            if out.len() > MAX_TEXT {
                break;
            }
        }
        self.held.truncate(held);
        out.push_str(&plan.after);
        let page = self.html(out)?;
        self.set(first, page);
        Ok(())
    }

    /// Text as a page, unless it is too long to be one.
    pub fn html(&mut self, text: String) -> Outcome {
        if text.len() > MAX_TEXT {
            return Err(crate::library::string::too_long());
        }
        Ok(self.heap.html(text))
    }

    /// A list as `<>…</>` makes one, as the page that it is.
    #[cfg(feature = "http")]
    pub fn page_of(&mut self, args: Args, list: Gc<List>) -> Outcome {
        let mut out = String::new();
        let held = self.held.len();
        let of = self.names.intern("page");
        let written = self.write_child(args, &mut out, Value::List(list), true, of, 0);
        self.held.truncate(held);
        written?;
        self.html(out)
    }

    /// Writes what stands between tags. Of a list that is alone on its line, so is each item.
    pub(crate) fn write_child(
        &mut self,
        args: Args,
        out: &mut String,
        value: Value,
        is_alone: bool,
        of: Symbol,
        depth: usize,
    ) -> Outcome<()> {
        match value {
            Value::Null => {}
            Value::Html(page) => out.push_str(&page),
            Value::String(text) => html::escape(out, &text),
            Value::Bool(_)
            | Value::Integer(_)
            | Value::Decimal(_)
            | Value::Date(_)
            | Value::Duration(_) => display::write(out, value),
            Value::List(list) => {
                if depth == MAX_DEPTH {
                    return Err(refused(&self.names.shared(of), "a list that deep", None));
                }
                // The program may let go of it meanwhile.
                self.held.push(value);
                let (mut index, mut is_first) = (0, true);
                while let Some(item) = list.get(index) {
                    index += 1;
                    if matches!(item, Value::Null) {
                        continue;
                    }
                    if is_alone && !is_first {
                        out.push('\n');
                    }
                    is_first = false;
                    self.write_child(args, out, item, false, of, depth + 1)?;
                    if out.len() > MAX_TEXT {
                        break;
                    }
                }
            }
            Value::Instance(instance)
                if instance.waits().is_none()
                    && let Some(text) = self.text_of(args, instance)? =>
            {
                html::escape(out, &text);
            }
            _ => {
                let help = match value {
                    Value::Instance(it) => match it.waits() {
                        Some("a promise") => Some("wait for it first, with `await`".to_string()),
                        Some(_) => Some("make a list of it: `[...it]`".to_string()),
                        None => {
                            let name = &it.class.body.name;
                            Some(format!("give `{name}` a `toString()`, or show one of its fields"))
                        }
                    },
                    Value::Function(_) | Value::Native(_) => {
                        Some("did you mean to call it?".into())
                    }
                    Value::Map(_) => Some("show what is in it: `{map.name}`".into()),
                    _ => None,
                };
                return Err(refused(&self.names.shared(of), &value.described(), help));
            }
        }
        Ok(())
    }

    /// What an instance says it is: a case of an enum its name, any other what its own
    /// `toString()` answers.
    fn text_of(&mut self, args: Args, instance: Gc<Instance>) -> Outcome<Option<String>> {
        if let Some(Value::String(text)) = self.own_text(args, instance)? {
            return Ok(Some(text.to_string()));
        }
        Ok(instance.case())
    }

    fn write_attributes(&mut self, args: Args, out: &mut String, all: Value) -> Outcome<()> {
        let Value::Map(all) = all else { unreachable!("the compiler makes a map") };
        for (name, value) in all.snapshot() {
            let Value::String(name) = name else {
                let message = format!("{} can't be the name of an attribute", name.described());
                return Err(Box::new(Fault::new(Kind::Argument, message)));
            };
            if &**name == "children" {
                continue;
            }
            if !html::is_attribute(&name) {
                let message = format!("{:?} can't be the name of an attribute", &**name);
                return Err(Box::new(Fault::new(Kind::Value, message)));
            }
            if let Some(meant) = html::meant(&name) {
                let fault =
                    Fault::new(Kind::Argument, format!("HTML has no attribute `{}`", &**name));
                return Err(Box::new(fault.with_help(format!("write `{meant}`"))));
            }
            self.write_attribute(args, out, &name, value)?;
        }
        Ok(())
    }

    /// Writes an attribute, unless its value says that it is not there.
    fn write_attribute(
        &mut self,
        args: Args,
        out: &mut String,
        name: &str,
        value: Value,
    ) -> Outcome<()> {
        let mut text = String::new();
        match value {
            Value::Null => return Ok(()),
            Value::Bool(value) if !html::says_whether(name) => {
                if value {
                    out.push(' ');
                    out.push_str(name);
                }
                return Ok(());
            }
            Value::String(value) if html::is_address(name) && html::is_program(&value) => {
                text = format!("unsafe:{}", &**value);
            }
            Value::String(value) => {
                begin(out, name);
                html::escape_quoted(out, &value);
                out.push('"');
                return Ok(());
            }
            Value::Html(value) => text.push_str(&value),
            Value::Bool(_)
            | Value::Integer(_)
            | Value::Decimal(_)
            | Value::Date(_)
            | Value::Duration(_) => display::write(&mut text, value),
            // `class={["tower", isOpen ? "open" : null]}`
            Value::List(items) => {
                self.held.push(value);
                let mut index = 0;
                while let Some(item) = items.get(index) {
                    index += 1;
                    if !item.is_true() {
                        continue;
                    }
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    self.write_word(args, &mut text, name, item)?;
                }
            }
            Value::Map(rules) if name == "style" => {
                self.held.push(value);
                self.write_rules(args, &mut text, rules)?;
            }
            _ => self.write_word(args, &mut text, name, value)?,
        }
        begin(out, name);
        html::escape_quoted(out, &text);
        out.push('"');
        Ok(())
    }

    /// Writes a value that is one word in an attribute.
    fn write_word(
        &mut self,
        args: Args,
        out: &mut String,
        name: &str,
        value: Value,
    ) -> Outcome<()> {
        match value {
            Value::String(text) => out.push_str(&text),
            Value::Integer(_) | Value::Decimal(_) | Value::Bool(_) => display::write(out, value),
            Value::Instance(instance) if let Some(text) = self.text_of(args, instance)? => {
                out.push_str(&text);
            }
            _ => {
                let message = format!("the attribute `{name}` can't be {}", value.described());
                let help = match value {
                    Value::Function(_) | Value::Native(_) => {
                        "a page runs JavaScript, so write that: `onclick=\"…\"`".to_string()
                    }
                    Value::Map(_) => format!("write it as text: `{name}={{json.encode(…)}}`"),
                    _ => "it takes a string, a number, a boolean, or a list of words".to_string(),
                };
                return Err(Box::new(Fault::new(Kind::Type, message).with_help(help)));
            }
        }
        Ok(())
    }

    /// `style={{ color: "red", "font-size": "2em" }}`
    fn write_rules(&mut self, args: Args, out: &mut String, rules: Gc<Map>) -> Outcome<()> {
        for (rule, value) in rules.snapshot() {
            if !value.is_true() {
                continue;
            }
            if !out.is_empty() {
                out.push_str("; ");
            }
            display::write(out, rule);
            out.push_str(": ");
            let before = out.len();
            self.write_word(args, out, "style", value)?;
            // A value that ends the rule could begin others.
            if out[before..].contains([';', '{', '}']) {
                let message = format!(
                    "the rule `{}` of a style can't be {:?}",
                    display::text(rule),
                    &out[before..]
                );
                let help = "a `;` or a brace would end the rule; write the whole style as text";
                return Err(Box::new(Fault::new(Kind::Value, message).with_help(help)));
            }
        }
        Ok(())
    }

    /// Writes a value as JavaScript would.
    fn write_script(&mut self, args: Args, out: &mut String, value: Value) -> Outcome<()> {
        if let Value::Html(code) = value {
            out.push_str(&code);
        } else {
            let json = json::text(self, Args { name: "a script", ..args }, value).map_err(
                |mut fault| {
                    fault.message = fault.message.replace("`a script`", "a script");
                    fault
                },
            )?;
            html::script(out, &json);
        }
        Ok(())
    }

    fn write_style(&mut self, args: Args, out: &mut String, value: Value) -> Outcome<()> {
        match value {
            Value::Null => {}
            Value::Html(code) => out.push_str(&code),
            _ => {
                let mut text = String::new();
                self.write_word(args, &mut text, "style", value)?;
                html::style(out, &text);
            }
        }
        Ok(())
    }
}

fn begin(out: &mut String, name: &str) {
    out.push(' ');
    out.push_str(name);
    out.push_str("=\"");
}

fn refused(of: &str, what: &str, help: Option<String>) -> Box<Fault> {
    let mut fault = Fault::new(Kind::Type, format!("`<{of}>` can't show {what}"));
    fault.help = help;
    Box::new(fault)
}
