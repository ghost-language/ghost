//! Looking at the variables of a program from outside, and changing them.
//!
//! A path leads to one: the name of a variable, then the names of its fields, the keys of
//! its maps and the places in its lists, all as they are shown. So nothing has to be kept
//! between two looks, and a path that no longer leads anywhere finds nothing.

use super::Machine;
use crate::class::{Body, Member};
use crate::compiler::Declaration;
use crate::display::{brief, text};
use crate::fault::{Fault, Kind};
use crate::host;
use crate::interpreter::{Variable, Written};
use crate::names::Symbol;
use crate::parser;
use crate::source::SourceId;
use crate::tree::{ExprId, ExprKind, MapKey, MemberKind, Place, Stmt, Target, Tree, UnaryOp};
use crate::value::{Gc, Globals, Key, Outcome, Value};
use std::rc::Rc;

/// The most parts of a value that are shown.
const MOST: usize = 1000;

/// What a part is called.
enum Name {
    Known(Symbol),
    Index(usize),
    Key(Value),
}

/// A part of something, and whether it can be changed.
type Found = (Name, Value, bool);

/// An expression in a file.
type Expression = (Rc<Tree>, ExprId);

impl Machine {
    /// The names of the files that have run, the program's own first.
    pub fn file_names(&self) -> Vec<String> {
        self.parts().iter().map(|part| self.sources.name(part.0).replace('\\', "/")).collect()
    }

    /// What each file said last, and what it declares.
    fn parts(&self) -> Vec<(SourceId, Gc<Globals>)> {
        let main = self.program.zip(self.session);
        main.into_iter().chain(self.files.done().map(|(_, source, all)| (source, all))).collect()
    }

    fn part(&self, file: &str) -> Option<(SourceId, Gc<Globals>)> {
        let name = |source| self.sources.name(source).replace('\\', "/");
        self.parts().into_iter().find(|part| name(part.0) == file)
    }

    /// The tree of a source that has been read before. The last few are kept.
    fn tree(&mut self, source: SourceId) -> Option<Rc<Tree>> {
        if let Some(tree) = self.looked_at.iter().find(|tree| tree.source == source) {
            return Some(tree.clone());
        }
        let tree = Rc::new(parser::parse(&self.sources, source, &mut self.names).ok()?);
        self.looked_at.insert(0, tree.clone());
        self.looked_at.truncate(32);
        Some(tree)
    }

    pub fn variables(&mut self, file: &str, path: &[&str]) -> Vec<Variable> {
        let found = match path {
            [] => self.outermost(file),
            _ => self.lookup(file, path).map(|value| self.parts_of(value)),
        };
        let found = found.unwrap_or_default().into_iter().map(|(name, value, can_change)| {
            let is_plain = !matches!(value, Value::List(_) | Value::Map(_) | Value::Set(_))
                && !has_parts(self, value);
            Variable {
                name: self.part_name(&name),
                text: match value {
                    Value::Instance(instance) if !instance.class.is_enum() => {
                        instance.class.body.name.to_string()
                    }
                    _ => brief(value),
                },
                has_parts: has_parts(self, value),
                can_change,
                value: is_plain.then(|| plain(value)).flatten(),
            }
        });
        found.collect()
    }

    /// The variables that a file declares itself, and the classes that have static fields.
    fn outermost(&mut self, file: &str) -> Option<Vec<Found>> {
        let (source, globals) = self.part(file)?;
        let tree = self.tree(source)?;
        let mut all = Vec::new();
        for statement in &tree.body.statements {
            let names = match statement {
                Stmt::Declare { target, constant, .. } => {
                    target.names().iter().map(|name| (name.symbol, !constant)).collect()
                }
                Stmt::Expression(id) => {
                    let class = Declaration::of(&tree[*id].kind);
                    class.iter().map(|class| (class.name.symbol, false)).collect()
                }
                _ => Vec::new(),
            };
            for (name, can_change) in names {
                let Some(value) = globals.known(name) else { continue };
                if is_shown(self, value) {
                    all.push((Name::Known(name), value, can_change));
                }
            }
        }
        Some(all)
    }

