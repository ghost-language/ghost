//! Importing files, and what is registered as `scheme:name`.
//!
//! An import is two instructions. The first finds the module and, if it is a
//! file that nothing has run yet, starts it as a call. The second comes after
//! that and hands over what was asked for. So a chain of imports does not use the
//! machine's own stack, and a cycle is a file that has started and not finished.

use super::Machine;
use crate::bytecode::{Chunk, ImportPlan, Op, Reg};
use crate::compiler::{self, Stars, Surroundings, Whole};
use crate::fault::{Fault, Frame, Kind};
use crate::heap::Marker;
use crate::library::{self, Args, SCHEME};
use crate::names::{Names, Symbol};
use crate::ops::fault;
use crate::parser::{self, is_package, scheme};
use crate::source::{Position, SourceId};
use crate::suggest::nearest;
use crate::tree::Tree;
use crate::value::{Gc, Globals, Key, Map, Member, Module, Outcome, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::{env, fs, io, mem, path};

/// The files of a program.
#[derive(Default)]
pub(crate) struct Files {
    /// The folder of the program itself, once it is known.
    root: PathBuf,
    /// The folder of a program that is tested, which can be in any of the folders of
    /// what it tests.
    tested: Option<PathBuf>,
    all: Vec<File>,
    by_path: HashMap<PathBuf, usize>,
    /// Which file each source is, for those that were imported.
    by_source: HashMap<SourceId, usize>,
    /// The imports being run: each file, and the path it was asked for by.
    running: Vec<(usize, Symbol)>,
}

/// A file that something has imported.
struct File {
    path: PathBuf,
    /// What was read there last.
    source: Option<SourceId>,
    state: State,
    /// What it offers: each name outside, and in the file.
    exports: Rc<[(Symbol, Symbol)]>,
}

enum State {
    /// It has to be read, for the first time or because it failed the last.
    New,
    /// It has been read, but not run.
    Read(Box<Tree>),
    Running(Gc<Globals>),
    Done(Gc<Globals>),
}

impl Files {
    /// Marks what each file that has run declares.
    pub fn trace(&self, marker: &mut Marker) {
        for file in &self.all {
            if let State::Running(globals) | State::Done(globals) = file.state {
                marker.mark(globals);
            }
        }
    }

    pub fn set_root(&mut self, root: &Path) {
        self.root = path::absolute(root).unwrap_or_else(|_| root.into());
    }

    /// Says that the program is one that tests others, and where it is, from that folder.
    pub fn set_tested(&mut self, name: Option<&str>) {
        let path = name.map(|name| self.root().join(name));
        self.tested = path.and_then(|path| Some(path.parent()?.to_owned()));
    }

    /// Whether some file is being imported.
    pub fn is_importing(&self) -> bool {
        !self.running.is_empty()
    }

    /// Takes the imports of a program that waits out of those that are being run, which are
    /// all but the first few.
    pub fn set_aside(&mut self, first: usize) -> Vec<(usize, Symbol)> {
        self.running.split_off(first)
    }

    /// Puts them back, and answers how many there were before them.
    pub fn go_on(&mut self, imports: &[(usize, Symbol)]) -> usize {
        let first = self.running.len();
        self.running.extend(imports);
        first
    }

    /// The folder of the program, which is the current one if nobody said.
    pub fn root(&mut self) -> &Path {
        if self.root.as_os_str().is_empty() {
            self.root = env::current_dir().unwrap_or_default();
        }
        &self.root
    }

    /// Makes a source count as part of the file that another one is.
    pub fn belongs_with(&mut self, source: SourceId, other: Option<SourceId>) {
        if let Some(file) = other.and_then(|other| self.by_source.get(&other)) {
            self.by_source.insert(source, *file);
        }
    }

    /// Keeps what a file declares for as long as there is a program.
    pub fn keep(&mut self, globals: Gc<Globals>) {
        let state = State::Done(globals);
        self.all.push(File { path: PathBuf::new(), source: None, state, exports: Rc::new([]) });
    }

    /// Lets go of all that [`Self::keep`] has kept.
    pub fn let_go(&mut self) {
        self.all.clear();
    }

    /// Forgets the file whose import has just failed, so that it can be tried
    /// again.
    pub fn give_up(&mut self) {
        if let Some((file, _)) = self.running.pop() {
            self.all[file].state = State::New;
        }
    }

    /// The same, for all that were running when a program was cut short.
    pub fn forget_unfinished(&mut self) {
        while !self.running.is_empty() {
            self.give_up();
        }
    }

    /// The file an import means: the one next to the file importing it, or
    /// otherwise the one that would be next to the program.
    fn find(&mut self, from: Option<SourceId>, name: &str) -> Option<usize> {
        if is_package(name) {
            return None;
        }
        self.root();
        let importer = from.and_then(|source| self.by_source.get(&source));
        let importer = importer.map(|file| self.all[*file].path.as_path());
        let own = self.tested.as_deref().unwrap_or(&self.root);
        let folder = importer.and_then(Path::parent).unwrap_or(own);
        let near = place(folder, name);
        let far = place(&self.root, name);
        // In `ui/text.gs`, `import "text"` can only mean the other one.
        let itself = importer == Some(near.as_path());
        let order = if itself { [far, near] } else { [near, far] };
        // Which folder is that of the program being tested nobody has said, so it is the
        // nearest one that has the file.
        let around = self.tested.iter().flat_map(|_| folder.ancestors().skip(1));
        let around = around.take_while(|folder| folder.starts_with(&self.root));
        let mut paths = order.into_iter().chain(around.map(|folder| place(folder, name)));
        let path = paths.find(|path| path.is_file())?;
        Some(*self.by_path.entry(path.clone()).or_insert_with(|| {
            self.all.push(File { path, source: None, state: State::New, exports: Rc::new([]) });
            self.all.len() - 1
        }))
    }

    /// The files that have run, with what they declare and what was read there last.
    pub fn done(&self) -> impl Iterator<Item = (usize, SourceId, Gc<Globals>)> {
        self.all.iter().enumerate().filter_map(|(index, file)| match file.state {
            State::Done(globals) => Some((index, file.source?, globals)),
            _ => None,
        })
    }

    /// The file that some code imports by a name, if it has run.
    pub fn found(&mut self, from: SourceId, name: &str) -> Option<usize> {
        let file = self.find(Some(from), name)?;
        matches!(self.all[file].state, State::Done(_)).then_some(file)
    }

    /// Says that a file now says something else, which is about to be read.
    pub fn is_now(&mut self, file: usize, source: SourceId) {
        self.by_source.insert(source, file);
    }

    /// The same, once it is known to be right.
    pub fn becomes(&mut self, file: usize, source: SourceId, exports: Rc<[(Symbol, Symbol)]>) {
        (self.all[file].source, self.all[file].exports) = (Some(source), exports);
    }

    /// How reports refer to a file: from the folder of the program.
    fn name(&self, file: usize) -> String {
        let path = &self.all[file].path;
        path.strip_prefix(&self.root).unwrap_or(path).to_string_lossy().replace('\\', "/")
    }
}

/// Where a module would be if its name is counted from a folder.
pub(crate) fn place(folder: &Path, name: &str) -> PathBuf {
    let mut path = folder.to_path_buf();
    for part in format!("{name}.gs").split(['/', path::MAIN_SEPARATOR]) {
        match part {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            _ => path.push(part),
        }
    }
    path
}

impl Machine {
    /// Reads a program and compiles it.
    pub fn compile_program(
        &mut self,
        name: &str,
        text: &str,
    ) -> Result<(Rc<Chunk>, Gc<Globals>), Vec<Fault>> {
        let source = self.sources.add(name, text);
        let tree = parser::parse(&self.sources, source, &mut self.names)?;
        let globals = self.heap.add(Globals::default());
        let chunk = self.compile_file(&tree, globals).map_err(|fault| vec![*fault])?;
        Ok((chunk, globals))
    }

    /// Reads some text to run after the last program, with what that declared.
    pub fn compile_text(
        &mut self,
        name: &str,
        text: &str,
    ) -> Result<(Rc<Chunk>, Gc<Globals>), Vec<Fault>> {
        let source = self.sources.add(name, text);
        let tree = parser::parse(&self.sources, source, &mut self.names)?;
        let globals = match self.session {
            Some(globals) => globals,
            None => *self.session.insert(self.heap.add(Globals::default())),
        };
        let chunk = self
            .compile(&tree, Whole::Text, globals, Rc::default())
            .map_err(|fault| vec![*fault])?;
        Ok((chunk, globals))
    }

    /// Runs a part of Ghost that is written in Ghost, and answers what it calls
    /// `name`. Besides the language it can use only `builtins`.
    pub fn run_hidden(
        &mut self,
        name: &str,
        text: &str,
        builtins: &HashMap<Symbol, Value>,
    ) -> Value {
        let (chunk, globals) = self.compile_hidden(name, text, builtins);
        self.execute(chunk, globals).expect("nothing in it fails, or waits");
        self.hidden(name, globals)
    }

    /// The same while a program is running, which only its being stopped can prevent.
    pub fn run_hidden_inside(
        &mut self,
        name: &str,
        text: &str,
        builtins: &HashMap<Symbol, Value>,
    ) -> Outcome {
        let (chunk, globals) = self.compile_hidden(name, text, builtins);
        let file = self.file(chunk, globals);
        let nothing = Args { name: "import", start: self.above(), count: 0 };
        self.call(nothing, Value::Function(file), &[])?;
        Ok(self.hidden(name, globals))
    }

    /// Runs what a host has written in Ghost, and answers what that declares.
    pub fn run_written(
        &mut self,
        name: &str,
        text: &str,
        builtins: &HashMap<Symbol, Value>,
    ) -> Outcome<Gc<Globals>> {
        let (chunk, globals) = self.compile_hidden(name, text, builtins);
        let file = self.file(chunk, globals);
        let nothing = Args { name: "import", start: self.above(), count: 0 };
        self.call(nothing, Value::Function(file), &[])?;
        Ok(globals)
    }

    /// Imports a file for a function of the host's, and answers what it offers as `name`.
    pub fn import_for_host(&mut self, caller: Args, path: &str, name: &str) -> Outcome {
        let file = self.files.find(None, path).ok_or_else(|| not_found(path))?;
        let asked = self.names.intern(path);
        let globals = match self.files.all[file].state {
            State::Done(globals) => globals,
            State::Running(_) => {
                let message = format!("module `{path}` is still being imported");
                return Err(fault(Kind::Import, message));
            }
            State::New | State::Read(_) => self.run_for_host(caller, file, asked)?,
        };
        let exports = self.files.all[file].exports.clone();
        let value = |name: Symbol| {
            let place = globals.find(name)?;
            globals.is_set(place).then(|| globals.get(place))
        };
        let wanted = self.names.intern(name);
        let found = exports.iter().find(|export| export.0 == wanted);
        found.and_then(|export| value(export.1)).ok_or_else(|| match value(wanted) {
            Some(_) => kept_private(&self.names, asked, wanted),
            None => self.not_offered(asked, wanted, exports.iter().map(|export| export.0)),
        })
    }

    fn run_for_host(&mut self, caller: Args, file: usize, asked: Symbol) -> Outcome<Gc<Globals>> {
        self.read_file(file, &self.names.shared(asked))?;
        let State::Read(tree) = mem::replace(&mut self.files.all[file].state, State::New) else {
            unreachable!("it was read just now")
        };
        let globals = self.heap.add(Globals::default());
        let chunk = self.compile_file(&tree, globals)?;
        let function = self.file(chunk, globals);
        self.files.all[file].state = State::Running(globals);
        self.files.running.push((file, asked));
        let outcome = self.call(caller, Value::Function(function), &[]);
        let outcome = outcome.and_then(|answer| self.wait_here(caller, answer));
        if outcome.is_err() {
            self.files.give_up();
        }
        outcome?;
        self.files.running.pop();
        self.files.all[file].state = State::Done(globals);
        Ok(globals)
    }

    fn hidden(&self, name: &str, globals: Gc<Globals>) -> Value {
        let place = self.names.find(name).and_then(|name| globals.find(name));
        // SAFETY: that is one of its places.
        unsafe { *globals.at(place.expect("it is declared")) }
    }

    fn compile_hidden(
        &mut self,
        name: &str,
        text: &str,
        builtins: &HashMap<Symbol, Value>,
    ) -> (Rc<Chunk>, Gc<Globals>) {
        let source = self.sources.add(name, text);
        let tree = parser::parse(&self.sources, source, &mut self.names);
        let globals = self.heap.add(Globals::default());
        let around = Surroundings {
            names: &self.names,
            heap: &mut self.heap,
            builtins,
            strings: &mut self.strings,
            stars: &Stars::default(),
            outside: Rc::default(),
            is_hidden: true,
            findings: None,
        };
        let chunk = compiler::compile(&tree.expect("it is right"), Whole::File, &globals, around);
        (chunk.expect("it is right"), globals)
    }

    pub(super) fn compile_file(&mut self, tree: &Tree, globals: Gc<Globals>) -> Outcome<Rc<Chunk>> {
        self.compile(tree, Whole::File, globals, Rc::default())
    }

    pub(super) fn compile(
        &mut self,
        tree: &Tree,
        whole: Whole<'_>,
        globals: Gc<Globals>,
        outside: Rc<[Position]>,
    ) -> Outcome<Rc<Chunk>> {
        let mut stars = Stars::default();
        for path in &tree.stars {
            // Anything wrong is reported when the import runs.
            if let Ok(names) = self.offered(tree.source, *path) {
                stars.insert(*path, names);
            }
        }
        let around = Surroundings {
            names: &self.names,
            heap: &mut self.heap,
            builtins: &self.builtins,
            strings: &mut self.strings,
            stars: &stars,
            outside,
            is_hidden: false,
            findings: None,
        };
        compiler::compile(tree, whole, &globals, around)
    }

    /// The names that `import *` would bring in, without running anything.
    pub(super) fn offered(&mut self, from: SourceId, path: Symbol) -> Outcome<Vec<Symbol>> {
        let text = self.names.shared(path);
        if let Some((scheme, name)) = scheme(&text) {
            let module = self.registered_module(scheme, name)?;
            return Ok(module.members.iter().map(|member| member.0).collect());
        }
        let file = self.files.find(Some(from), &text).ok_or_else(|| not_found(&text))?;
        self.read_file(file, &text)?;
        Ok(self.files.all[file].exports.iter().map(|names| names.0).collect())
    }

    /// Reads a file, unless that has been done.
    fn read_file(&mut self, file: usize, asked: &str) -> Outcome<()> {
        if !matches!(self.files.all[file].state, State::New) {
            return Ok(());
        }
        let text = fs::read(&self.files.all[file].path).map_err(|why| {
            fault(Kind::System, format!("could not read module `{asked}`: {}", reason(&why)))
        })?;
        let text = String::from_utf8_lossy(&text);
        let source = self.sources.add(self.files.name(file), text);
        let tree = parser::parse(&self.sources, source, &mut self.names)
            .map_err(|faults| Box::new(faults.into_iter().next().expect("there was a fault")))?;
        self.files.by_source.insert(source, file);
        let found = &mut self.files.all[file];
        found.source = Some(source);
        found.exports = compiler::exports(&tree).into();
        found.state = State::Read(Box::new(tree));
        Ok(())
    }

    /// Finds a module, leaving which one it is in the first register. A file that
    /// has not run is started, just after it.
    #[inline(never)]
    pub(super) fn import(&mut self, first: Reg, index: u32) -> Outcome<()> {
        let function = self.frames[self.frames.len() - 1].function;
        let chunk = &function.chunk;
        let plan = &chunk.imports[index as usize];
        let asked = self.names.shared(plan.path);
        if let Some((scheme, name)) = scheme(&asked) {
            let found = if plan.whole {
                self.registered(scheme, name)?
            } else {
                Value::Module(self.registered_module(scheme, name)?)
            };
            self.set(first, found);
            return Ok(());
        }

        let file = self.files.find(chunk.source, &asked).ok_or_else(|| not_found(&asked))?;
        self.set(first, Value::Integer(file as i64));
        match self.files.all[file].state {
            State::Done(_) => return Ok(()),
            State::Running(_) => return Err(self.circular(plan, &asked)),
            State::New | State::Read(_) => {}
        }
        let started = self.read_file(file, &asked).and_then(|()| {
            let State::Read(tree) = mem::replace(&mut self.files.all[file].state, State::New)
            else {
                unreachable!("it was read just now")
            };
            let globals = self.heap.add(Globals::default());
            Ok((self.compile_file(&tree, globals)?, globals))
        });
        let (chunk, globals) = started.map_err(|fault| self.failed_import(fault))?;
        let function = self.file(chunk, globals);
        let base = self.base() + first as usize + 1;
        self.enter::<false>(function, base, 0)?;
        self.files.all[file].state = State::Running(globals);
        self.files.running.push((file, plan.path));
        Ok(())
    }

    /// Notes in a fault inside a file that has not started which import it came
    /// through. One that has gets this from the calls in progress.
    fn failed_import(&self, fault: Box<Fault>) -> Box<Fault> {
        if fault.position.is_none() {
            return fault;
        }
        let frame = Frame::new(self.importing(), self.position());
        Box::new(fault.with_frame(frame))
    }

    /// What reports call the import that the call on top has got to, if it has.
    pub(super) fn importing(&self) -> Option<String> {
        let frame = self.frames.last()?;
        let chunk = &frame.function.chunk;
        // SAFETY: as for `position`.
        let next = unsafe { frame.pc.offset_from(chunk.code.as_ptr()) } as usize;
        let Op::Import(_, index) = *chunk.code.get(next.checked_sub(1)?)? else { return None };
        let path = self.names.text(chunk.imports[index as usize].path);
        Some(format!("import of `{path}`"))
    }

    #[cold]
    fn circular(&self, plan: &ImportPlan, asked: &str) -> Box<Fault> {
        let effect = if plan.whole {
            "it can't be bound to a name yet"
        } else {
            "nothing can be taken from it yet"
        };
        let message = format!("module `{asked}` is still being imported, so {effect}");
        let paths = self.files.running.iter().map(|file| self.names.text(file.1));
        let cycle: Vec<_> = paths.chain([asked]).collect();
        let help = format!("this is a circular import: {}", cycle.join(" imports "));
        Box::new(Fault::new(Kind::Import, message).with_help(help))
    }

    /// Fills in the registers of an import whose module has been found.
    #[inline(never)]
    pub(super) fn imported(&mut self, first: Reg, index: u32) -> Outcome<()> {
        let function = self.frames[self.frames.len() - 1].function;
        let plan = &function.chunk.imports[index as usize];
        match self.get(first) {
            Value::Integer(file) => self.take_from_file(first, file as usize, plan),
            Value::Module(module) => self.take_from_module(first, module, plan),
            _ if plan.names.is_empty() && !plan.everything => Ok(()),
            _ => Err(nothing_to_take(self.names.text(plan.path))),
        }
    }

    fn take_from_file(&mut self, first: Reg, file: usize, plan: &ImportPlan) -> Outcome<()> {
        let globals = match self.files.all[file].state {
            State::Done(globals) => globals,
            State::Running(globals) => {
                self.files.running.pop();
                self.files.all[file].state = State::Done(globals);
                globals
            }
            State::New | State::Read(_) => unreachable!("the file has run"),
        };
        let exports = self.files.all[file].exports.clone();
        let value = |name: Symbol| {
            let place = globals.find(name)?;
            globals.is_set(place).then(|| globals.get(place))
        };
        let offered = |name: Symbol| {
            exports.iter().find(|export| export.0 == name).and_then(|export| value(export.1))
        };
        if plan.whole {
            let module = self.heap.add(Map::default());
            for (outside, name) in exports.iter() {
                if let Some(value) = value(*name) {
                    let key = self.strings.get(*outside, &self.names, &mut self.heap);
                    let key = Key::new(key).expect("a string is a key");
                    module.set(&mut self.heap, key, value);
                }
            }
            self.set(first, Value::Map(module));
        }
        for (index, name) in plan.names.iter().enumerate() {
            let value = match offered(*name) {
                Some(value) => value,
                None if plan.everything => Value::Unset,
                None => {
                    let known = exports.iter().map(|export| export.0);
                    let known = known.filter(|name| offered(*name).is_some());
                    let fault = self.not_offered(plan.path, *name, known);
                    return Err(match value(*name) {
                        Some(_) => kept_private(&self.names, plan.path, *name),
                        None => fault,
                    });
                }
            };
            self.set(first + 1 + index as Reg, value);
        }
        if plan.everything && exports.iter().any(|export| !plan.names.contains(&export.0)) {
            let path = self.names.text(plan.path);
            let message = format!("`{path}` was not there to read before this file began");
            let help = "`import *` has to know the names by then; name what is needed instead";
            return Err(Box::new(Fault::new(Kind::Import, message).with_help(help)));
        }
        Ok(())
    }

    fn take_from_module(
        &mut self,
        first: Reg,
        module: Gc<Module>,
        plan: &ImportPlan,
    ) -> Outcome<()> {
        for (index, name) in plan.names.iter().enumerate() {
            let value = match module.member(*name) {
                Some(Member::Method(native)) => Value::Native(native),
                Some(Member::Property(get)) => get(self)?,
                Some(Member::Part(part)) => part.get(self)?,
                Some(Member::Host(get)) => self.read_from_host(get)?,
                Some(Member::Class(class)) => Value::Maker(class),
                None => {
                    let known = module.members.iter().map(|member| member.0);
                    let path = self.names.intern(module.name);
                    return Err(self.not_offered(path, *name, known));
                }
            };
            self.set(first + 1 + index as Reg, value);
        }
        Ok(())
    }

    #[cold]
    pub(super) fn not_offered(
        &self,
        module: Symbol,
        name: Symbol,
        known: impl Iterator<Item = Symbol>,
    ) -> Box<Fault> {
        let (module, name) = (self.names.text(module), self.names.text(name));
        let message = format!("module `{module}` does not define `{name}`");
        let meant = nearest(name, known.map(|name| self.names.text(name)));
        let fault = Fault::new(Kind::Import, message);
        if let Some(help) = library::moved(module, name) {
            return Box::new(fault.with_help(help));
        }
        Box::new(match meant {
            Some(meant) => fault.meaning(meant),
            None if name == module && library::MODULES.contains(&name) => {
                fault.with_help(format!("for the whole module write `import \"{SCHEME}:{name}\"`"))
            }
            None => fault,
        })
    }

    /// What is registered as `scheme:name`: a module, or a function by itself.
    pub(super) fn registered(&self, scheme: &str, name: &str) -> Outcome {
        self.look_up(scheme, name, "module or function", |_| true).map_err(|(fault, meant)| {
            hint(fault, meant, |meant| format!("import \"{scheme}:{meant}\""))
        })
    }

    pub(super) fn registered_module(&self, scheme: &str, name: &str) -> Outcome<Gc<Module>> {
        let found = self
            .look_up(scheme, name, "module", |value| matches!(value, Value::Module(_)))
            .map_err(|(fault, meant)| {
                hint(fault, meant, |meant| format!("import {{ ... }} from \"{scheme}:{meant}\""))
            })?;
        match found {
            Value::Module(module) => Ok(module),
            _ => {
                let help = format!("import it directly: `import \"{scheme}:{name}\"`");
                Err(Box::new(standalone(scheme, name).with_help(help)))
            }
        }
    }

    /// Looks up `scheme:name`, answering what was probably meant if it is not
    /// there. `offer` says what is worth suggesting.
    fn look_up(
        &self,
        scheme: &str,
        name: &str,
        what: &str,
        offer: impl Fn(Value) -> bool,
    ) -> Result<Value, (Box<Fault>, Option<&str>)> {
        let Some(known) = self.schemes.iter().find(|known| known.name == scheme) else {
            let message = format!("no scheme named `{scheme}:` is registered");
            let meant = nearest(scheme, self.schemes.iter().map(|known| known.name));
            let fault = Fault::new(Kind::Import, message);
            let fault = match meant {
                Some(meant) => fault.meaning(&format!("{meant}:")),
                None => fault,
            };
            return Err((Box::new(fault), None));
        };
        if let Some(entry) = known.entries.iter().find(|entry| entry.0 == name) {
            return Ok(entry.1);
        }
        if scheme == SCHEME && library::MODULES.contains(&name) {
            let message = format!("`{scheme}:{name}` is not part of this build of Ghost");
            return Err((fault(Kind::Import, message), None));
        }
        let message = format!("no {what} named `{name}` registered under `{scheme}:`");
        let offered = known.entries.iter().filter(|entry| offer(entry.1)).map(|entry| entry.0);
        Err((fault(Kind::Import, message), nearest(name, offered)))
    }
}

fn hint(mut fault: Box<Fault>, meant: Option<&str>, import: impl Fn(&str) -> String) -> Box<Fault> {
    if let Some(meant) = meant {
        fault.help = Some(format!("did you mean `{}`?", import(meant)));
    }
    fault
}

/// For a name that a file has and does not offer.
#[cold]
pub(super) fn kept_private(names: &Names, module: Symbol, name: Symbol) -> Box<Fault> {
    let (module, name) = (names.text(module), names.text(name));
    let message = format!("module `{module}` does not export `{name}`");
    let help = format!("if it is meant for others, add `export {{ {name} }}` to that file");
    Box::new(Fault::new(Kind::Import, message).with_help(help))
}

/// For names that are asked of a function which is registered by itself.
#[cold]
pub(super) fn nothing_to_take(path: &str) -> Box<Fault> {
    let (scheme, name) = scheme(path).expect("only those have functions");
    let help = "a standalone function has nothing to import by name";
    Box::new(standalone(scheme, name).with_help(help))
}

fn standalone(scheme: &str, name: &str) -> Fault {
    let message = format!("`{name}` is a standalone function under `{scheme}:`, not a module");
    Fault::new(Kind::Import, message)
}

pub(super) fn not_found(name: &str) -> Box<Fault> {
    if is_package(name) {
        let message =
            "a path that begins with `@` is kept for packages, which Ghost can't install yet";
        let help = format!("write `./{name}` for a file of your own");
        return Box::new(Fault::new(Kind::Import, message).with_help(help));
    }
    let message = format!("no module found at `{name}.gs`");
    let help = match name.strip_suffix(".gs") {
        Some(name) => format!("leave out `.gs`: write `{name}`"),
        None => "modules are looked for next to the file importing them".into(),
    };
    Box::new(Fault::new(Kind::Import, message).with_help(help))
}

/// Why something could not be read, without the number the system gives it.
pub(crate) fn reason(why: &io::Error) -> String {
    use io::ErrorKind::*;
    // Windows has its own words for these, and a program reads the same anywhere.
    if cfg!(windows) {
        match why.kind() {
            NotFound => return "no such file or directory".into(),
            PermissionDenied => return "permission denied".into(),
            AlreadyExists => return "file exists".into(),
            NotADirectory => return "not a directory".into(),
            IsADirectory => return "is a directory".into(),
            DirectoryNotEmpty => return "directory not empty".into(),
            AddrInUse => return "address already in use".into(),
            _ => {}
        }
    }
    let text = why.to_string();
    let text = text.split(" (os error").next().unwrap_or(&text).trim_end_matches('.');
    let mut rest = text.chars();
    rest.next().map(|first| first.to_lowercase().chain(rest).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_names_are_counted_from_a_folder() {
        for (name, want) in [
            ("a", "/game/ui/a.gs"),
            ("./a", "/game/ui/a.gs"),
            ("../a", "/game/a.gs"),
            ("/b//c", "/game/ui/b/c.gs"),
            ("../../../a", "/a.gs"),
        ] {
            assert_eq!(place(Path::new("/game/ui"), name), Path::new(want), "{name}");
        }
    }
}
