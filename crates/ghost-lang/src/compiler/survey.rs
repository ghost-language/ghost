//! What each block declares, found before any code is generated.
//!
//! A name means the same in the whole of the block that declares it, and one that
//! a closure uses has to be kept where both can reach it. Neither can be known
//! while reading the block from the top, so this looks through the whole tree
//! once. Blocks are numbered in the order they are met, and the compiler has to
//! meet them in the same order.

use super::Stars;
use super::class::Declaration;
use crate::bytecode::WrittenType;
use crate::names::Symbol;
use crate::source::Span;
use crate::tree::{
    Block, ExprId, ExprKind, Function, Member, Name, Place, Stmt, Target, Tree, Type,
};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Whether a variable has a value when its block begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Given {
    No,
    /// A parameter with a default, until that has been filled in.
    Sometimes,
    /// Any other parameter, or a loop's variable.
    Always,
}

/// A name a block declares.
#[derive(Clone, Debug)]
pub(super) struct Declared {
    pub name: Symbol,
    pub given: Given,
    /// Declared somewhere that may be passed over, such as one side of `? :`.
    pub uncertain: bool,
    /// Used by a function inside this one.
    pub shared: bool,
    /// Made with `const`.
    pub constant: bool,
    /// What it has to be, if that is written.
    pub wanted: Option<Rc<WrittenType>>,
    /// Made with `let` or `const`, so that nothing else can be.
    once: bool,
}

#[derive(Debug, Default)]
pub(super) struct SurveyedScope {
    pub names: Vec<Declared>,
    outer: Option<usize>,
    /// Whether this is a function's outermost block.
    is_function: bool,
    /// Whether it is that of one which runs text, and so may use any variable
    /// that it can see.
    pub sees_everything: bool,
}

#[derive(Debug, Default)]
pub(super) struct Survey {
    /// The first is the file itself.
    pub scopes: Vec<SurveyedScope>,
    /// Whether anything in the program seems to run text, which can use names that
    /// are nowhere in the program.
    pub runs_text: bool,
    /// What is declared twice in one block and may not be.
    pub twice: Vec<(Symbol, Span)>,
    /// For each expression, whether working it out may assign to a variable.
    assigns: Vec<bool>,
    /// The names of what has members, and of everything else that a type could name.
    classes: HashSet<Symbol>,
    others: HashSet<Symbol>,
}

impl Survey {
    /// Looks through a tree. `stars` is what each `import *` in it declares.
    pub fn of(tree: &Tree, stars: &Stars) -> Survey {
        let mut surveyor = Surveyor {
            tree,
            stars,
            survey: Survey {
                scopes: Vec::new(),
                runs_text: false,
                twice: Vec::new(),
                assigns: vec![false; tree.expressions.len()],
                classes: HashSet::new(),
                others: HashSet::new(),
            },
            looks_around: Vec::new(),
            declared: HashMap::new(),
            uses: Vec::new(),
            types: Vec::new(),
            scope: 0,
            uncertain: false,
        };
        surveyor.open(true);
        surveyor.block(&tree.body);
        surveyor.finish()
    }

    pub fn assigns(&self, id: ExprId) -> bool {
        self.assigns[id.0 as usize]
    }

    /// Whether a name can only be that of a class, a trait, an interface or an enum.
    pub fn is_class(&self, name: Symbol) -> bool {
        self.classes.contains(&name) && !self.others.contains(&name)
    }
}

/// Whether something of this name may be `ghost.execute` or `ghost.identifiers`,
/// which use names that the program does not mention there. Which it is cannot be
/// known, and nothing goes wrong if it is something else.
fn looks_around(name: Symbol) -> bool {
    matches!(name, Symbol::EXECUTE | Symbol::IDENTIFIERS)
}

struct Surveyor<'a> {
    tree: &'a Tree,
    stars: &'a Stars,
    survey: Survey,
    /// Where each name of each scope is in the scope's list.
    declared: HashMap<(usize, Symbol), usize>,
    /// What the functions of [`looks_around`] are called here, if a name of its
    /// own was given to one.
    looks_around: Vec<Symbol>,
    /// The names that functions use, and the scopes they use them in.
    uses: Vec<(Symbol, usize)>,
    /// The same for the types that functions name, with the scopes around those.
    types: Vec<(Symbol, usize)>,
    scope: usize,
    /// Whether what is being read may be passed over within its block.
    uncertain: bool,
}