    /// What leads on from a value.
    fn parts_of(&self, value: Value) -> Vec<Found> {
        match value {
            Value::List(list) => {
                let items = (0..list.len().min(MOST)).filter_map(|at| Some((at, list.get(at)?)));
                items.map(|(at, item)| (Name::Index(at), item, true)).collect()
            }
            Value::Set(set) => {
                let items = set.keys().into_iter().take(MOST).enumerate();
                items.map(|(at, item)| (Name::Index(at), item, false)).collect()
            }
            Value::Map(map) => {
                let pairs = map.snapshot().into_iter().take(MOST);
                pairs.map(|(key, value)| (Name::Key(key), value, true)).collect()
            }
            Value::Instance(instance) if !instance.class.is_enum() => {
                let fields = instance.class.members.iter().filter_map(|(name, member)| {
                    let Member::Field { place, readonly, .. } = member else { return None };
                    let value = instance.get(*place);
                    let found = (Name::Known(*name), value, !readonly);
                    is_shown(self, value).then_some((*place, found))
                });
                let mut fields: Vec<(u32, Found)> = fields.collect();
                fields.sort_by_key(|(place, _)| *place);
                fields.into_iter().map(|(_, found)| found).collect()
            }
            Value::Class(class) if !class.is_enum() => {
                let own = class.body.members.iter().filter(|member| member.is_static);
                let fields = own.filter_map(|member| match class.statics.get(&member.name)? {
                    Member::Static { cell, readonly, .. } => {
                        Some((Name::Known(member.name), cell.get(), !readonly))
                    }
                    _ => None,
                });
                fields.filter(|(_, value, _)| is_shown(self, *value)).collect()
            }
            _ => Vec::new(),
        }
    }

    fn part_name(&self, name: &Name) -> String {
        match name {
            Name::Known(name) => self.names.text(*name).to_owned(),
            Name::Index(index) => index.to_string(),
            Name::Key(key) => text(*key),
        }
    }

    fn part_called(&self, parts: Vec<Found>, name: &str) -> Option<Found> {
        parts.into_iter().find(|part| self.part_name(&part.0) == name)
    }

    /// The value that a path leads to.
    fn lookup(&mut self, file: &str, path: &[&str]) -> Option<Value> {
        let (first, rest) = path.split_first()?;
        let outermost = self.outermost(file)?;
        let mut value = self.part_called(outermost, first)?.1;
        for name in rest {
            value = self.part_called(self.parts_of(value), name)?.1;
        }
        Some(value)
    }

