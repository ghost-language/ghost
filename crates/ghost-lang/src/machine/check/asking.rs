//! What an editor asks about a program: what could be written at a place, what something
//! there is, which function a call is of, and what a file declares.
//!
//! Here a guess is better than nothing, which is the other way round when faults are looked
//! for. So this goes on where `ghost check` has to stop: at a variable that is assigned to
//! again, a field without a type, the answer of a function that says nothing about it.
//! Programs are half written while somebody asks, and are read as far as that goes.

use super::{Body, Checker, Code, Declared, Known, ModuleMember};
use crate::bindings::{Binding, From, contains};
use crate::class::{Class, Member as ClassMember};
use crate::compiler::{self, Declaration};
use crate::host::HostClass;
use crate::library::{self, terminal};
use crate::machine::Machine;
use crate::names::Symbol;
use crate::parser::is_package;
use crate::scanner::Scanner;
use crate::source::{Position, SourceId, Span};
use crate::token::{Token, TokenKind};
use crate::tree::{
    ExprId, ExprKind, Function, Import, MapKey, Member, MemberKind, Name, Place, Sort as Kind,
    Stmt, Target, Type,
};
use crate::value::{Arity, Gc, Native, Part, Value};
use std::collections::HashSet;
use std::mem;
use std::ops::Range;

/// How many names in a row are followed. How much is tried in all has a limit of its own.
const MAX_STEPS: usize = 24;
/// What stands where nothing is written yet, so that a program can be read there.
const MARK: &str = "_";
/// How much of a value is shown.
const MOST_SHOWN: usize = 60;

/// What sort of thing a name is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[allow(missing_docs)]
pub enum Sort {
    #[default]
    Variable,
    Constant,
    Parameter,
    Field,
    /// What a class works out with `get` and `set`, or a module has besides its functions.
    Property,
    Method,
    Function,
    Case,
    Class,
    Trait,
    Interface,
    Enum,
    /// A kind of value, as in `count: number`.
    Type,
    Module,
    /// Another file of the program.
    File,
    /// A word of the language.
    Word,
}

/// What a name means at one place of a program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meaning {
    /// The name.
    pub name: String,
    /// What it is.
    pub sort: Sort,
    /// How it is declared, on one line: `walk(village, dx, dy)`.
    pub written: String,
    /// What it holds or gives back, if that is known: `Player`, `number`.
    pub holds: String,
    /// The comment above it, without its slashes.
    pub about: String,
    /// What it is a part of: a class, a module as in `lumen:canvas`, or a kind of value.
    pub of: String,
    /// The file and the bytes in which its name is declared.
    pub at: Option<(String, Range<usize>)>,
    /// The import that is needed before it can be used.
    pub import: Option<String>,
    /// Whether it only has a name that something else has, because nothing is known of what
    /// it would be a part of.
    pub is_guess: bool,
}

/// Something that a file declares, for a list of all of that.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// What it is.
    pub meaning: Meaning,
    /// All of it, in bytes.
    pub whole: Range<usize>,
    /// How many others it is in.
    pub depth: usize,
}

impl Checker {
    /// One for an editor. It reads programs with mistakes in them as far as that goes, and
    /// answers questions instead of looking for faults.
    ///
    /// ```
    /// let mut checker = ghost_lang::Checker::for_editing();
    /// let text = "class Player { speed = 90; jump() {} }\nlet ada = new Player();\nada.";
    /// let members = checker.suggest("main.gs", text, text.len());
    /// let names: Vec<&str> = members.iter().map(|it| it.name.as_str()).collect();
    /// assert_eq!(names, ["jump", "speed", "toString"]);
    /// ```
    pub fn for_editing() -> Checker {
        let mut checker = Checker { is_asking: true, ..Checker::new() };
        for (path, text) in super::reference::PAGES {
            checker.add_page(&super::reference::Page::read(path, text));
        }
        checker
    }

    /// What could be written at a byte of a file, whatever its first letters are: the text
    /// is that of the file as it is now. What is nearest comes first.
    ///
    /// Every question is about what was added before it, and an answer forgets all of that.
    pub fn suggest(&mut self, name: &str, text: &str, at: usize) -> Vec<Meaning> {
        let at = floor(text, at);
        // A letter more, so that there is always a name to be asked about.
        let marked = format!("{}{MARK}{}", &text[..at], &text[at..]);
        let found = self.ask(name, &marked, [at, at + MARK.len()], |asked| asked.suggest());
        let mut found = found.unwrap_or_default();
        for meaning in &mut found {
            self.said.explain(meaning, false);
            if let Some((file, range)) = &mut meaning.at
                && file == name
            {
                let back = |place: usize| if place > at { place - MARK.len() } else { place };
                *range = back(range.start)..back(range.end);
            }
        }
        found
    }

    /// What the name at a byte of a file means.
    pub fn about(&mut self, name: &str, text: &str, at: usize) -> Option<Meaning> {
        let at = floor(text, at);
        let mut meaning = self.ask(name, text, [at, at], |asked| asked.about())??;
        self.said.explain(&mut meaning, false);
        Some(meaning)
    }

    /// The function that a call around a byte of a file is of, and which of its arguments
    /// is there, counted from zero.
    pub fn call_at(&mut self, name: &str, text: &str, at: usize) -> Option<(Meaning, usize)> {
        let at = floor(text, at);
        let (mut meaning, argument) = self.ask(name, text, [at, at], |asked| asked.call(at))??;
        self.said.explain(&mut meaning, true);
        Some((meaning, argument))
    }

    /// What a file declares, in the order it does.
    pub fn outline(&mut self, name: &str, text: &str) -> Vec<Entry> {
        self.ask(name, text, [0, 0], |asked| asked.outline()).unwrap_or_default()
    }

    fn ask<T>(
        &mut self,
        name: &str,
        text: &str,
        [start, end]: [usize; 2],
        work: impl FnOnce(&Asked) -> T,
    ) -> Option<T> {
        let mut answer = None;
        self.guarded(|checker| {
            let path = super::tidy(&checker.root.join(name));
            // Others may import it, so it has to say what it is asked about by then.
            checker.lent.insert(path.clone(), text.to_owned());
            checker.added.push(path.clone());
            checker.read_added();
            let Some(Some(here)) = checker.by_path.get(&path).copied() else { return };
            let trees: Vec<_> = checker.files.iter().map(|file| file.tree.clone()).collect();
            let code = Code::of(checker, &trees);
            let (span, source) = (Span::new(start, end), checker.files[here].source);
            checker.machine.checking = Some(Position { source, span });
            let paths = checker.files.iter().map(|file| checker.name(&file.path)).collect();
            let found = checker.files.iter_mut().map(|file| mem::take(&mut file.found)).collect();
            let asked = Asked { code: &code, machine: &checker.machine, here, span, paths, found };
            answer = Some(work(&asked));
        });
        self.machine.checking = None;
        self.faults.clear();
        self.files.clear();
        self.by_path.clear();
        self.lent.clear();
        self.added.clear();
        self.machine.files.let_go();
        answer
    }
}

