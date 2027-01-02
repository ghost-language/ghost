//! The pages in `docs/reference`: one for each module, class and kind of value that comes with
//! Ghost, for people to read. An editor shows them, and has from them what a function in Rust
//! can't say of itself: what its arguments are called, and what it does.
//!
//! A page is Markdown. Its title is the name of what it is about, as in `# ghost:math`, and the
//! first paragraph says what that is. What it has comes under headings of the third level, in
//! backticks and as it would be declared, and what it does in the paragraph after that:
//!
//! ```text
//! ### `lerp(from: number, to: number, amount: number): number`
//!
//! What lies between two numbers.
//! ```
//!
//! An argument that can be left out has its value there, as in `places: number = 0`, or a `?`
//! after its name if there is none to be told. `new Promise()` is how one is made, and
//! `static all(promises)` belongs to the class itself.
//!
//! [`Checker::untrue`] compares pages with what there is, so they can't fall behind.

use super::Checker;
use super::asking::{Meaning, Sort};
use crate::class::{Member as ClassMember, Promise};
use crate::host::Own;
use crate::library::{Table, matrix};
use crate::machine::Machine;
use crate::names::Symbol;
use crate::value::{Arity, Function, Member, Part as ModulePart, Value};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

macro_rules! pages {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("../../../../../docs/", $path)))),*]
    };
}

/// The pages about Ghost: the path in `docs` that each has, and its text. The guides come first,
/// in the order to read them in.
pub const PAGES: &[(&str, &str)] = pages![
    "tour.md",
    "short-forms.md",
    "classes.md",
    "enums.md",
    "errors.md",
    "types.md",
    "generators.md",
    "matrices.md",
    "waiting.md",
    "checking.md",
    "testing.md",
    "formatting.md",
    "html.md",
    "web.md",
    "process.md",
    "commands.md",
    "terminal.md",
    "apps.md",
    "parts.md",
    "reference/values/globals.md",
    "reference/values/string.md",
    "reference/values/number.md",
    "reference/values/list.md",
    "reference/values/map.md",
    "reference/values/set.md",
    "reference/values/bytes.md",
    "reference/values/pattern.md",
    "reference/values/html.md",
    "reference/values/duration.md",
    "reference/values/error.md",
    "reference/values/promise.md",
    "reference/values/generator.md",
    "reference/modules/console.md",
    "reference/modules/math.md",
    "reference/modules/matrix.md",
    "reference/modules/random.md",
    "reference/modules/date.md",
    "reference/modules/file.md",
    "reference/modules/path.md",
    "reference/modules/process.md",
    "reference/modules/running-process.md",
    "reference/modules/process-result.md",
    "reference/modules/json.md",
    "reference/modules/toml.md",
    "reference/modules/csv.md",
    "reference/modules/url.md",
    "reference/modules/base64.md",
    "reference/modules/hex.md",
    "reference/modules/os.md",
    "reference/modules/timer.md",
    "reference/modules/http.md",
    "reference/modules/route.md",
    "reference/modules/request.md",
    "reference/modules/response.md",
    "reference/modules/upload.md",
    "reference/modules/http-error.md",
    "reference/modules/server.md",
    "reference/modules/stream.md",
    "reference/modules/event-stream.md",
    "reference/modules/socket.md",
    "reference/modules/terminal.md",
    "reference/modules/command.md",
    "reference/modules/app.md",
    "reference/modules/text-field.md",
    "reference/modules/text-area.md",
    "reference/modules/list.md",
    "reference/modules/table.md",
    "reference/modules/viewport.md",
    "reference/modules/pages.md",
    "reference/modules/tabs.md",
    "reference/modules/file-picker.md",
    "reference/modules/spinner.md",
    "reference/modules/stopwatch.md",
    "reference/modules/countdown-timer.md",
    "reference/modules/motion.md",
    "reference/modules/test.md",
    "reference/modules/reflect.md",
    "reference/modules/ghost.md",
];