impl Surveyor<'_> {
    fn open(&mut self, is_function: bool) -> (usize, bool) {
        let before = (self.scope, std::mem::replace(&mut self.uncertain, false));
        let outer = (!self.survey.scopes.is_empty()).then_some(self.scope);
        self.scope = self.survey.scopes.len();
        let scope = SurveyedScope { outer, is_function, ..SurveyedScope::default() };
        self.survey.scopes.push(scope);
        before
    }

    fn close(&mut self, before: (usize, bool)) {
        (self.scope, self.uncertain) = before;
    }

    /// Declares what `let` or `const` makes.
    fn make(&mut self, name: Name, constant: bool, wanted: Option<&Type>) {
        if self.declared.contains_key(&(self.scope, name.symbol)) {
            self.survey.twice.push((name.symbol, name.span));
        }
        self.declare(name.symbol, Given::No);
        let index = self.declared[&(self.scope, name.symbol)];
        let made = &mut self.survey.scopes[self.scope].names[index];
        (made.constant, made.once) = (constant, true);
        self.hold(name, wanted);
    }

    /// Notes what a variable has to be.
    fn hold(&mut self, name: Name, wanted: Option<&Type>) {
        let source = self.tree.source;
        let wanted = wanted.map(|wanted| Rc::new(WrittenType { wanted: wanted.clone(), source }));
        let index = self.declared[&(self.scope, name.symbol)];
        self.survey.scopes[self.scope].names[index].wanted = wanted;
        self.survey.others.insert(name.symbol);
    }

    /// Declares a function, a class, a trait or something imported.
    fn define(&mut self, name: Symbol, span: Span, is_class: bool) {
        let sorts = &mut self.survey;
        let sort = if is_class { &mut sorts.classes } else { &mut sorts.others };
        sort.insert(name);
        let known = self.declared.get(&(self.scope, name));
        if known.is_some_and(|index| self.survey.scopes[self.scope].names[*index].once) {
            self.survey.twice.push((name, span));
        }
        self.declare(name, Given::No);
    }

    fn declare(&mut self, name: Symbol, given: Given) {
        let names = &mut self.survey.scopes[self.scope].names;
        let index = *self.declared.entry((self.scope, name)).or_insert_with(|| {
            names.push(Declared {
                name,
                given,
                uncertain: false,
                shared: false,
                constant: false,
                wanted: None,
                once: false,
            });
            names.len() - 1
        });
        names[index].uncertain |= self.uncertain;
    }

    fn declare_loop(&mut self, name: Name, constant: bool, wanted: Option<&Type>) {
        self.declare(name.symbol, Given::Always);
        let index = self.declared[&(self.scope, name.symbol)];
        self.survey.scopes[self.scope].names[index].constant = constant;
        self.refer_type(wanted);
        self.hold(name, wanted);
    }

    fn refer(&mut self, name: Symbol) {
        self.uses.push((name, self.scope));
    }

    /// Notes that something here seems to run text.
    fn run_text(&mut self) {
        self.survey.runs_text = true;
        let mut scope = self.scope;
        while let (false, Some(outer)) =
            (self.survey.scopes[scope].is_function, self.survey.scopes[scope].outer)
        {
            scope = outer;
        }
        self.survey.scopes[scope].sees_everything = true;
    }

    /// Works out which variables are shared, now that every declaration is known.
    fn finish(mut self) -> Survey {
        let uses = std::mem::take(&mut self.uses).into_iter().map(|used| (used, false));
        let types = std::mem::take(&mut self.types).into_iter().map(|used| (used, true));
        for ((name, scope), is_type) in uses.chain(types) {
            let mut inside = Some(scope);
            let mut crossed = is_type;
            while let Some(scope) = inside {
                let is_function = self.survey.scopes[scope].is_function;
                if let Some(&index) = self.declared.get(&(scope, name)) {
                    let found = &mut self.survey.scopes[scope].names[index];
                    found.shared |= crossed;
                    break;
                }
                crossed |= is_function;
                inside = self.survey.scopes[scope].outer;
            }
        }
        for scope in 0..self.survey.scopes.len() {
            let mut outside = self.survey.scopes[scope].outer;
            while let (true, Some(scope)) = (self.survey.scopes[scope].sees_everything, outside) {
                self.survey.scopes[scope].names.iter_mut().for_each(|name| name.shared = true);
                outside = self.survey.scopes[scope].outer;
            }
        }
        self.survey
    }

    fn block(&mut self, block: &Block) -> bool {
        let mut assigns = false;
        for statement in &block.statements {
            assigns |= self.statement(statement);
        }
        assigns
    }

    fn scoped_block(&mut self, block: &Block) {
        let before = self.open(false);
        self.block(block);
        self.close(before);
    }

    fn statement(&mut self, statement: &Stmt) -> bool {
        match statement {
            Stmt::Expression(id) => self.expression(*id),
            Stmt::Declare { target, value, constant, wanted } => {
                self.refer_type(wanted.as_ref());
                if let Some(value) = value {
                    self.expression(*value);
                }
                // That of a pattern is about the whole value.
                let own = wanted.as_ref().filter(|_| matches!(target, Target::Place(_)));
                target.names().into_iter().for_each(|name| self.make(name, *constant, own));
                self.defaults(target);
                true
            }
            Stmt::Assign { target, value, .. } => {
                match target {
                    Target::Place(place) => {
                        self.place(place);
                    }
                    _ => target.names().iter().for_each(|name| self.refer(name.symbol)),
                }
                self.expression(*value);
                true
            }
            Stmt::Compound { target, value, .. } => {
                self.place(target);
                self.expression(*value);
                true
            }
            Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
                value.is_some_and(|value| self.expression(value))
            }
            Stmt::Assert(condition) => self.expression(*condition),
        }
    }

    /// Reads what the names of a pattern are instead of null.
    fn defaults(&mut self, target: &Target) {
        for value in target.items().iter().filter_map(|item| item.default) {
            self.maybe(value);
        }
    }

    fn place(&mut self, place: &Place) -> bool {
        match *place {
            Place::Name(name) => {
                self.refer(name.symbol);
                true
            }
            Place::Property { object, .. } => self.expression(object),
            Place::Index { object, index, .. } => {
                let object = self.expression(object);
                self.expression(index) | object
            }
        }
    }

    /// Reads something that only sometimes runs.
    fn maybe(&mut self, id: ExprId) -> bool {
        let before = std::mem::replace(&mut self.uncertain, true);
        let assigns = self.expression(id);
        self.uncertain = before;
        assigns
    }

    fn all(&mut self, ids: &[ExprId]) -> bool {
        ids.iter().fold(false, |assigns, id| self.expression(*id) | assigns)
    }

    /// Reads an expression, answering whether it may assign to a variable.
    fn expression(&mut self, id: ExprId) -> bool {
        let tree = self.tree;
        let mut chain = Vec::new();
        let mut first = id;
        while let Some(inner) = tree.first_part(first) {
            chain.push(first);
            first = inner;
        }
        let mut assigns = self.single(first);
        self.survey.assigns[first.0 as usize] = assigns;
        let uncertain = self.uncertain;
        while let Some(id) = chain.pop() {
            assigns |= match &tree[id].kind {
                ExprKind::Binary(_, _, second) | ExprKind::Index { index: second, .. } => {
                    self.expression(*second)
                }
                ExprKind::Call { arguments, .. } => self.all(arguments),
                ExprKind::Method { name, arguments, .. } => {
                    let runs_text = looks_around(name.symbol);
                    if runs_text {
                        self.run_text();
                    }
                    self.all(arguments) | runs_text
                }
                ExprKind::Property { name, .. } if looks_around(name.symbol) => {
                    self.run_text();
                    false
                }
                ExprKind::Step { target: Place::Index { index, .. }, .. } => {
                    self.expression(*index)
                }
                ExprKind::Maybe(_) => {
                    self.uncertain = true;
                    false
                }
                _ => false,
            };
            self.survey.assigns[id.0 as usize] = assigns;
        }
        self.uncertain = uncertain;
        assigns
    }

    /// Notes that a function which begins here names a type. That is about what is around
    /// the function, whatever it declares itself.
    fn refer_type(&mut self, wanted: Option<&Type>) {
        for name in wanted.into_iter().flat_map(Type::classes) {
            self.types.push((name.symbol, self.scope));
        }
    }

    fn function(&mut self, function: &Function, is_method: bool) {
        let types = function.parameters.iter().map(|parameter| parameter.wanted.as_ref());
        types.chain([function.gives.as_ref()]).for_each(|wanted| self.refer_type(wanted));
        let before = self.open(true);
        for parameter in &function.parameters {
            let given = match parameter.default {
                Some(_) => Given::Sometimes,
                None => Given::Always,
            };
            // Several can be taken apart, and each needs a place.
            self.declared.remove(&(self.scope, Symbol::ARGUMENT));
            self.declare(parameter.name.symbol, given);
        }
        if is_method {
            self.declare(Symbol::THIS, Given::Always);
        }
        for pattern in function.parameters.iter().filter_map(|given| given.pattern.as_ref()) {
            pattern.names().iter().for_each(|name| self.declare(name.symbol, Given::No));
        }
        for parameter in &function.parameters {
            if let Some(value) = parameter.default {
                self.expression(value);
            }
            parameter.pattern.iter().for_each(|pattern| self.defaults(pattern));
        }
        self.block(&function.body);
        self.close(before);
    }

    /// Reads the functions of a class or trait, and then its fields and its static
    /// ones, each as the one function that sets them.
    fn members(&mut self, members: &[Member]) {
        for function in super::class::functions(members) {
            self.function(function, true);
        }
        members.iter().for_each(|member| self.refer_type(member.wanted.as_ref()));
        for is_static in [false, true] {
            let fields = super::class::fields(members, is_static);
            if !fields.is_empty() {
                let before = self.open(true);
                self.declare(Symbol::THIS, Given::Always);
                for value in fields.into_iter().filter_map(|field| field.1) {
                    self.expression(value);
                }
                self.close(before);
            }
        }
    }

    /// Reads an expression that is not a chain.
    fn single(&mut self, id: ExprId) -> bool {
        let tree = self.tree;
        match &tree[id].kind {
            ExprKind::Name(name) => {
                self.refer(*name);
                // It may be about to be called.
                let runs_text = self.looks_around.contains(name);
                if runs_text {
                    self.run_text();
                }
                runs_text
            }
            ExprKind::Template { values, .. } => self.all(values),
            // An element, which is no call of anything.
            ExprKind::Call { arguments, .. } => self.all(arguments),
            ExprKind::List(items) | ExprKind::Children { parts: items, .. } => self.all(items),
            ExprKind::Map(entries) => {
                let mut assigns = false;
                for (key, value) in entries {
                    if let crate::tree::MapKey::Value(key) = key {
                        assigns |= self.expression(*key);
                    }
                    assigns |= self.expression(*value);
                }
                assigns
            }
            ExprKind::Spread(inner) | ExprKind::Unary(_, inner) | ExprKind::Chain(inner) => {
                self.expression(*inner)
            }
            ExprKind::Fallback(left, right) => {
                let left = self.expression(*left);
                self.maybe(*right) | left
            }
            ExprKind::Logical(..) => {
                // A chain of its own kind, which `first_part` leaves out because
                // the compiler deals with it separately.
                let mut rest = Vec::new();
                let mut first = id;
                while let ExprKind::Logical(_, left, right) = tree[first].kind {
                    rest.push(right);
                    first = left;
                }
                let mut assigns = self.expression(first);
                while let Some(right) = rest.pop() {
                    assigns |= self.maybe(right);
                }
                assigns
            }
            ExprKind::Ternary { condition, then, otherwise } => {
                let condition = self.expression(*condition);
                let then = self.maybe(*then);
                self.maybe(*otherwise) | then | condition
            }
            ExprKind::Step { target, .. } => {
                self.place(target);
                true
            }
            ExprKind::New { class, arguments } => {
                let class = self.expression(*class);
                self.all(arguments) | class
            }
            // The rest hold blocks, and what those do is not looked into.
            ExprKind::If { branches, otherwise } => {
                for (index, (condition, block)) in branches.iter().enumerate() {
                    if index == 0 {
                        self.expression(*condition);
                    } else {
                        self.maybe(*condition);
                    }
                    self.scoped_block(block);
                }
                if let Some(block) = otherwise {
                    self.scoped_block(block);
                }
                true
            }
            ExprKind::While { condition, body } => {
                self.scoped_block(body);
                self.maybe(*condition);
                true
            }
            ExprKind::For(parts) => {
                if let Some((_, value)) = parts.start {
                    self.expression(value);
                }
                let before = self.open(false);
                if let Some((name, _)) = parts.start {
                    self.declare_loop(name, parts.constant, parts.wanted.as_ref());
                }
                self.block(&parts.body);
                self.uncertain = true;
                if let Some(step) = &parts.step {
                    self.statement(step);
                }
                if let Some(condition) = parts.condition {
                    self.expression(condition);
                }
                self.close(before);
                true
            }
            ExprKind::ForIn(parts) => {
                self.expression(parts.items);
                let before = self.open(false);
                let [key, value] = &parts.wanted;
                if let Some(name) = parts.key {
                    self.declare_loop(name, parts.constant, key.as_ref());
                }
                self.declare_loop(parts.value, parts.constant, value.as_ref());
                if let Some(pattern) = &parts.pattern {
                    pattern
                        .names()
                        .into_iter()
                        .for_each(|name| self.make(name, parts.constant, None));
                    self.defaults(pattern);
                }
                self.block(&parts.body);
                self.close(before);
                true
            }
            ExprKind::Switch { subject, cases } => {
                self.expression(*subject);
                for case in cases {
                    let Some(tests) = &case.tests else { continue };
                    for test in tests {
                        self.maybe(test.id());
                    }
                    self.scoped_block(&case.body);
                }
                for case in cases.iter().filter(|case| case.tests.is_none()) {
                    self.scoped_block(&case.body);
                }
                true
            }
            ExprKind::Throw(value) | ExprKind::Await(value) => self.expression(*value),
            ExprKind::Try(parts) => {
                self.scoped_block(&parts.body);
                let before = self.open(false);
                if let Some(name) = parts.error {
                    self.declare(name.symbol, Given::Always);
                }
                self.block(&parts.handler);
                self.close(before);
                true
            }
            ExprKind::Function(function) => {
                if let Some(name) = function.name {
                    self.define(name.symbol, name.span, false);
                }
                self.function(function, false);
                function.name.is_some()
            }
            ExprKind::This | ExprKind::Super => {
                self.refer(Symbol::THIS);
                false
            }
            kind @ (ExprKind::Class(_)
            | ExprKind::Trait(_)
            | ExprKind::Interface(_)
            | ExprKind::Enum(_)
            | ExprKind::Type(_)) => {
                let declared = Declaration::of(kind).expect("it is one of them");
                declared.uses().for_each(|name| self.refer(name.symbol));
                self.refer_type(declared.wanted);
                self.members(declared.members);
                let is_class = declared.wanted.is_none();
                self.define(declared.name.symbol, declared.name.span, is_class);
                true
            }
            ExprKind::Import(import) => {
                let runs_text = import.names.iter().filter(|name| looks_around(name.0.symbol));
                self.looks_around.extend(runs_text.map(|name| name.1.symbol));
                let taken = import.names.iter().map(|(_, name)| (name.symbol, name.span));
                let module = import.module_name().map(|name| (name, import.path_span));
                module
                    .into_iter()
                    .chain(taken)
                    .for_each(|(name, span)| self.define(name, span, false));
                if import.everything {
                    // A module may stop before it has given every name a value.
                    let before = std::mem::replace(&mut self.uncertain, true);
                    let names = self.stars.get(&import.path);
                    names.into_iter().flatten().for_each(|name| self.declare(*name, Given::No));
                    self.uncertain = before;
                }
                true
            }
            ExprKind::Element(_)
            | ExprKind::Missing
            | ExprKind::Null
            | ExprKind::Bool(_)
            | ExprKind::Integer(_)
            | ExprKind::Decimal(_)
            | ExprKind::String(_)
            | ExprKind::Break
            | ExprKind::Continue
            | ExprKind::Maybe(_)
            | ExprKind::Binary(..)
            | ExprKind::Method { .. }
            | ExprKind::Property { .. }
            | ExprKind::Index { .. } => false,
        }
    }
}