/// The byte where the letter at a byte begins.
fn floor(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// What an import has found.
#[derive(Clone, Copy)]
pub(super) enum Source {
    Module(Gc<crate::value::Module>),
    Alone(Value),
    File(usize),
}

/// What is at the place that is asked about.
enum Spot<'a> {
    /// A member of something.
    Member(ExprId, Name),
    /// An attribute of a tag, and what that calls.
    Attribute(ExprId, Name),
    /// A name in code, and whether it comes after `new`.
    Name(Symbol, bool),
    /// The name of a type, a class that is extended, or a trait.
    Type(Name),
    /// A name that an import takes.
    Taken(&'a Import, Name),
    /// The path of an import.
    Path(&'a Import),
    /// A name that is declared there.
    Declared(Name),
    This,
}

/// A question, and what is known to answer it.
struct Asked<'c, 'a> {
    code: &'c Code<'a>,
    machine: &'c Machine,
    here: usize,
    span: Span,
    /// What each file is called.
    paths: Vec<String>,
    /// What the imports of each file have found, by where their paths are.
    found: Vec<Vec<(u32, Source)>>,
}

impl<'a> Asked<'_, 'a> {
    fn file(&self) -> &Declared<'a> {
        &self.code.files[self.here]
    }

    fn text(&self, name: Symbol) -> String {
        self.machine.names.text(name).to_owned()
    }

    /// Where the place is, and what is there.
    fn spot(&self) -> Option<Spot<'a>> {
        let file = self.file();
        let is_here = |span: Span| contains(span, self.span);
        let is_type = |wanted: &Option<Type>| {
            let names = wanted.iter().flat_map(Type::every_name);
            names.into_iter().find(|name| is_here(name.span))
        };
        let mut plain = None;
        for expression in &file.tree.expressions {
            match &expression.kind {
                ExprKind::Property { object, name } | ExprKind::Method { object, name, .. }
                    if is_here(name.span) =>
                {
                    return Some(Spot::Member(*object, *name));
                }
                ExprKind::Call { callee, arguments, is_tag: true } => {
                    let names = compiler::attributes(file.tree, arguments[0]);
                    // What is between its ends is an attribute without a name of its own.
                    let mut names = names.into_iter().filter(|name| name.0 != Symbol::CHILDREN);
                    if let Some((symbol, span)) = names.find(|name| is_here(name.1)) {
                        return Some(Spot::Attribute(*callee, Name { symbol, span }));
                    }
                }
                ExprKind::Name(name) if is_here(expression.span) => {
                    let is_new = |other: &ExprKind| match other {
                        ExprKind::New { class, .. } => file.tree[*class].span == expression.span,
                        _ => false,
                    };
                    let is_new = file.tree.expressions.iter().any(|other| is_new(&other.kind));
                    plain = Some(Spot::Name(*name, is_new));
                }
                ExprKind::This if is_here(expression.span) => plain = Some(Spot::This),
                ExprKind::Import(import) => {
                    if is_here(import.path_span) {
                        return Some(Spot::Path(import));
                    }
                    if let Some(taken) = import.names.iter().find(|names| is_here(names.0.span)) {
                        return Some(Spot::Taken(import, taken.0));
                    }
                }
                _ => {}
            }
            if let Some(declared) = Declaration::of(&expression.kind) {
                if let Some(name) = declared.uses().find(|name| is_here(name.span)) {
                    return Some(Spot::Type(*name));
                }
                for member in declared.members {
                    if let Some(name) = is_type(&member.wanted) {
                        return Some(Spot::Type(name));
                    }
                    if let Some(name) = member.name().filter(|name| is_here(name.span))
                        && !matches!(member.kind, MemberKind::Assigned(_))
                    {
                        return Some(Spot::Declared(name));
                    }
                    if let MemberKind::Required(function) = &member.kind {
                        let mut wanted = function.parameters.iter().map(|it| &it.wanted);
                        if let Some(name) =
                            wanted.find_map(is_type).or_else(|| is_type(&function.gives))
                        {
                            return Some(Spot::Type(name));
                        }
                    }
                }
            }
        }
        for wanted in file.tree.types_of_variables() {
            if let Some(name) = wanted.every_name().into_iter().find(|name| is_here(name.span)) {
                return Some(Spot::Type(name));
            }
        }
        for (function, _) in file.tree.functions() {
            let mut wanted = function.parameters.iter().map(|it| &it.wanted);
            if let Some(name) = wanted.find_map(is_type).or_else(|| is_type(&function.gives)) {
                return Some(Spot::Type(name));
            }
        }
        let mut declared = file.bindings.values().flatten();
        let declared = declared.find(|binding| is_here(binding.name.span));
        declared.map(|binding| Spot::Declared(binding.name)).or(plain)
    }

    fn resolve(&self, file: usize, id: ExprId) -> Option<Known<'a>> {
        self.code.files[file].resolve(self.code, self.machine, id, MAX_STEPS)
    }

    // What could be written

    fn suggest(&self) -> Vec<Meaning> {
        let mut all = match self.spot() {
            Some(Spot::Member(object, name)) => {
                let mut members = match self.resolve(self.here, object) {
                    Some(known) => self.members_and_more(known, object, name),
                    None if matches!(self.file().tree[object].kind, ExprKind::This) => {
                        self.members_around()
                    }
                    None => Vec::new(),
                };
                if members.is_empty() {
                    // What is only used like something may be that. If it isn't, everything
                    // else is there, too.
                    self.code.dare();
                    let known = self.resolve(self.here, object);
                    members = known.map(|known| self.members_of(known)).unwrap_or_default();
                    members.extend(self.all_members(name));
                }
                members
            }
            Some(Spot::Attribute(callee, _)) => self.attributes(callee),
            Some(Spot::Name(_, is_new)) => {
                let mut names = self.names_here();
                if is_new {
                    // A module can have classes.
                    names.retain(|it| matches!(it.sort, Sort::Class | Sort::Module | Sort::File));
                } else {
                    names.extend(WORDS.iter().map(|word| self::word(word)));
                }
                names
            }
            Some(Spot::Type(_)) => {
                let mut names = self.names_here();
                names.retain(|it| {
                    use Sort::{Class, Enum, Interface, Trait, Type};
                    matches!(it.sort, Class | Trait | Interface | Enum | Type)
                });
                names.extend(TYPES.iter().map(|name| kind(name)));
                names
            }
            Some(Spot::Taken(import, _)) => {
                let mut offered = self.offered(import);
                let known: HashSet<String> =
                    import.names.iter().map(|names| self.text(names.0.symbol)).collect();
                offered.retain(|it| !known.contains(&it.name));
                offered
            }
            Some(Spot::Path(_)) => self.paths_to_import(),
            Some(Spot::Declared(name)) => self.members_to_write(name),
            Some(Spot::This) | None => Vec::new(),
        };
        let mut seen = HashSet::new();
        all.retain(|it| !it.name.is_empty() && seen.insert(it.name.clone()));
        all
    }

    /// The members of something, and after them what else there could be: a class may be extended
    /// by the one that it really is, and a map can have more in it than is known.
    fn members_and_more(&self, known: Known<'a>, object: ExprId, own: Name) -> Vec<Meaning> {
        let mut members = self.members_of(known);
        let mut others = Vec::new();
        match known {
            Known::Written(..) => {
                let maps = self.file().guess_maps(self.code, self.machine, object, MAX_STEPS);
                members.extend(maps.into_iter().flat_map(|it| self.members_of(it)));
            }
            Known::Like(Value::Map(_)) => {
                others = self.all_members(own);
                others.retain(|it| it.sort != Sort::Method);
            }
            Known::Kind(_) | Known::This(_) => {
                let below = self.code.extending(known).into_iter();
                others.extend(below.flat_map(|class| self.members_of(Known::Kind(class))));
                others.iter_mut().for_each(|it| it.is_guess = true);
            }
            _ => {}
        }
        members.extend(others);
        members
    }

    /// What a tag that calls this takes.
    fn attributes(&self, callee: ExprId) -> Vec<Meaning> {
        let of = self.file().tree[callee].whole.of(self.machine.sources.text(self.file().source));
        match self.resolve(self.here, callee) {
            Some(Known::Function(function, source)) => {
                let file = self.code.files.iter().position(|file| file.source == source);
                let pattern = function.parameters.first().and_then(|it| it.pattern.as_ref());
                let Some(Target::Map { items, .. }) = pattern else { return Vec::new() };
                let taken = items.iter().map(|(key, _)| *key);
                let taken = taken.filter(|name| name.symbol != Symbol::CHILDREN);
                let named = |name: Name| Meaning {
                    at: file.and_then(|file| self.at(file, name.span)),
                    ..plain(self.text(name.symbol), Sort::Parameter, of)
                };
                taken.map(named).collect()
            }
            Some(Known::Native(native)) => {
                let known = terminal::attributes(native.name).unwrap_or_default();
                let known = known.into_iter().filter(|name| *name != "children");
                known.map(|name| plain(name.to_owned(), Sort::Parameter, of)).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Every name that can be used at the place, the nearest first.
    fn names_here(&self) -> Vec<Meaning> {
        let file = self.file();
        let around = |at: Span| {
            let functions = file.tree.functions().into_iter().map(|function| function.1);
            functions.filter(|whole| contains(*whole, at)).map(|w| w.end - w.start).min()
        };
        let own = around(self.span);
        let is_known = |binding: &&Binding| {
            let name = binding.name.span;
            // A variable begins with its declaration.
            let is_later = matches!(binding.from, From::Value(..)) && name.start > self.span.start;
            contains(binding.scope, self.span)
                && !contains(name, self.span)
                && !(is_later && around(name) == own)
        };
        let mut near: Vec<&Binding> = file.bindings.values().flatten().filter(is_known).collect();
        near.sort_by_key(|it| (it.scope.end - it.scope.start, it.name.span.start));
        let mut names: Vec<Meaning> =
            near.into_iter().map(|binding| self.binding(self.here, binding)).collect();
        // What a `*` has brought.
        for found in &self.found[self.here] {
            let is_whole =
                |import: &&Import| import.everything && import.path_span.start == found.0;
            if self.imports().any(|import| is_whole(&import)) {
                names.extend(self.offered_by(found.1));
            }
        }
        let mut builtins: Vec<Meaning> = self
            .machine
            .builtins
            .iter()
            .filter_map(|(name, value)| self.value(*name, *value))
            .collect();
        builtins.sort_by(|a, b| a.name.cmp(&b.name));
        names.extend(builtins);
        names.extend(self.names_to_import());
        names
    }

    fn imports(&self) -> impl Iterator<Item = &'a Import> {
        self.file().tree.expressions.iter().filter_map(|expression| match &expression.kind {
            ExprKind::Import(import) => Some(&**import),
            _ => None,
        })
    }

    /// Everything that would be there with one import more.
    fn names_to_import(&self) -> Vec<Meaning> {
        let mut names = Vec::new();
        for scheme in &self.machine.schemes {
            for (name, value) in &scheme.entries {
                let path = format!("{}:{name}", scheme.name);
                let whole = Some(format!("import \"{path}\";"));
                let Value::Module(module) = value else {
                    names.push(Meaning {
                        import: whole,
                        sort: Sort::Function,
                        written: format!("{name}(…)"),
                        of: path,
                        name: (*name).to_owned(),
                        ..Meaning::default()
                    });
                    continue;
                };
                names.push(Meaning { import: whole, ..self.module(*module) });
                for (name, member) in &module.members {
                    if let ModuleMember::Class(class) = member {
                        let import = format!("import {{ {} }} from \"{path}\";", class.name);
                        let known = self.maker(self.text(*name), *class, path.clone());
                        names.push(Meaning { import: Some(import), ..known });
                    }
                }
            }
        }
        for (index, file) in self.code.files.iter().enumerate() {
            if index == self.here {
                continue;
            }
            let path = self.path_to(index);
            for (outside, inside) in &file.tree.exports {
                let name = self.text(outside.symbol);
                let import = Some(format!("import {{ {name} }} from \"{path}\";"));
                let known = self.top(index, inside.symbol).unwrap_or_default();
                names.push(Meaning { name, import, ..known });
            }
        }
        names
    }

    /// What an import of another file has to say.
    fn path_to(&self, index: usize) -> String {
        let folder = self.paths[self.here].rsplit_once('/').map_or("", |parts| parts.0);
        let path = &self.paths[index];
        let near = path.strip_prefix(folder).and_then(|rest| rest.strip_prefix('/'));
        let path = near.unwrap_or(path);
        let path = path.strip_suffix(".gs").unwrap_or(path);
        if is_package(path) { format!("./{path}") } else { path.to_owned() }
    }

    fn paths_to_import(&self) -> Vec<Meaning> {
        let mut paths = Vec::new();
        for scheme in &self.machine.schemes {
            for (name, value) in &scheme.entries {
                let sort = if let Value::Module(_) = value { Sort::Module } else { Sort::Function };
                let path = format!("{}:{name}", scheme.name);
                paths.push(Meaning {
                    written: path.clone(),
                    name: path,
                    sort,
                    ..Meaning::default()
                });
            }
        }
        for index in 0..self.paths.len() {
            if index != self.here {
                paths.push(self.whole_file(index, self.path_to(index)));
            }
        }
        paths
    }

    /// What begins a member of a class, where nothing but a name is written yet.
    fn members_to_write(&self, name: Name) -> Vec<Meaning> {
        let file = self.file();
        let is_bare = |member: &Member| {
            matches!(member.kind, MemberKind::Field { name: own, value: None } if own == name)
                && member.wanted.is_none()
        };
        let mut bodies = file.classes.iter();
        let Some(body) = bodies.find(|body| body.members.iter().any(is_bare)) else {
            return Vec::new();
        };
        let mut found: Vec<Meaning> = MEMBER_WORDS.iter().map(|word| self::word(word)).collect();
        let own: HashSet<Symbol> =
            body.members.iter().filter_map(|member| Some(member.name()?.symbol)).collect();
        let mut above = body.class.and_then(|class| class.parent);
        while let Some(class) = above {
            for (index, body) in self.body_of(class) {
                for member in body.members {
                    let is_method =
                        matches!(member.kind, MemberKind::Method(_) | MemberKind::Required(_));
                    let is_new = member.name().is_some_and(|name| !own.contains(&name.symbol));
                    if is_method && is_new && !member.private {
                        found.push(self.member(index, body, member));
                    }
                }
            }
            above = class.parent;
        }
        found
    }

    // What something has

    fn members_of(&self, known: Known<'a>) -> Vec<Meaning> {
        let mut members = match known {
            Known::Class(class) => self.members_of_class(class, true),
            Known::Instance(class) | Known::Kind(class) => self.members_of_class(class, false),
            Known::This(inside) => self.members_of_class(inside.class, inside.is_static),
            Known::Module(module) => {
                let of = self.module(module).written;
                let mut members: Vec<Meaning> = Vec::new();
                for (name, member) in &module.members {
                    let text = self.text(*name);
                    members.push(match member {
                        ModuleMember::Method(native) => {
                            native_function(text, native, Sort::Function, &of)
                        }
                        ModuleMember::Class(class) => self.maker(text, *class, of.clone()),
                        ModuleMember::Part(part) => {
                            let is_class = text.starts_with(char::is_uppercase);
                            let sort = match part {
                                _ if is_class => Sort::Class,
                                Part::Host(which, name)
                                    if matches!(
                                        self.machine.known_host_part(*which, *name),
                                        Some(Value::Instance(_))
                                    ) =>
                                {
                                    Sort::Property
                                }
                                _ => Sort::Function,
                            };
                            plain(text, sort, &of)
                        }
                        _ => plain(text, Sort::Property, &of),
                    });
                }
                members
            }
            Known::File(file) => self.offered_by(Source::File(file)),
            Known::Like(value) => self.members_of_value(value),
            Known::Object(class) => {
                let method = |(name, arity): (&str, Arity)| Meaning {
                    written: call(name, arity),
                    ..plain(name.to_owned(), Sort::Method, class.name)
                };
                let methods = self.machine.host_methods(class).into_iter().map(method);
                let properties = self.machine.host_names(class, false).into_iter();
                let property = |name: &str| plain(name.to_owned(), Sort::Property, class.name);
                methods.chain(properties.map(property)).collect()
            }
            Known::Written(map, file) => {
                let mut members = self.entries(map, file);
                let methods = self.machine.methods.map.names();
                members.extend(
                    methods.map(|name| method_of_value(name, "map", self.arity(None, name))),
                );
                return members;
            }
            Known::Shaped(fields, file) => {
                let field = |(name, wanted): &(Name, Type)| {
                    let holds = self.shown(file, wanted.span);
                    let text = self.text(name.symbol);
                    Meaning {
                        written: format!("{text}: {holds}"),
                        holds,
                        about: self.above(file, name.span),
                        at: self.at(file, name.span),
                        ..plain(text, Sort::Field, "")
                    }
                };
                let methods = self.machine.methods.map.names();
                let methods =
                    methods.map(|name| method_of_value(name, "map", self.arity(None, name)));
                return fields.iter().map(field).chain(methods).collect();
            }
            Known::Function(..) | Known::Part(_) | Known::Native(_) | Known::Host(_) => Vec::new(),
        };
        // Capitals make no difference, except that classes come after everything else.
        members.sort_by_cached_key(|it| (it.sort == Sort::Class, it.name.to_lowercase()));
        members
    }

    fn arity(&self, value: Option<Value>, name: &str) -> Option<Arity> {
        let symbol = self.machine.names.find(name)?;
        match value {
            Some(value) => self.machine.methods.arity(value, symbol).map(|found| found.1),
            None => self.machine.methods.map.get(symbol).map(|found| found.arity),
        }
    }

    fn members_of_value(&self, value: Value) -> Vec<Meaning> {
        let names = self.machine.methods.names_for(value).into_iter();
        let methods = names
            .map(|name| method_of_value(name, value.type_name(), self.arity(Some(value), name)));
        let properties = library::properties_of(value).iter();
        let property = |name: &&str| plain((*name).to_owned(), Sort::Property, value.type_name());
        methods.chain(properties.map(property)).collect()
    }

    fn members_of_class(&self, class: Gc<Class>, is_static: bool) -> Vec<Meaning> {
        let mut members = Vec::new();
        let object = if is_static { Value::Class(class) } else { Value::Null };
        for (name, member) in class.table(is_static) {
            let mut can_use = [false, true].into_iter().map(|is_called| {
                self.machine.check_read(class, object, Some(*member), *name, is_called)
            });
            if *name == Symbol::CONSTRUCTOR || !can_use.any(|it| it.is_ok()) {
                continue;
            }
            members.push(self.member_of_class(class, is_static, *name, *member));
        }
        if is_static && class.is_enum() {
            for (name, arity) in [("cases", 0), ("from", 1)] {
                let of = class.body.name.to_string();
                let written = call(name, Arity(arity, arity));
                members.push(Meaning { written, ..plain(name.to_owned(), Sort::Method, &of) });
            }
        }
        if !is_static && class.table(false).get(&Symbol::TO_STRING).is_none() {
            members.push(method_of_value("toString", "", Some(Arity(0, 0))));
        }
        members
    }

    fn member_of_class(
        &self,
        class: Gc<Class>,
        is_static: bool,
        name: Symbol,
        member: ClassMember,
    ) -> Meaning {
        if let Some((file, body, member)) = self.code.declared(class, is_static, name) {
            return self.member(file, body, member);
        }
        // It is one of the library's.
        let sort = match member {
            ClassMember::Method { .. } => Sort::Method,
            ClassMember::Accessor { .. } => Sort::Property,
            _ => Sort::Field,
        };
        let text = self.text(name);
        let written = match member {
            ClassMember::Method { function, .. } if function.chunk.required == 0 => {
                format!("{text}()")
            }
            ClassMember::Method { .. } => format!("{text}(…)"),
            _ => text.clone(),
        };
        Meaning { written, ..plain(text, sort, &member.by().body.name) }
    }

    /// The members that the class around the place has written, if it could not be made.
    fn members_around(&self) -> Vec<Meaning> {
        let around = self.file().classes.iter().filter(|body| contains(body.whole, self.span));
        let body = around.min_by_key(|body| body.whole.end - body.whole.start);
        let members = body.into_iter().flat_map(|body| {
            let members = body.members.iter().filter(|member| member.name().is_some());
            members.map(|member| self.member(self.here, body, member))
        });
        let mut members: Vec<Meaning> = members.filter(|it| it.name != "constructor").collect();
        members.sort_by(|a, b| a.name.cmp(&b.name));
        members
    }

    /// Everything that is a member of something, for when nothing is known of what is asked
    /// about.
    fn all_members(&self, own: Name) -> Vec<Meaning> {
        let mut members = Vec::new();
        for (index, file) in self.code.files.iter().enumerate() {
            for body in &file.classes {
                for member in body.members {
                    if member.name().is_some() && !member.private && !member.is_static {
                        members.push(self.member(index, body, member));
                    }
                }
            }
        }
        for expression in &self.file().tree.expressions {
            let (name, sort) = match &expression.kind {
                ExprKind::Property { name, .. } => (name, Sort::Field),
                ExprKind::Method { name, .. } => (name, Sort::Method),
                _ => continue,
            };
            if name.span != own.span {
                members.push(plain(self.text(name.symbol), sort, ""));
            }
        }
        members.retain(|it| it.name != "constructor");
        members.sort_by(|a, b| a.name.cmp(&b.name));
        members.iter_mut().for_each(|it| it.is_guess = true);
        members
    }

    /// The entries of a map that is written out, and those that are put in it later.
    fn entries(&self, map: ExprId, file: usize) -> Vec<Meaning> {
        let declared = &self.code.files[file];
        let mut entries = Vec::new();
        if let ExprKind::Map(written) = &declared.tree[map].kind {
            for (key, value) in written {
                let (name, span) = match key {
                    MapKey::Name(name) => (name.symbol, name.span),
                    MapKey::Value(key) => match declared.tree[*key].kind {
                        ExprKind::String(name) => (name, declared.tree[*key].span),
                        _ => continue,
                    },
                    MapKey::Spread => continue,
                };
                entries.push(self.entry(file, name, span, *value));
            }
        }
        for put in &declared.puts {
            let is_it = |object: ExprId| matches!(self.resolve(file, object), Some(Known::Written(id, of)) if (id, of) == (map, file));
            if put.object.is_some_and(is_it) {
                entries.push(self.entry(file, put.name.symbol, put.name.span, put.value));
            }
        }
        entries
    }

    fn entry(&self, file: usize, name: Symbol, span: Span, value: ExprId) -> Meaning {
        let text = self.text(name);
        let written = match &self.code.files[file].tree[value].kind {
            ExprKind::Function(function) => format!("{text}{}", self.parameters(file, function)),
            _ => format!("{text}: {}", self.shown(file, self.code.files[file].tree[value].whole)),
        };
        let is_function = matches!(self.code.files[file].tree[value].kind, ExprKind::Function(_));
        Meaning {
            name: text,
            sort: if is_function { Sort::Method } else { Sort::Field },
            written,
            holds: self.holds(file, value),
            about: self.above(file, span),
            at: self.at(file, span),
            ..Meaning::default()
        }
    }

    /// What an import could take from what it has found.
    fn offered(&self, import: &Import) -> Vec<Meaning> {
        let mut found = self.found[self.here].iter();
        let found = found.find(|found| found.0 == import.path_span.start);
        found.map_or_else(Vec::new, |found| self.offered_by(found.1))
    }

    fn offered_by(&self, source: Source) -> Vec<Meaning> {
        match source {
            Source::Alone(_) => Vec::new(),
            Source::Module(module) => self.members_of(Known::Module(module)),
            Source::File(file) => {
                let exports = &self.code.files[file].tree.exports;
                let exported = exports.iter().map(|(outside, inside)| Meaning {
                    name: self.text(outside.symbol),
                    ..self.top(file, inside.symbol).unwrap_or_default()
                });
                exported.collect()
            }
        }
    }

    // What something is

    fn about(&self) -> Option<Meaning> {
        match self.spot()? {
            Spot::Member(object, name) => {
                let text = self.text(name.symbol);
                let members = match self.resolve(self.here, object) {
                    Some(known) => self.members_of(known),
                    None if matches!(self.file().tree[object].kind, ExprKind::This) => {
                        self.members_around()
                    }
                    None => Vec::new(),
                };
                let is_it = |it: &Meaning| it.name == text;
                members.into_iter().find(is_it).or_else(|| {
                    // It says something if only one thing has a member of that name.
                    let mut all = self.all_members(name).into_iter();
                    let mut same = all.by_ref().filter(|it| is_it(it) && it.at.is_some());
                    let only = same.next()?;
                    same.next().is_none().then_some(only)
                })
            }
            Spot::Attribute(callee, name) => {
                let text = self.text(name.symbol);
                self.attributes(callee).into_iter().find(|it| it.name == text)
            }
            Spot::Name(name, _) => self.named(name),
            Spot::Type(name) => self.named(name.symbol).or_else(|| {
                let text = self.text(name.symbol);
                TYPES.iter().find(|known| **known == text).map(|name| kind(name))
            }),
            Spot::Taken(import, name) => {
                let text = self.text(name.symbol);
                self.offered(import).into_iter().find(|it| it.name == text)
            }
            Spot::Path(import) => {
                let mut found = self.found[self.here].iter();
                match found.find(|found| found.0 == import.path_span.start)?.1 {
                    Source::Module(module) => Some(self.module(module)),
                    Source::Alone(value) => self.value(import.module_name()?, value),
                    Source::File(file) => Some(self.whole_file(file, self.path_to(file))),
                }
            }
            Spot::Declared(name) => {
                let file = self.file();
                let is_own = |own: Option<Name>| own.is_some_and(|own| own.span == name.span);
                for body in &file.classes {
                    let mut members = body.members.iter();
                    if let Some(member) = members.find(|member| is_own(member.name())) {
                        return Some(self.member(self.here, body, member));
                    }
                }
                let mut same = file.bindings.get(&name.symbol)?.iter();
                same.find(|it| it.name.span == name.span).map(|it| self.binding(self.here, it))
            }
            Spot::This => {
                let class = self.file().inside(self.span)?.class;
                let (file, body) = self.body_of(class).next()?;
                Some(self.declaration(file, body.at))
            }
        }
    }

    /// What a name stands for at the place.
    fn named(&self, name: Symbol) -> Option<Meaning> {
        let near = self.file().bindings.get(&name).into_iter().flatten();
        let near = near.filter(|binding| contains(binding.scope, self.span));
        if let Some(binding) = near.min_by_key(|it| it.scope.end - it.scope.start) {
            return Some(self.binding(self.here, binding));
        }
        let text = self.text(name);
        // A `*` has brought it.
        let file = self.file();
        if file.taken.contains_key(&name) || file.globals.known(name).is_some() {
            let offered = self.found[self.here].iter().map(|found| self.offered_by(found.1));
            if let Some(meaning) = offered.flatten().find(|it| it.name == text) {
                return Some(meaning);
            }
        }
        self.value(name, *self.machine.builtins.get(&name)?)
    }

    /// What a name at the top of a file stands for.
    fn top(&self, file: usize, name: Symbol) -> Option<Meaning> {
        let declared = &self.code.files[file];
        let top = declared.tree.body.span;
        let mut same = declared.bindings.get(&name)?.iter();
        same.find(|binding| binding.scope == top).map(|binding| self.binding(file, binding))
    }

    fn binding(&self, file: usize, binding: &Binding<'a>) -> Meaning {
        let declared = &self.code.files[file];
        let name = binding.name;
        let start = name.span.start;
        let meaning = Meaning {
            name: self.text(name.symbol),
            written: self.text(name.symbol),
            about: self.above(file, name.span),
            at: self.at(file, name.span),
            ..Meaning::default()
        };
        match binding.from {
            From::Value(value, wanted) => {
                let is_constant = declared.constants.contains(&start);
                let word = if is_constant { "const" } else { "let" };
                let (mut written, mut holds) = (format!("{word} {}", meaning.name), String::new());
                if let Some(value) = value {
                    if let ExprKind::Function(function) = &declared.tree[value].kind {
                        let written =
                            format!("{}{}", meaning.name, self.parameters(file, function));
                        let holds = self.gives(file, function);
                        return Meaning { sort: Sort::Function, written, holds, ..meaning };
                    }
                    if let Some(wanted) = wanted {
                        written += &format!(": {}", self.shown(file, wanted.span));
                    }
                    written += &format!(" = {}", self.shown(file, declared.tree[value].whole));
                    holds = self.holds(file, value);
                } else if let Some(wanted) = wanted {
                    written += &format!(": {}", self.shown(file, wanted.span));
                }
                if let Some(wanted) = wanted {
                    holds = self.shown(file, wanted.span);
                }
                if holds.is_empty()
                    && let Some(known) =
                        declared.named(self.code, self.machine, name.symbol, name.span, MAX_STEPS)
                {
                    holds = self.held(known);
                }
                let sort = if is_constant { Sort::Constant } else { Sort::Variable };
                Meaning { sort, written, holds, ..meaning }
            }
            From::Parameter(function, index) => {
                let parameter = &function.parameters[index];
                let end = parameter.wanted.as_ref().map_or(name.span.end, |it| it.span.end);
                let end = parameter.default.map_or(end, |it| declared.tree[it].whole.end);
                let known =
                    declared.named(self.code, self.machine, name.symbol, name.span, MAX_STEPS);
                let holds = match &parameter.wanted {
                    Some(wanted) => self.shown(file, wanted.span),
                    None => known.map_or_else(String::new, |known| self.held(known)),
                };
                Meaning {
                    sort: Sort::Parameter,
                    written: self.shown(file, Span { start, end }),
                    about: String::new(),
                    of: function.name.map_or_else(String::new, |name| self.text(name.symbol)),
                    holds,
                    ..meaning
                }
            }
            From::Other => {
                if let Some(function) = declared.functions.get(&start) {
                    let is_async = if function.is_async { "async " } else { "" };
                    let parameters = self.parameters(file, function);
                    let written = format!("{is_async}function {}{parameters}", meaning.name);
                    let holds = self.gives(file, function);
                    return Meaning { sort: Sort::Function, written, holds, ..meaning };
                }
                if declared.classes.iter().any(|body| body.at.span == name.span) {
                    return self.declaration(file, name);
                }
                if let Some((other, inside)) = declared.taken.get(&name.symbol) {
                    let known = self.top(*other, *inside).unwrap_or(meaning.clone());
                    return Meaning { name: meaning.name, ..known };
                }
                if let Some(other) = declared.whole.get(&name.symbol) {
                    return Meaning { ..self.whole_file(*other, meaning.name) };
                }
                if let Some(known) = declared.globals.known(name.symbol)
                    && let Some(known) = self.imported(file, name.symbol, known)
                {
                    return known;
                }
                let known =
                    declared.named(self.code, self.machine, name.symbol, name.span, MAX_STEPS);
                let holds = known.map_or_else(String::new, |known| self.held(known));
                Meaning { holds, ..meaning }
            }
        }
    }

    /// What a name is that a file has from a module.
    fn imported(&self, file: usize, name: Symbol, value: Value) -> Option<Meaning> {
        for (_, found) in &self.found[file] {
            if let Source::Module(module) = found {
                let is_it = |member: ModuleMember| match (member, value) {
                    (ModuleMember::Method(own), Value::Native(native)) => own == native,
                    (ModuleMember::Class(own), Value::Maker(class)) => own == class,
                    _ => false,
                };
                if let Some((inside, _)) = module.members.iter().find(|own| is_it(own.1)) {
                    let inside = self.text(*inside);
                    let members = self.members_of(Known::Module(*module));
                    let member = members.into_iter().find(|it| it.name == inside)?;
                    return Some(Meaning { name: self.text(name), ..member });
                }
            }
        }
        self.value(name, value)
    }

    /// What a value is that has a name of its own.
    fn value(&self, name: Symbol, value: Value) -> Option<Meaning> {
        let text = self.text(name);
        Some(match value {
            Value::Module(module) => Meaning { name: text, ..self.module(module) },
            Value::Native(native) => native_function(text, &native, Sort::Function, ""),
            Value::Class(class) => {
                let written = format!("class {}", class.body.name);
                Meaning { written, ..plain(text, Sort::Class, "") }
            }
            Value::Trait(body) => {
                let sort = match body.sort {
                    Kind::Interface => Sort::Interface,
                    Kind::Type => Sort::Type,
                    _ => Sort::Trait,
                };
                plain(text, sort, "")
            }
            Value::Maker(class) => self.maker(text, class, String::new()),
            _ => return None,
        })
    }

    fn module(&self, module: Gc<crate::value::Module>) -> Meaning {
        let mut all = self.machine.schemes.iter().flat_map(|scheme| {
            scheme.entries.iter().map(move |(name, value)| (scheme.name, *name, *value))
        });
        let found = all.find(|it| matches!(it.2, Value::Module(own) if own == module));
        let path = found.map_or_else(|| module.name.into(), |it| format!("{}:{}", it.0, it.1));
        let name = module.name.to_owned();
        Meaning { name, sort: Sort::Module, written: path, ..Meaning::default() }
    }

    fn maker(&self, name: String, class: Gc<HostClass>, of: String) -> Meaning {
        Meaning { written: format!("class {}", class.name), ..plain(name, Sort::Class, &of) }
    }

    fn whole_file(&self, file: usize, name: String) -> Meaning {
        let written = self.paths[file].clone();
        let at = Some((written.clone(), 0..0));
        let first = self.machine.sources.text(self.code.files[file].source);
        let about = below(first);
        Meaning { name, sort: Sort::File, written, about, at, ..Meaning::default() }
    }

    /// A class, trait, interface or enum, by its name.
    fn declaration(&self, file: usize, name: Name) -> Meaning {
        let declared = &self.code.files[file];
        let mut all = declared.tree.expressions.iter();
        let found = all.find_map(|expression| {
            let known = Declaration::of(&expression.kind)?;
            (known.name.span == name.span).then_some((known.sort, expression.whole))
        });
        let (kind, whole) = found.unwrap_or((Kind::Class, name.span));
        let text = whole.of(self.machine.sources.text(declared.source));
        let heading = match kind {
            // What it stands for is all there is to it.
            Kind::Type => text,
            _ => text.split('{').next().unwrap_or(text),
        };
        Meaning {
            name: self.text(name.symbol),
            sort: match kind {
                Kind::Class | Kind::Abstract => Sort::Class,
                Kind::Trait => Sort::Trait,
                Kind::Interface => Sort::Interface,
                Kind::Enum => Sort::Enum,
                Kind::Type => Sort::Type,
            },
            written: one_line(heading, MOST_SHOWN * 2),
            about: self.above(file, name.span),
            at: self.at(file, name.span),
            ..Meaning::default()
        }
    }

    /// Where a class is written, and what of.
    fn body_of(&self, class: Gc<Class>) -> impl Iterator<Item = (usize, &Body<'a>)> {
        self.code.body(class.body.at).into_iter()
    }

    fn member(&self, file: usize, body: &Body<'a>, member: &'a Member) -> Meaning {
        let Some(name) = member.name() else { return Meaning::default() };
        let declared = &self.code.files[file];
        let text = self.text(name.symbol);
        let (sort, written, mut holds) = match &member.kind {
            MemberKind::Method(function) | MemberKind::Required(function) => {
                let written = format!("{text}{}", self.parameters(file, function));
                (Sort::Method, written, self.gives(file, function))
            }
            MemberKind::Get(function) => (Sort::Property, text.clone(), self.gives(file, function)),
            MemberKind::Set(_) => (Sort::Property, text.clone(), String::new()),
            MemberKind::Case { value, .. } => {
                let end = value.map_or(name.span.end, |it| declared.tree[it].whole.end);
                let written = self.shown(file, Span { start: name.span.start, end });
                (Sort::Case, written, String::new())
            }
            MemberKind::Field { value: Some(value), .. } => {
                let end = declared.tree[*value].whole.end;
                let written = self.shown(file, Span { start: name.span.start, end });
                (Sort::Field, written, self.holds(file, *value))
            }
            _ => (Sort::Field, text.clone(), String::new()),
        };
        if let Some(wanted) = &member.wanted {
            holds = self.shown(file, wanted.span);
        }
        if holds.is_empty()
            && sort == Sort::Field
            && let Some(known) =
                declared.guess_field(self.code, self.machine, body, member, MAX_STEPS)
        {
            holds = self.held(known);
        }
        Meaning {
            name: text,
            sort,
            written,
            holds,
            about: self.above(file, name.span),
            of: self.text(body.at.symbol),
            at: self.at(file, name.span),
            ..Meaning::default()
        }
    }

    /// The parameters of a function and what it gives back, as they are written.
    fn parameters(&self, file: usize, function: &Function) -> String {
        let text = self.machine.sources.text(self.code.files[file].source);
        let end = function.body.span.start as usize;
        let start = match function.name {
            Some(name) => name.span.end as usize,
            // Whatever it is, its first parameter comes after a bracket, if there is one.
            None => {
                let first =
                    function.parameters.first().map_or(end, |it| it.name.span.start as usize);
                let before = text[..first].trim_end();
                let before = before.trim_end_matches("...").trim_end();
                if !before.ends_with('(') && function.parameters.len() == 1 {
                    return format!("({})", self.text(function.parameters[0].name.symbol));
                }
                before.len().saturating_sub(1)
            }
        };
        let written = text.get(start..end).unwrap_or("()").trim();
        let written = written.trim_end_matches("=>").trim_end().trim_end_matches(';');
        // A method without a body ends with a `;`, and one with nothing in brackets has none.
        if written.starts_with('(') { one_line(written, MOST_SHOWN * 3) } else { "()".into() }
    }

    /// What a function gives back.
    fn gives(&self, file: usize, function: &'a Function) -> String {
        if let Some(gives) = &function.gives {
            return self.shown(file, gives.span);
        }
        let known =
            self.code.files[file].guess_answer(self.code, self.machine, function, MAX_STEPS);
        known.map_or_else(String::new, |known| self.held(known))
    }

    /// What an expression comes to.
    fn holds(&self, file: usize, id: ExprId) -> String {
        match &self.code.files[file].tree[id].kind {
            ExprKind::Bool(_)
            | ExprKind::Logical(..)
            | ExprKind::Unary(crate::tree::UnaryOp::Not, _) => {
                return "boolean".into();
            }
            ExprKind::Function(_) => return "function".into(),
            ExprKind::Unary(crate::tree::UnaryOp::Negate, _) => return "number".into(),
            _ => {}
        }
        self.resolve(file, id).map_or_else(String::new, |known| self.held(known))
    }

    fn held(&self, known: Known<'a>) -> String {
        match known {
            Known::Instance(class) | Known::Kind(class) => class.body.name.to_string(),
            Known::This(inside) if !inside.is_static => inside.class.body.name.to_string(),
            Known::Object(class) => class.name.into(),
            Known::Like(value) => value.type_name().into(),
            Known::Written(..) | Known::Shaped(..) => "map".into(),
            Known::Module(_) => "module".into(),
            Known::Function(..) | Known::Part(_) | Known::Native(_) => "function".into(),
            Known::Class(_) | Known::This(_) | Known::Host(_) => "class".into(),
            Known::File(_) => String::new(),
        }
    }

    // What a call is of

    fn call(&self, at: usize) -> Option<(Meaning, usize)> {
        let source = self.file().source;
        let mut names = crate::names::Names::default();
        let mut scanner = Scanner::new(&self.machine.sources, source, &mut names);
        let mut tokens: Vec<Token> = Vec::new();
        loop {
            let token = scanner.token();
            if token.kind == TokenKind::EndOfFile || token.span.start as usize >= at {
                break;
            }
            // In the middle of a string there is an argument, and no more of them after it.
            tokens.push(token);
        }
        let (mut depth, mut count) = (0, 0);
        let mut place = tokens.len();
        let open = loop {
            place = place.checked_sub(1)?;
            match tokens[place].kind {
                TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => {
                    depth += 1;
                }
                TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace
                    if depth > 0 =>
                {
                    depth -= 1;
                }
                TokenKind::LeftBrace => return None,
                TokenKind::LeftBracket => count = 0,
                TokenKind::LeftParen => match tokens[place.checked_sub(1)?].kind {
                    TokenKind::Name | TokenKind::Super => break place,
                    kind if kind.is_keyword() => return None,
                    // Only brackets around a value.
                    _ => count = 0,
                },
                TokenKind::Comma if depth == 0 => count += 1,
                _ => {}
            }
        };
        let callee = tokens[open.checked_sub(1)?];
        if callee.kind == TokenKind::Super {
            let parent = self.file().inside(self.span)?.class.parent?;
            return Some((self.constructor(Known::Class(parent))?, count));
        }
        // Whether it is what comes after `new`.
        let mut before = open - 1;
        while before >= 2 && tokens[before - 1].kind == TokenKind::Dot {
            before -= 2;
        }
        let is_new = before > 0 && tokens[before - 1].kind == TokenKind::New;
        let there = Asked {
            span: callee.span,
            paths: self.paths.clone(),
            found: self.found.clone(),
            ..*self
        };
        let is_member = tokens[..open - 1]
            .last()
            .is_some_and(|it| matches!(it.kind, TokenKind::Dot | TokenKind::QuestionDot));
        let Some(spot) = there.spot().or_else(|| there.unread(callee, is_new && !is_member)) else {
            let dot = tokens[..open - 1].last().filter(|_| is_member && !is_new)?;
            return Some((there.member_unread(dot.span, callee.span)?, count));
        };
        if is_new {
            let known = match spot {
                Spot::Name(name, _) => {
                    let file = self.file();
                    file.named(self.code, self.machine, name, callee.span, MAX_STEPS)?
                }
                Spot::Member(object, name) => {
                    let Known::Module(module) = self.resolve(self.here, object)? else {
                        return None;
                    };
                    match module.member(name.symbol)? {
                        ModuleMember::Class(class) => Known::Host(class),
                        _ => return None,
                    }
                }
                _ => return None,
            };
            return Some((self.constructor(known)?, count));
        }
        if let Spot::Declared(_) = spot {
            return None;
        }
        let meaning = match spot {
            // It may not be in the tree.
            Spot::Name(name, _) => there.named(name)?,
            _ => there.about()?,
        };
        meaning.written.contains('(').then_some((meaning, count))
    }

    /// A call that could not be read to its end is not in the tree. A name by itself is known
    /// all the same.
    fn unread(&self, callee: Token, is_new: bool) -> Option<Spot<'a>> {
        let source = self.file().source;
        let before = self.machine.sources.text(source)[..callee.span.start as usize].trim_end();
        let name = callee.span.of(self.machine.sources.text(source));
        (!before.ends_with('.'))
            .then(|| Some(Spot::Name(self.machine.names.find(name)?, is_new)))?
    }

    /// And so is a member, by what stands before the dot.
    fn member_unread(&self, dot: Span, callee: Span) -> Option<Meaning> {
        let file = self.file();
        let ends = file.tree.expressions.iter().enumerate();
        let ends = ends.filter(|(_, it)| it.whole.end == dot.start);
        let (object, _) = ends.max_by_key(|(_, it)| it.whole.end - it.whole.start)?;
        let known = self.resolve(self.here, ExprId(object as u32))?;
        let name = callee.of(self.machine.sources.text(file.source));
        self.members_of(known).into_iter().find(|it| it.name == name)
    }

    /// What a `new` calls.
    fn constructor(&self, known: Known<'a>) -> Option<Meaning> {
        let class = match known {
            Known::Class(class) => class,
            Known::Host(class) => {
                let arity = class.arity()?;
                let written = call(class.name, arity);
                return Some(Meaning { written, ..plain(class.name.into(), Sort::Class, "") });
            }
            _ => return None,
        };
        let name = class.body.name.to_string();
        let mut above = Some(class);
        while let Some(class) = above {
            for (file, body) in self.body_of(class) {
                let is_it = |member: &&Member| {
                    member.name().is_some_and(|name| name.symbol == Symbol::CONSTRUCTOR)
                };
                if let Some(member) = body.members.iter().find(is_it) {
                    let known = self.member(file, body, member);
                    let written = known.written.replacen("constructor", &name, 1);
                    return Some(Meaning { name, written, ..known });
                }
            }
            above = class.parent;
        }
        Some(Meaning { written: format!("{name}()"), ..plain(name, Sort::Class, "") })
    }

    // What a file declares

    fn outline(&self) -> Vec<Entry> {
        let file = self.file();
        let mut entries = Vec::new();
        let range = |span: Span| span.start as usize..span.end as usize;
        for statement in &file.tree.body.statements {
            let (name, whole) = match statement {
                Stmt::Declare { target: Target::Place(Place::Name(name)), value, .. } => {
                    let end = value.map_or(name.span.end, |id| file.tree[id].whole.end);
                    (*name, Span { start: name.span.start, end })
                }
                Stmt::Expression(id) => {
                    let expression = &file.tree[*id];
                    let name = match &expression.kind {
                        ExprKind::Function(function) => function.name,
                        kind => Declaration::of(kind).map(|declared| declared.name),
                    };
                    let Some(name) = name else { continue };
                    (name, expression.whole)
                }
                _ => continue,
            };
            let mut same = file.bindings.get(&name.symbol).into_iter().flatten();
            let Some(binding) = same.find(|it| it.name.span == name.span) else { continue };
            let meaning = self.binding(self.here, binding);
            entries.push(Entry { meaning, whole: range(whole), depth: 0 });
            let Some(body) = file.classes.iter().find(|body| body.at.span == name.span) else {
                continue;
            };
            for member in body.members {
                let Some(name) = member.name() else { continue };
                if let MemberKind::Assigned(_) | MemberKind::Given(_) = member.kind {
                    continue;
                }
                let end = match &member.kind {
                    MemberKind::Field { value: Some(value), .. }
                    | MemberKind::Case { value: Some(value), .. } => file.tree[*value].whole.end,
                    _ => member.function().map_or(name.span.end, |it| it.body.span.end),
                };
                let whole = range(Span { start: name.span.start, end });
                let meaning = self.member(self.here, body, member);
                entries.push(Entry { meaning, whole, depth: 1 });
            }
        }
        entries
    }

    // Reading the source

    fn at(&self, file: usize, span: Span) -> Option<(String, Range<usize>)> {
        Some((self.paths[file].clone(), span.start as usize..span.end as usize))
    }

    fn shown(&self, file: usize, span: Span) -> String {
        let source: SourceId = self.code.files[file].source;
        one_line(span.of(self.machine.sources.text(source)), MOST_SHOWN)
    }

    /// The comment right above the line that something is in. One with an empty line under it
    /// is about more than that.
    fn above(&self, file: usize, span: Span) -> String {
        let text = self.machine.sources.text(self.code.files[file].source);
        let line = text[..span.start as usize].rfind('\n').unwrap_or(0);
        let mut lines: Vec<&str> =
            text[..line].rsplit('\n').map_while(|line| comment(line.trim())).collect();
        lines.reverse();
        lines.join("\n").trim().to_owned()
    }
}

