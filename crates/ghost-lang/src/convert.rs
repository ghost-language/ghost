//! Turns a program from before 1.0 into one that says `let` and ends its
//! statements.
//!
//! A method also loses the `function` in front of it, and the names of an import get
//! their braces.
//!
//! Such a program made a variable by assigning to a name that nothing around it
//! had. Where that happened a `let` goes, a `;` goes wherever one was left out, and
//! the rest of the text stays as it was.

use crate::fault::Fault;
use crate::names::{Names, Symbol};
use crate::parser;
use crate::render::{Look, reports};
use crate::source::Sources;
use crate::tree::{
    Block, ExprId, ExprKind, Function, MapKey, Member, MemberKind, Name, Parameter, Place, Stmt,
    Target, Tree,
};
use std::collections::HashSet;

/// A program and what it imports.
#[derive(Debug, PartialEq)]
pub struct Converted {
    /// The program as it is written now.
    pub text: String,
    /// The path of each file it imports, as it writes it.
    pub imports: Vec<String>,
}

/// Converts a program. `offers_everything` marks all that it declares with
/// `export`, for a file that is imported and marks nothing: it used to offer all
/// of it. The error is a report, ready to print.
pub fn convert(
    name: &str,
    text: &str,
    offers_everything: bool,
    look: impl Into<Look>,
) -> Result<Converted, String> {
    let (mut sources, mut names) = (Sources::default(), Names::default());
    let look = look.into();
    let shown = |sources: &Sources, faults: Vec<Fault>| reports(&faults, sources, look);
    let source = sources.add(name, text);
    let (tree, notes) = parser::parse_older(&sources, source, &mut names)
        .map_err(|faults| shown(&sources, faults))?;

    let mut walk = Walk {
        tree: &tree,
        scopes: Vec::new(),
        added: Vec::new(),
        apart: Vec::new(),
        imports: Vec::new(),
    };
    walk.scope(true, &[], &tree.body);
    let Walk { added, apart, imports, .. } = walk;
    let imports = imports.into_iter().map(|path| names.text(path).to_owned()).collect();

    let apart: Vec<(u32, String)> = apart
        .into_iter()
        .map(|(at, made)| {
            let made: Vec<_> = made.into_iter().map(|name| names.text(name)).collect();
            (at, format!("let {}; ", made.join("; let ")))
        })
        .collect();

    let mut edits: Vec<(u32, &str)> = notes.semicolons.iter().map(|at| (*at, ";")).collect();
    edits.extend(notes.imported.iter().flat_map(|names| [(names.start, "{ "), (names.end, " }")]));
    edits.extend(notes.escapes.iter().map(|at| (*at, "\\")));
    // What it takes out it adds as nothing, and goes on after it.
    edits.extend(notes.functions.iter().map(|word| (word.start, "")));
    if offers_everything && tree.exports.is_empty() && tree.stars.is_empty() {
        let statements = tree.body.statements.iter().zip(&notes.starts);
        let declares = |statement: &Stmt, start: &u32| match statement {
            Stmt::Expression(id) => match &tree[*id].kind {
                ExprKind::Function(function) => function.name.is_some(),
                ExprKind::Class(_) | ExprKind::Trait(_) => true,
                _ => false,
            },
            Stmt::Declare { .. } => true,
            _ => added.contains(start),
        };
        let offered = statements.filter(|(statement, start)| declares(statement, start));
        edits.extend(offered.map(|(_, start)| (*start, "export ")));
    }
    edits.extend(added.iter().chain(&notes.loops).map(|at| (*at, "let ")));
    edits.extend(apart.iter().map(|(at, made)| (*at, made.as_str())));
    // The order they were added in is the order they are written in at one place.
    edits.sort_by_key(|edit| edit.0);

    let mut converted = String::with_capacity(text.len() + edits.len() * 4);
    let mut done = 0;
    for (at, addition) in edits {
        converted += &text[done..at as usize];
        converted += addition;
        done = at as usize;
        if addition.is_empty() {
            done += "function".len();
            done += text[done..].len() - text[done..].trim_start_matches([' ', '\t']).len();
        }
    }
    converted += &text[done..];

    // What it says now has to be a program too.
    let source = sources.add(name, &converted);
    parser::parse(&sources, source, &mut names).map_err(|faults| shown(&sources, faults))?;
    Ok(Converted { text: converted, imports })
}