/// A page, taken apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    /// Where it is, among those that it is one of.
    pub path: String,
    /// What it is about.
    pub title: String,
    /// Its first paragraph.
    pub brief: String,
    /// All of its headings but the title, in order.
    pub parts: Vec<Part>,
}

/// A heading on a page, and what comes first under it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    /// The heading. For a member it is how that is declared: `lerp(from, to, amount)`.
    pub written: String,
    /// The name of the member that it is about, if it is about one. `new` is how one is made.
    pub name: Option<String>,
    /// The paragraph after it.
    pub about: String,
    /// The byte of the text that it begins at.
    pub at: usize,
}

/// Some code on a page.
#[derive(Clone, Debug, PartialEq)]
pub struct Example {
    /// What it is.
    pub text: String,
    /// The line of the page that it begins in, from 1.
    pub line: usize,
}

impl Page {
    /// Takes a page apart.
    pub fn read(path: &str, text: &str) -> Page {
        let mut page = Page { path: path.to_owned(), ..Page::default() };
        let (mut at, mut is_code, mut is_open) = (0, false, false);
        for line in text.split_inclusive('\n') {
            let start = at;
            at += line.len();
            let line = line.trim_end();
            if line.trim_start().starts_with("```") {
                (is_code, is_open) = (!is_code, false);
            } else if is_code {
            } else if let Some(title) = line.strip_prefix("# ") {
                (page.title, is_open) = (title.trim().to_owned(), true);
            } else if let Some(heading) = line.strip_prefix("## ") {
                let written = heading.trim().to_owned();
                page.parts.push(Part { written, at: start, ..Part::default() });
                is_open = true;
            } else if let Some(heading) = line.strip_prefix("### ") {
                let heading = heading.trim();
                let code = heading.strip_prefix('`').and_then(|it| it.strip_suffix('`'));
                let written = code.unwrap_or(heading).to_owned();
                let name = code.map(name_in);
                page.parts.push(Part { written, name, at: start, ..Part::default() });
                is_open = true;
            } else if is_open {
                let words = page.parts.last_mut().map_or(&mut page.brief, |part| &mut part.about);
                if line.is_empty() {
                    is_open = words.is_empty();
                } else {
                    words.push_str(if words.is_empty() { "" } else { " " });
                    words.push_str(line.trim());
                }
            }
        }
        page
    }

    /// What it says of a member.
    pub fn part(&self, name: &str) -> Option<&Part> {
        self.parts.iter().find(|it| it.name.as_deref() == Some(name))
    }

    /// The code in a text that is written in Ghost.
    pub fn examples(text: &str) -> Vec<Example> {
        let mut found: Vec<Example> = Vec::new();
        let mut is_ghost = false;
        for (index, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("```") {
                is_ghost = !is_ghost && line.trim() == "```ghost";
                if is_ghost {
                    found.push(Example { text: String::new(), line: index + 2 });
                }
            } else if is_ghost && let Some(example) = found.last_mut() {
                example.text += line;
                example.text.push('\n');
            }
        }
        found
    }
}

/// The name in how something is declared.
fn name_in(written: &str) -> String {
    let rest = written.strip_prefix("static ").unwrap_or(written);
    rest.chars().take_while(|it| it.is_alphanumeric() || *it == '_').collect()
}

/// What comes after everything else in how something is declared.
fn holds_in(written: &str) -> Option<&str> {
    let after = written.rsplit_once(')').map_or(written, |it| it.1);
    after.split_once(':').map(|(_, holds)| holds.trim())
}

/// How many arguments it says that something takes. One that ends in `...` takes any number.
fn takes(written: &str) -> [usize; 2] {
    let Some((_, inside)) = written.split_once('(') else { return [0, 0] };
    let (mut depth, mut starts, mut end) = (0, vec![0], inside.len());
    for (at, letter) in inside.char_indices() {
        match letter {
            ')' if depth == 0 => {
                end = at;
                break;
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => starts.push(at + 1),
            _ => {}
        }
    }
    let mut takes = [0, 0];
    for (index, start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).map_or(end, |next| next - 1);
        let parameter = inside[*start..end].trim();
        if parameter.is_empty() {
            continue;
        }
        let name = parameter.split([':', '=']).next().unwrap_or_default().trim();
        if parameter.starts_with("...") {
            takes[1] = usize::MAX;
            continue;
        }
        takes[1] = takes[1].saturating_add(1);
        if !parameter.contains('=') && !name.ends_with('?') {
            takes[0] += 1;
        }
    }
    takes
}