/// The comment that a file begins with.
fn below(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map_while(|line| comment(line.trim())).collect();
    lines.join("\n").trim().to_owned()
}

fn comment(line: &str) -> Option<&str> {
    let words = line.strip_prefix("///").or_else(|| line.strip_prefix("//"))?;
    Some(words.strip_prefix(' ').unwrap_or(words))
}

/// Some code on one line, and not more of it than there is room for.
fn one_line(text: &str, most: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let text = words.join(" ");
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text,
    }
}

fn plain(name: String, sort: Sort, of: &str) -> Meaning {
    Meaning { written: name.clone(), name, sort, of: of.to_owned(), ..Meaning::default() }
}

fn word(name: &str) -> Meaning {
    plain(name.to_owned(), Sort::Word, "")
}

fn kind(name: &str) -> Meaning {
    plain(name.to_owned(), Sort::Type, "")
}

/// How something written in Rust is called, whose parameters have no names.
fn call(name: &str, arity: Arity) -> String {
    format!("{name}({})", if arity.1 == 0 { "" } else { "…" })
}

fn native_function(name: String, native: &Native, sort: Sort, of: &str) -> Meaning {
    Meaning { written: call(&name, native.arity), ..plain(name, sort, of) }
}

fn method_of_value(name: &str, of: &str, arity: Option<Arity>) -> Meaning {
    let written = call(name, arity.unwrap_or(Arity(0, 0)));
    Meaning { written, ..plain(name.to_owned(), Sort::Method, of) }
}

/// The words that can be where a value or a statement begins.
const WORDS: &[&str] = &[
    "let",
    "const",
    "if",
    "else",
    "for",
    "while",
    "function",
    "return",
    "class",
    "new",
    "this",
    "super",
    "import",
    "export",
    "true",
    "false",
    "null",
    "and",
    "or",
    "is",
    "in",
    "switch",
    "case",
    "default",
    "break",
    "continue",
    "try",
    "catch",
    "throw",
    "async",
    "await",
    "yield",
    "assert",
    "trait",
    "interface",
    "enum",
    "abstract",
];

/// Those that can begin a member.
const MEMBER_WORDS: &[&str] =
    &["constructor", "static", "private", "readonly", "get", "set", "async", "abstract", "use"];

/// The kinds of value that have a name.
const TYPES: &[&str] =
    &["string", "number", "boolean", "list", "map", "function", "date", "duration", "null"];