struct Scope {
    names: HashSet<Symbol>,
    /// What the block assigns to anywhere, which a function in it may find set.
    later: HashSet<Symbol>,
    is_function: bool,
}

struct Walk<'a> {
    tree: &'a Tree,
    scopes: Vec<Scope>,
    /// Where a `let` is missing.
    added: Vec<u32>,
    /// Which names have to be declared before a statement.
    apart: Vec<(u32, Vec<Symbol>)>,
    imports: Vec<Symbol>,
}

impl Walk<'_> {
    fn scope(&mut self, is_function: bool, given: &[Name], block: &Block) {
        let later = block.statements.iter().flat_map(|statement| match statement {
            Stmt::Assign { target, .. } | Stmt::Declare { target, .. } => target.names(),
            _ => Vec::new(),
        });
        self.scopes.push(Scope {
            names: given.iter().map(|name| name.symbol).collect(),
            later: later.map(|name| name.symbol).collect(),
            is_function,
        });
        block.statements.iter().for_each(|statement| self.statement(statement));
        self.scopes.pop();
    }

    fn declare(&mut self, name: Symbol) {
        self.scopes.last_mut().expect("a scope is open").names.insert(name);
    }

    /// Whether an assignment to a name would have changed a variable.
    fn is_known(&self, name: Symbol) -> bool {
        let mut outside = false;
        self.scopes.iter().rev().any(|scope| {
            let known = scope.names.contains(&name) || outside && scope.later.contains(&name);
            outside |= scope.is_function;
            known
        })
    }

    fn statement(&mut self, statement: &Stmt) {
        match statement {
            Stmt::Expression(id) => self.expression(*id),
            Stmt::Declare { target, value, .. } => {
                value.iter().for_each(|value| self.expression(*value));
                target.names().iter().for_each(|name| self.declare(name.symbol));
            }
            Stmt::Assign { target, value, .. } => {
                if let Target::Place(place) = target {
                    self.place(place);
                }
                self.expression(*value);
                let names = target.names();
                let start = match target {
                    Target::Place(Place::Name(name)) => name.span.start,
                    Target::Place(_) => return,
                    Target::List { span, .. } | Target::Map { span, .. } => span.start,
                };
                let is_new = |name: &&Name| !self.is_known(name.symbol);
                let new: Vec<_> = names.iter().filter(is_new).copied().collect();
                if new.len() == names.len() && !new.is_empty() {
                    self.added.push(start);
                } else if !new.is_empty() {
                    // `[old, new] = …` cannot declare only one of them.
                    self.apart.push((start, new.iter().map(|name| name.symbol).collect()));
                }
                names.iter().for_each(|name| self.declare(name.symbol));
            }
            Stmt::Compound { target, value, .. } => {
                self.place(target);
                self.expression(*value);
            }
            Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
                value.iter().for_each(|value| self.expression(*value));
            }
            Stmt::Assert(condition) => self.expression(*condition),
        }
    }

    fn place(&mut self, place: &Place) {
        match *place {
            Place::Name(_) => {}
            Place::Property { object, .. } => self.expression(object),
            Place::Index { object, index, .. } => self.all(&[object, index]),
        }
    }

    fn all(&mut self, ids: &[ExprId]) {
        ids.iter().for_each(|id| self.expression(*id));
    }

    fn function(&mut self, function: &Function) {
        for parameter in &function.parameters {
            parameter.default.iter().for_each(|value| self.expression(*value));
        }
        let given: Vec<_> = function.parameters.iter().flat_map(Parameter::names).collect();
        self.scope(true, &given, &function.body);
    }

    fn members(&mut self, members: &[Member]) {
        for member in members {
            member.function().iter().for_each(|function| self.function(function));
            if let MemberKind::Field { value: Some(value), .. } = member.kind {
                self.expression(value);
            }
        }
    }

    fn expression(&mut self, id: ExprId) {
        let tree = self.tree;
        // A chain leans to the left, and can be too long to follow by recursion.
        let mut chain = vec![id];
        while let Some(first) = tree.first_part(chain[chain.len() - 1]) {
            chain.push(first);
        }
        for id in chain.into_iter().rev() {
            self.rest_of(&tree[id].kind);
        }
    }

    /// Reads all of an expression but what `first_part` answers.
    fn rest_of(&mut self, kind: &ExprKind) {
        match kind {
            ExprKind::Binary(_, _, second)
            | ExprKind::Index { index: second, .. }
            | ExprKind::Step { target: Place::Index { index: second, .. }, .. }
            | ExprKind::Spread(second)
            | ExprKind::Chain(second)
            | ExprKind::Unary(_, second) => self.expression(*second),
            ExprKind::Call { arguments: ids, .. }
            | ExprKind::Method { arguments: ids, .. }
            | ExprKind::Template { values: ids, .. }
            | ExprKind::Children { parts: ids, .. }
            | ExprKind::List(ids) => self.all(ids),
            ExprKind::Map(entries) => {
                for (key, value) in entries {
                    if let MapKey::Value(key) = key {
                        self.expression(*key);
                    }
                    self.expression(*value);
                }
            }
            ExprKind::Logical(_, left, right) => {
                let mut rest = vec![*right];
                let mut first = *left;
                while let ExprKind::Logical(_, left, right) = self.tree[first].kind {
                    rest.push(right);
                    first = left;
                }
                self.expression(first);
                rest.into_iter().rev().for_each(|right| self.expression(right));
            }
            ExprKind::Fallback(left, right) => self.all(&[*left, *right]),
            ExprKind::Ternary { condition, then, otherwise } => {
                self.all(&[*condition, *then, *otherwise]);
            }
            ExprKind::New { class, arguments } => {
                self.expression(*class);
                self.all(arguments);
            }
            ExprKind::If { branches, otherwise } => {
                for (condition, block) in branches {
                    self.expression(*condition);
                    self.scope(false, &[], block);
                }
                otherwise.iter().for_each(|block| self.scope(false, &[], block));
            }
            ExprKind::While { condition, body } => {
                self.expression(*condition);
                self.scope(false, &[], body);
            }
            ExprKind::For(parts) => {
                let mut given = Vec::new();
                if let Some((name, value)) = parts.start {
                    self.expression(value);
                    given.push(name);
                }
                parts.condition.iter().for_each(|condition| self.expression(*condition));
                self.scope(false, &given, &parts.body);
            }
            ExprKind::ForIn(parts) => {
                self.expression(parts.items);
                let given: Vec<_> = parts.key.into_iter().chain([parts.value]).collect();
                self.scope(false, &given, &parts.body);
            }
            ExprKind::Switch { subject, cases } => {
                self.expression(*subject);
                for case in cases {
                    case.tests.iter().flatten().for_each(|test| self.expression(test.id()));
                    self.scope(false, &[], &case.body);
                }
            }
            ExprKind::Throw(value) | ExprKind::Await(value) => self.expression(*value),
            ExprKind::Try(parts) => {
                self.scope(false, &[], &parts.body);
                self.scope(false, parts.error.as_slice(), &parts.handler);
            }
            ExprKind::Function(function) => {
                function.name.iter().for_each(|name| self.declare(name.symbol));
                self.function(function);
            }
            ExprKind::Class(class) => {
                self.declare(class.name.symbol);
                self.members(&class.members);
            }
            ExprKind::Trait(declared) => {
                self.declare(declared.name.symbol);
                self.members(&declared.members);
            }
            ExprKind::Enum(declared) => {
                self.declare(declared.name.symbol);
                self.members(&declared.members);
            }
            ExprKind::Import(import) => {
                self.imports.push(import.path);
                import.module_name().iter().for_each(|name| self.declare(*name));
                import.names.iter().for_each(|(_, name)| self.declare(name.symbol));
            }
            _ => {}
        }
    }
}