/// What the pages say, by what it is of and its name. A page itself has no name.
#[derive(Clone, Default)]
pub(super) struct Said(HashMap<(String, String), [String; 2]>);

impl Said {
    fn add(&mut self, page: &Page) {
        let about = |name: &str, it: [String; 2]| ((page.title.clone(), name.to_owned()), it);
        self.0.extend([about("", [page.title.clone(), page.brief.clone()])]);
        let named = page.parts.iter().filter_map(|part| Some((part.name.as_ref()?, part)));
        self.0.extend(named.map(|(name, it)| about(name, [it.written.clone(), it.about.clone()])));
    }

    /// What something of the library's holds or gives back, if a page says so.
    pub fn holds(&self, of: &str, name: &str) -> Option<&str> {
        let [written, _] = self.find(of, name)?;
        holds_in(written)
    }

    /// A page about a class is called `Bytes`, and the type of what it makes is `bytes`.
    fn find(&self, of: &str, name: &str) -> Option<&[String; 2]> {
        let said = |of: String| self.0.get(&(of, name.to_owned()));
        said(of.to_owned()).or_else(|| {
            let mut letters = of.chars();
            said(letters.next()?.to_uppercase().chain(letters).collect())
        })
    }

    /// Adds to something of the library's what a page says about it.
    pub fn explain(&self, meaning: &mut Meaning, is_call: bool) {
        if meaning.at.is_some() || !meaning.about.is_empty() {
            return;
        }
        let find = |of: &str, name: &str| self.find(of, name);
        let own = match meaning.sort {
            Sort::Module => find(&meaning.written, ""),
            Sort::Class if is_call => find(&meaning.name, "new"),
            Sort::Class => find(&meaning.name, ""),
            Sort::Function if meaning.of.is_empty() => find("Always there", &meaning.name),
            Sort::Function | Sort::Method | Sort::Property | Sort::Field => {
                find(&meaning.of, &meaning.name)
            }
            _ => None,
        };
        let Some([written, about]) = own else { return };
        meaning.about.clone_from(about);
        if is_call || !matches!(meaning.sort, Sort::Module | Sort::Class) {
            meaning.written.clone_from(written);
            if meaning.holds.is_empty()
                && let Some(holds) = holds_in(written)
            {
                meaning.holds = holds.to_owned();
            }
        }
    }
}

fn arity_of(function: &Function) -> Arity {
    let chunk = &function.chunk;
    Arity(chunk.required as u8, if chunk.rest { u8::MAX } else { chunk.parameters as u8 })
}

/// What a part of a module is. What the library has in Ghost is loaded in `own`, as nobody has
/// asked for it in the machine that the modules are in.
fn load(part: ModulePart, machine: &Machine, own: &mut Machine) -> Option<Value> {
    match part {
        ModulePart::Own(get) => get(own).ok(),
        ModulePart::Host(which, name) => machine.known_host_part(which, name),
    }
}

/// What a page has to say of a member of a class that is written in Ghost.
fn entry(
    name_of: impl Fn(Symbol) -> String,
    (name, member): (&Symbol, &ClassMember),
) -> (String, Option<Arity>) {
    let name = if *name == Symbol::CONSTRUCTOR { "new".to_owned() } else { name_of(*name) };
    let arity = match member {
        ClassMember::Method { function, .. } => Some(arity_of(function)),
        _ => None,
    };
    (name, arity)
}

impl Checker {
    /// Adds a page about something that isn't Ghost's, such as a module of a host, so that an
    /// editor can say what is on it. Those about Ghost are there.
    pub fn add_page(&mut self, page: &Page) {
        Rc::make_mut(&mut self.said).add(page);
    }

