//! Finds what a program imports or declares and never uses.
//!
//! What a file declares outside of any block is left alone: a program in Rust can ask for
//! that by its name.

use crate::bindings::contains;
use crate::fault::{Fault, Kind};
use crate::names::{Names, Symbol};
use crate::parser::scheme;
use crate::source::Span;
use crate::tree::{ExprKind, MemberKind, ModuleName, Name, Place, Stmt, Target, Tree};
use std::collections::{HashMap, HashSet};

/// Answers a fault for each name that nothing uses, and where that is. `missing` has the
/// paths of the imports that found nothing.
pub(super) fn unused(
    tree: &Tree,
    names: &Names,
    missing: &HashSet<Span>,
) -> Vec<(Span, Box<Fault>)> {
    let asked = asked(tree, names, missing);
    let mut bindings = tree.bindings();
    bindings.retain(|binding| asked.contains_key(&binding.name.span.start));
    if bindings.is_empty() {
        return Vec::new();
    }
    let (uses, anywhere) = uses(tree);
    let mut found = Vec::new();
    for binding in bindings {
        let Name { symbol, span } = binding.name;
        let text = names.text(symbol);
        let is_used = anywhere.contains(&symbol)
            || uses
                .get(&symbol)
                .is_some_and(|uses| uses.iter().any(|at| contains(binding.scope, *at)));
        // One that has to be there and isn't needed is called `_` or `_name`.
        if !is_used && !text.starts_with('_') {
            let how = asked[&span.start];
            let message = format!("`{text}` is {how}, but never used");
            found.push((span, Box::new(Fault::new(Kind::Unused, message))));
        }
    }
    found
}

/// Where each name begins that should have a use, and what was done with it.
fn asked(tree: &Tree, names: &Names, missing: &HashSet<Span>) -> HashMap<u32, &'static str> {
    let mut asked = HashMap::new();
    let mut declared = Vec::new();
    for block in tree.blocks().into_iter().skip(1) {
        for statement in &block.statements {
            match statement {
                Stmt::Declare { target: Target::Place(Place::Name(name)), .. } => {
                    declared.push(*name);
                }
                // With `...rest` a name can be there to keep something out of that. What a
                // list has comes in an order, so those that aren't needed have to be there.
                Stmt::Declare { target: target @ Target::Map { rest: None, .. }, .. } => {
                    declared.extend(target.names());
                }
                Stmt::Expression(id) => declared.extend(match &tree[*id].kind {
                    ExprKind::Function(function) => function.name,
                    ExprKind::Class(class) => Some(class.name),
                    ExprKind::Trait(declared) => Some(declared.name),
                    ExprKind::Interface(declared) => Some(declared.name),
                    ExprKind::Enum(declared) => Some(declared.name),
                    ExprKind::Type(declared) => Some(declared.name),
                    _ => None,
                }),
                _ => {}
            }
        }
    }
    asked.extend(declared.iter().map(|name| (name.span.start, "declared")));
    for expression in &tree.expressions {
        let ExprKind::Import(import) = &expression.kind else { continue };
        if missing.contains(&import.path_span) {
            continue;
        }
        let module = match import.module {
            ModuleName::Given(name) => Some(name.span),
            // A file can be imported for what it does.
            ModuleName::FromPath(_) if scheme(names.text(import.path)).is_some() => {
                Some(import.path_span)
            }
            _ => None,
        };
        let taken = import.names.iter().map(|name| name.1.span).chain(module);
        asked.extend(taken.map(|span| (span.start, "imported")));
    }
    asked
}

/// Where each name is used, and the names that are used where it doesn't say where.
fn uses(tree: &Tree) -> (HashMap<Symbol, Vec<Span>>, HashSet<Symbol>) {
    let mut uses: HashMap<Symbol, Vec<Span>> = HashMap::new();
    let mut anywhere: HashSet<Symbol> = tree.exports.iter().map(|name| name.1.symbol).collect();
    let mut add = |name: &Name| uses.entry(name.symbol).or_default().push(name.span);
    for expression in &tree.expressions {
        let members = match &expression.kind {
            ExprKind::Name(symbol) => {
                add(&Name { symbol: *symbol, span: expression.span });
                continue;
            }
            ExprKind::Step { target: Place::Name(name), .. } => {
                add(name);
                continue;
            }
            ExprKind::Class(class) => {
                class.parent.iter().chain(&class.interfaces).for_each(&mut add);
                &class.members
            }
            ExprKind::Trait(declared) => {
                declared.interfaces.iter().for_each(&mut add);
                &declared.members
            }
            ExprKind::Interface(declared) => {
                declared.interfaces.iter().for_each(&mut add);
                &declared.members
            }
            ExprKind::Enum(declared) => {
                declared.interfaces.iter().for_each(&mut add);
                &declared.members
            }
            _ => continue,
        };
        for member in members {
            if let MemberKind::Use(names) = &member.kind {
                names.iter().for_each(&mut add);
            }
        }
    }
    // What is only given values is not used. Such a name was read as a value first.
    let mut given = HashSet::new();
    for statement in tree.statements() {
        match statement {
            Stmt::Compound { target: Place::Name(name), .. } => add(name),
            Stmt::Assign { target, .. } => {
                given.extend(target.names().iter().map(|name| name.span.start));
            }
            _ => {}
        }
    }
    for places in uses.values_mut() {
        places.retain(|at| !given.contains(&at.start));
    }
    anywhere.extend(tree.type_names());
    (uses, anywhere)
}