    /// Gives something that a path leads to another value. It answers whether there is
    /// anything.
    pub fn change(&mut self, file: &str, path: &[&str], value: host::Value) -> Outcome<bool> {
        let Some((last, before)) = path.split_last() else { return Ok(false) };
        let holder = if before.is_empty() { None } else { self.lookup(file, before) };
        let parts = match holder {
            Some(holder) => Some(self.parts_of(holder)),
            None if before.is_empty() => self.outermost(file),
            None => None,
        };
        let Some((name, _, can_change)) = parts.and_then(|parts| self.part_called(parts, last))
        else {
            return Ok(false);
        };
        if !can_change {
            let what = if holder.is_some() { "readonly" } else { "a constant" };
            let message = format!("`{last}` is {what}, so it can't be changed");
            return Err(Box::new(Fault::new(Kind::Name, message)));
        }
        let value = self.take_in(value, 0)?;
        match (holder, name) {
            (None, Name::Known(name)) => {
                let (_, globals) = self.part(file).expect("the variable was found in it");
                let place = globals.find(name).expect("it has a value");
                self.check_variable(globals, place, value)?;
                globals.set(&mut self.heap, place, value);
            }
            (Some(Value::List(list)), Name::Index(at)) => {
                list.set(&mut self.heap, at, value);
            }
            (Some(Value::Map(map)), Name::Key(key)) => {
                let key = Key::new(key).expect("it is one already");
                map.set(&mut self.heap, key, value);
            }
            (Some(Value::Instance(instance)), Name::Known(name)) => {
                let member = instance.class.members.get(&name).copied();
                let Some(Member::Field { place, wanted, .. }) = member else { return Ok(false) };
                if let Some(wanted) = wanted {
                    self.check_field(name, wanted, value)?;
                }
                instance.set(&mut self.heap, place, value);
            }
            (Some(Value::Class(class)), Name::Known(name)) => {
                let member = class.statics.get(&name).copied();
                let Some(Member::Static { cell, wanted, .. }) = member else { return Ok(false) };
                if let Some(wanted) = wanted {
                    self.check_field(name, wanted, value)?;
                }
                self.heap.assign(&cell, value);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Where the first value of something is written out, if it is.
    pub fn written(&mut self, file: &str, path: &[&str]) -> Option<Written> {
        let (tree, id) = self.expression(file, path)?;
        let value = match &tree[id].kind {
            ExprKind::Null => host::Value::Null,
            ExprKind::Bool(value) => (*value).into(),
            ExprKind::String(text) => self.names.text(*text).into(),
            ExprKind::Integer(value) => (*value).into(),
            ExprKind::Decimal(value) => (*value).into(),
            ExprKind::Unary(UnaryOp::Negate, of) => match tree[*of].kind {
                ExprKind::Integer(value) => value.wrapping_neg().into(),
                ExprKind::Decimal(value) => (-value).into(),
                _ => return None,
            },
            _ => return None,
        };
        let span = tree[id].whole;
        Some(Written {
            value,
            file: self.sources.name(tree.source).replace('\\', "/"),
            range: span.start as usize..span.end as usize,
            text: span.of(self.sources.text(tree.source)).to_owned(),
        })
    }

    /// What a program gives something at first.
    fn expression(&mut self, file: &str, path: &[&str]) -> Option<Expression> {
        let (last, before) = path.split_last()?;
        if before.is_empty() {
            let (source, _) = self.part(file)?;
            let tree = self.tree(source)?;
            let value = tree.body.statements.iter().find_map(|statement| match statement {
                Stmt::Declare { target: Target::Place(Place::Name(name)), value, .. } => {
                    (self.names.text(name.symbol) == *last).then_some(*value)
                }
                _ => None,
            });
            return Some((tree, value??));
        }
        let name = self.names.find(last);
        match self.lookup(file, before)? {
            Value::Instance(instance) => {
                let mut class = Some(instance.class);
                while let Some(of) = class {
                    if let Some(found) = self.field(of.body, name?, false) {
                        return Some(found);
                    }
                    class = of.parent;
                }
                // It is one of a trait.
                let kinds = instance.class.kinds.clone();
                kinds.into_iter().find_map(|body| self.field(body, name?, false))
            }
            Value::Class(class) => self.field(class.body, name?, true),
            // A part of what is written out itself.
            _ => {
                let (tree, id) = self.expression(file, before)?;
                let part = match &tree[id].kind {
                    ExprKind::List(items) => {
                        let is_spread =
                            |id: &&ExprId| matches!(tree[**id].kind, ExprKind::Spread(_));
                        let at = last.parse::<usize>().ok()?;
                        items.iter().take(at + 1).all(|id| !is_spread(&id)).then_some(())?;
                        *items.get(at)?
                    }
                    ExprKind::Map(pairs) => {
                        let is_it = |key: &MapKey| match key {
                            MapKey::Name(key) => Some(key.symbol) == name,
                            MapKey::Value(key) => {
                                matches!(tree[*key].kind, ExprKind::String(key) if Some(key) == name)
                            }
                            MapKey::Spread => false,
                        };
                        pairs.iter().rev().find(|(key, _)| is_it(key))?.1
                    }
                    _ => return None,
                };
                Some((tree, part))
            }
        }
    }

    /// What a class or a trait gives one of its fields.
    fn field(&mut self, body: Gc<Body>, name: Symbol, is_static: bool) -> Option<Expression> {
        let at = body.at?;
        let tree = self.tree(at.source)?;
        let mut declared = tree.expressions.iter().filter(|it| it.whole == at.span);
        let class = declared.find_map(|it| Declaration::of(&it.kind))?;
        let value = class.members.iter().find_map(|member| match &member.kind {
            MemberKind::Field { name: known, value } => {
                (known.symbol == name && member.is_static == is_static).then_some(*value)
            }
            _ => None,
        });
        let value = value??;
        Some((tree, value))
    }
}

/// Whether it is something that a program keeps, rather than a part of what it does.
fn is_shown(machine: &Machine, value: Value) -> bool {
    match value {
        Value::Function(_) | Value::Native(_) | Value::Module(_) | Value::Trait(_) => false,
        Value::Maker(_) | Value::Raised(_) | Value::Unset => false,
        Value::Promise(_) | Value::Generator(_) => false,
        Value::Class(_) => has_parts(machine, value),
        _ => true,
    }
}

fn has_parts(machine: &Machine, value: Value) -> bool {
    match value {
        Value::List(list) => list.len() > 0,
        Value::Map(map) | Value::Set(map) => map.len() > 0,
        Value::Instance(_) | Value::Class(_) => !machine.parts_of(value).is_empty(),
        _ => false,
    }
}

/// A value that has no parts, for a host.
fn plain(value: Value) -> Option<host::Value> {
    Some(match value {
        Value::Null => host::Value::Null,
        Value::Bool(value) => host::Value::Bool(value),
        Value::Integer(value) => host::Value::Integer(value),
        Value::Decimal(value) => host::Value::Decimal(value),
        Value::String(text) => host::Value::String((*text).to_owned()),
        _ => return None,
    })
}