    /// Compares pages with everything that a scheme such as `"ghost"` has: what is missing, what
    /// there is none of, and where the number of arguments is wrong. Each is a sentence. It is
    /// for a test that keeps pages true.
    pub fn untrue(&mut self, pages: &[Page], scheme: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut compare = |title: &str, has: Vec<(String, Option<Arity>)>| {
            let Some(page) = pages.iter().find(|page| page.title == title) else {
                found.push(format!("there is no page about `{title}`"));
                return;
            };
            let path = &page.path;
            for (name, arity) in &has {
                let Some(part) = page.part(name) else {
                    found.push(format!("{path} says nothing about `{name}`"));
                    continue;
                };
                if part.about.is_empty() {
                    found.push(format!("{path} doesn't say what `{name}` is"));
                }
                let is_function = part.written.contains('(');
                let Some(Arity(low, high)) = arity else {
                    if is_function {
                        found.push(format!("{path}: `{name}` isn't called"));
                    }
                    continue;
                };
                let [least, most] = takes(&part.written);
                let (low, high) = (usize::from(*low), usize::from(*high));
                // What takes any number may want more than none, or have a use only for some.
                let is_true = match high == usize::from(u8::MAX) {
                    true => least >= low || most == usize::MAX && low == 1,
                    false => [least, most] == [low, high],
                };
                if !is_function || !is_true {
                    let most = if high == usize::from(u8::MAX) {
                        "any".to_owned()
                    } else {
                        high.to_string()
                    };
                    found.push(format!("{path}: `{name}` takes {low} to {most} arguments"));
                }
            }
            let known: BTreeSet<&str> = has.iter().map(|it| it.0.as_str()).collect();
            let named = page.parts.iter().filter_map(|part| part.name.as_deref());
            for name in named.filter(|name| !known.contains(name)) {
                found.push(format!("{path}: there is no `{name}`"));
            }
        };
        let mut own = Checker::new();
        if let Err(fault) = self.machine.load_host_parts() {
            return vec![fault.message];
        }
        let machine = &self.machine;
        let name_of = |name| machine.names.text(name).to_owned();
        let entries = machine.schemes.iter().filter(|it| it.name == scheme);
        for (name, value) in entries.flat_map(|it| &it.entries) {
            let Value::Module(module) = value else { continue };
            let mut members = Vec::new();
            // The classes that have a page.
            let parts = module.members.iter().filter_map(|(_, member)| match member {
                Member::Part(part) => match load(*part, machine, &mut own.machine) {
                    Some(Value::Class(class)) => Some(class.body),
                    _ => None,
                },
                _ => None,
            });
            let mut parts: Vec<_> = parts.collect();
            parts.extend(own.machine.builtins.values().filter_map(|value| match value {
                Value::Class(class) => Some(class.body),
                _ => None,
            }));
            for (name, member) in &module.members {
                let arity = match member {
                    Member::Method(native) => Some(native.arity),
                    Member::Class(_) => continue,
                    Member::Part(part) => match load(*part, machine, &mut own.machine) {
                        Some(Value::Function(function)) => Some(arity_of(&function)),
                        Some(value @ (Value::Class(_) | Value::Instance(_))) => {
                            // The only one of its class is about that one, and has an entry.
                            let (class, is_only) = match value {
                                Value::Class(class) => (class, false),
                                Value::Instance(only) => (only.class, true),
                                _ => unreachable!("it is one of these"),
                            };
                            let names = match part {
                                ModulePart::Own(_) => &own.machine.names,
                                ModulePart::Host(..) => &machine.names,
                            };
                            let text = |name| names.text(name).to_owned();
                            // Those of a class that it extends are on the page about that, if
                            // there is one.
                            let is_own = |(_, member): &(&Symbol, &ClassMember)| {
                                let by = member.by();
                                (by.body == class.body || !parts.contains(&by.body)) && !by.private
                            };
                            let all = [false, true].into_iter();
                            let all = all.flat_map(|is_static| class.table(is_static));
                            // Only `listen()` makes a server, and only `start()` a process.
                            let made_here =
                                ["Server", "Stream", "EventStream", "Socket", "Process", "Result"];
                            let is_made = !is_only && !made_here.contains(&&*class.body.name);
                            let shown = all.filter(is_own);
                            let shown =
                                shown.filter(|(name, _)| is_made || **name != Symbol::CONSTRUCTOR);
                            let mut shown: Vec<_> = shown.map(|it| entry(text, it)).collect();
                            // Those that a class which extends it has to write.
                            let promises = class.promises.iter().filter(|it| it.by == class.body);
                            let promised =
                                |it: &Promise| (text(it.name), Some(arity_of(&it.function)));
                            shown.extend(promises.map(promised));
                            compare(&class.body.name, shown);
                            if !is_only {
                                continue;
                            }
                            None
                        }
                        _ => None,
                    },
                    _ => None,
                };
                members.push((name_of(*name), arity));
            }
            compare(&format!("{scheme}:{name}"), members);
            for (_, member) in &module.members {
                let Member::Class(class) = member else { continue };
                let make = class.arity().map(|arity| ("new".to_owned(), Some(arity)));
                if class.own == Some(Own::Matrix) {
                    let mut all = self.methods(&machine.methods.matrix);
                    all.extend(make);
                    all.extend(matrix::PROPERTIES.map(|name| (name.to_owned(), None)));
                    compare(class.name, all);
                    continue;
                }
                let methods = machine.host_methods(*class).into_iter();
                let methods = methods.map(|(name, arity)| (name.to_owned(), Some(arity)));
                let properties = machine.host_names(*class, false).into_iter();
                let properties = properties.map(|name| (name.to_owned(), None));
                compare(class.name, make.into_iter().chain(methods).chain(properties).collect());
            }
        }
        if scheme == machine.schemes[0].name {
            let methods = &machine.methods;
            compare("string", self.methods(&methods.string));
            compare("number", self.methods(&methods.number));
            compare("list", self.methods(&methods.list));
            compare("map", self.methods(&methods.map));
            compare("duration", self.methods(&methods.duration));
            compare("Set", self.made(Own::Set, self.methods(&methods.set)));
            compare("Bytes", self.made(Own::Bytes, self.methods(&methods.bytes)));
            let written = vec![("toString".to_owned(), Some(Arity(0, 0)))];
            compare("Pattern", self.made(Own::Pattern, written.clone()));
            compare("Html", self.made(Own::Html, written));
            for value in machine.builtins.values() {
                if let Value::Class(class) = value {
                    let is_made = *class.body.name != *"Generator";
                    let all =
                        [false, true].into_iter().flat_map(|is_static| class.table(is_static));
                    // Nobody makes a generator but a function. The fields are only for themselves.
                    let shown = all.filter(|(name, member)| {
                        (is_made || **name != Symbol::CONSTRUCTOR)
                            && matches!(
                                member,
                                ClassMember::Method { .. } | ClassMember::Accessor { .. }
                            )
                    });
                    compare(&class.body.name, shown.map(|it| entry(name_of, it)).collect());
                }
            }
        }
        found
    }

    /// These methods, and how one is made.
    fn made(
        &self,
        own: Own,
        mut all: Vec<(String, Option<Arity>)>,
    ) -> Vec<(String, Option<Arity>)> {
        let class = self.machine.builtins.values().find_map(|value| match value {
            Value::Maker(class) if class.own == Some(own) => Some(class.arity()),
            _ => None,
        });
        all.push(("new".to_owned(), class.flatten()));
        all
    }

    fn methods<T: Copy>(&self, table: &Table<T>) -> Vec<(String, Option<Arity>)> {
        let arity = |name| Some(table.get(self.machine.names.find(name)?)?.arity);
        let mut all: Vec<_> = table.names().map(|name| (name.to_owned(), arity(name))).collect();
        // Every value has that one.
        if !all.iter().any(|it| it.0 == "toString") {
            all.push(("toString".to_owned(), Some(Arity(0, 0))));
        }
        all
    }
}
