//! What types say about a program that is not run: whether values fit that are known, and
//! what a parameter or an answer is that has a type.

use super::{Code, Declared, Known, MAX_STEPS};
use crate::bindings::{From, contains};
use crate::bytecode::Subject;
use crate::class::{Class, Member as ClassMember};
use crate::fault::{Fault, Kind};
use crate::machine::Machine;
use crate::machine::check::Checker;
use crate::names::Symbol;
use crate::source::{Position, Span};
use crate::tree::{
    Exact, ExprId, ExprKind, Function, Member, MemberKind, Name, Place, Sort, Stmt, Target, Tree,
    Type, TypePart, UnaryOp,
};
use crate::value::{Gc, Kinds, Outcome, Value};

/// What is known of a value.
struct Thing {
    kinds: Kinds,
    /// The class of an instance, and whether it could be one that extends that.
    class: Option<(Gc<Class>, bool)>,
    said: String,
    /// What it is, if it is a value that types can name and is written out.
    exact: Option<Exact>,
}

/// Whether something is of the kind of a value.
fn is_near(exact: &Exact, thing: &Thing) -> bool {
    let kind = match exact {
        Exact::String(_) => Kinds::named(Symbol::STRING),
        Exact::Bool(_) => Kinds::named(Symbol::BOOLEAN),
        Exact::Integer(_) | Exact::Decimal(_) => Some(Kinds::NUMBER),
    };
    kind.is_some_and(|kind| kind.has(thing.kinds) || thing.kinds.has(kind))
}

/// What a call gives to each parameter, if that is known.
pub(super) struct Given<'t> {
    pub called: String,
    pub arguments: &'t [ExprId],
}

/// What a function of the library's gives back that is written in Ghost, by the type that it has.
pub(super) fn given_by<'a>(
    code: &Code<'a>,
    machine: &Machine,
    function: &crate::value::Function,
) -> Option<Known<'a>> {
    of_library(code, machine, function, function.chunk.gives?)
}

/// What values of a type are that something in the library has.
fn of_library<'a>(
    code: &Code<'a>,
    machine: &Machine,
    function: &crate::value::Function,
    plan: u32,
) -> Option<Known<'a>> {
    let wanted = &function.chunk.types[plan as usize].written;
    let [TypePart::Name(name) | TypePart::Filled(name, _)] = &wanted.parts[..] else { return None };
    if wanted.or_null && !code.is_asking {
        return None;
    }
    if let Some(known) = of_kind(code, name.symbol) {
        return Some(known);
    }
    let builtin = || machine.builtins.get(&name.symbol).copied();
    match function.globals.known(name.symbol).or_else(builtin)? {
        Value::Class(class) => Some(Known::Kind(class)),
        Value::Maker(class) => class.own.map(|own| code.like(own)),
        _ => None,
    }
}

/// What values are that a type has a word for.
fn of_kind<'a>(code: &Code<'a>, name: Symbol) -> Option<Known<'a>> {
    Some(Known::Like(match name {
        Symbol::MAP if code.is_asking => code.map,
        Symbol::STRING => code.string,
        Symbol::LIST => code.list,
        Symbol::NUMBER => Value::Integer(0),
        Symbol::BOOLEAN => Value::Bool(true),
        _ => return None,
    }))
}

impl<'a> Declared<'a> {
    /// What values of a type are, if there is something to say about all of them.
    pub(super) fn of_type(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        wanted: &Type,
        steps: usize,
    ) -> Option<Known<'a>> {
        if let [part] = &wanted.parts[..]
            && (!wanted.or_null || code.is_asking)
        {
            // Whoever writes a program does something with it when it isn't null.
            return self.of_part(code, machine, part, steps);
        }
        // Values that are written out are all of one kind most of the time.
        let is_string = |part: &TypePart| matches!(part, TypePart::Exact(Exact::String(_), _));
        let is_sure = !wanted.or_null && !wanted.parts.is_empty();
        (is_sure && wanted.parts.iter().all(is_string)).then_some(Known::Like(code.string))
    }

    /// The same for one of the things that a type allows.
    pub(super) fn of_part(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        part: &TypePart,
        steps: usize,
    ) -> Option<Known<'a>> {
        let name = match part {
            TypePart::Name(name) => name,
            TypePart::Filled(name, _) => name,
            TypePart::Exact(Exact::String(_), _) => return Some(Known::Like(code.string)),
            TypePart::Exact(Exact::Bool(value), _) if code.is_asking => {
                return Some(Known::Like(Value::Bool(*value)));
            }
            TypePart::Exact(Exact::Integer(_) | Exact::Decimal(_), _) if code.is_asking => {
                return Some(Known::Like(Value::Integer(0)));
            }
            _ => return None,
        };
        if let Some((file, wanted)) = self.stands_for(code, name.symbol) {
            return file.of_type(code, machine, wanted, steps.checked_sub(1)?);
        }
        if let Some(known) = of_kind(code, name.symbol) {
            return Some(known);
        }
        Some(match name.symbol {
            symbol if Kinds::named(symbol).is_some() => return None,
            symbol => match self.named(code, machine, symbol, name.span, steps)? {
                Known::Class(class) => Known::Kind(class),
                Known::Host(class) => match class.own {
                    Some(own) => code.like(own),
                    None if code.is_asking => Known::Object(class),
                    None => return None,
                },
                _ => return None,
            },
        })
    }

    /// What a name stands for that was made with `type`, and in which file.
    pub(super) fn stands_for<'c>(
        &self,
        code: &'c Code<'a>,
        name: Symbol,
    ) -> Option<(&'c Declared<'a>, &'a Type)> {
        let (body, chunk) = match self.globals.known(name)? {
            Value::Trait(body) if body.sort == Sort::Type => (body, &body.types?.chunk),
            _ => return None,
        };
        let file = code.files.iter().find(|file| Some(file.source) == chunk.source)?;
        let tree: &'a Tree = file.tree;
        tree.expressions.iter().find_map(|expression| match &expression.kind {
            ExprKind::Type(declared) if expression.whole == body.at?.span => {
                Some((file, &declared.wanted))
            }
            _ => None,
        })
    }

    /// What a member of an instance holds, or what a method of it gives back.
    pub(super) fn of_member(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        object: Known<'a>,
        name: Symbol,
        is_call: bool,
        steps: usize,
    ) -> Option<Known<'a>> {
        let (class, is_static) = match object {
            Known::Class(class) => (class, true),
            Known::Instance(class) | Known::Kind(class) => (class, false),
            Known::This(inside) => (inside.class, inside.is_static),
            _ => return None,
        };
        let (function, plan) = match class.table(is_static).get(&name)? {
            ClassMember::Method { function, .. } if is_call => (*function, function.chunk.gives?),
            ClassMember::Accessor { get: Some((function, _)), .. } if !is_call => {
                (*function, function.chunk.gives?)
            }
            ClassMember::Field { wanted: Some(wanted), .. }
            | ClassMember::Static { wanted: Some(wanted), .. }
                if !is_call =>
            {
                (wanted.types, wanted.plan)
            }
            _ => return None,
        };
        let chunk = &function.chunk;
        match code.files.iter().find(|file| Some(file.source) == chunk.source) {
            Some(file) => file.of_type(code, machine, &chunk.types[plan as usize].written, steps),
            None => of_library(code, machine, &function, plan),
        }
    }

    /// What there is to say about the value of an expression.
    fn thing(&self, code: &Code<'a>, machine: &Machine, id: ExprId) -> Option<Thing> {
        let exact = self.exact(id);
        self.thing_of(code, machine, id).map(|thing| Thing { exact, ..thing })
    }

    /// A value that is written out.
    fn exact(&self, id: ExprId) -> Option<Exact> {
        Some(match self.tree[id].kind {
            ExprKind::String(text) => Exact::String(text),
            ExprKind::Bool(value) => Exact::Bool(value),
            ExprKind::Integer(value) => Exact::Integer(value),
            ExprKind::Decimal(value) => Exact::Decimal(value),
            ExprKind::Unary(UnaryOp::Negate, inner) => match self.exact(inner)? {
                Exact::Integer(value) => Exact::Integer(value.checked_neg()?),
                Exact::Decimal(value) => Exact::Decimal(-value),
                _ => return None,
            },
            _ => return None,
        })
    }

    fn thing_of(&self, code: &Code<'a>, machine: &Machine, id: ExprId) -> Option<Thing> {
        let plain = |value: Value| Thing {
            kinds: Kinds::of(&value),
            class: None,
            said: value.described(),
            exact: None,
        };
        let kind = |name: Symbol, said: &str| {
            Some(Thing { kinds: Kinds::named(name)?, class: None, said: said.into(), exact: None })
        };
        let of_class = |class: Gc<Class>, may_extend| {
            let sort = if class.is_enum() { "a case" } else { "an instance" };
            let said = match Some(class) {
                known if known == machine.promise => "a promise".into(),
                known if known == machine.generator => "a generator".into(),
                _ => format!("{sort} of `{}`", class.body.name),
            };
            Thing { kinds: Kinds::NONE, class: Some((class, may_extend)), said, exact: None }
        };
        match self.tree[id].kind {
            ExprKind::Null => return Some(plain(Value::Null)),
            ExprKind::Bool(value) => return Some(plain(Value::Bool(value))),
            ExprKind::Map(_) => return kind(Symbol::MAP, "a map"),
            _ => {}
        }
        Some(match self.resolve(code, machine, id, MAX_STEPS)? {
            Known::Like(value @ (Value::Integer(_) | Value::Decimal(_))) => {
                Thing { kinds: Kinds::named(Symbol::NUMBER)?, ..plain(value) }
            }
            Known::Like(value) => plain(value),
            Known::Class(class) => plain(Value::Class(class)),
            Known::Module(module) => plain(Value::Module(module)),
            Known::Native(native) => plain(Value::Native(native)),
            Known::Function(..) | Known::Part(_) => return kind(Symbol::FUNCTION, "a function"),
            Known::File(_) => return kind(Symbol::MAP, "a map"),
            Known::Instance(class) => of_class(class, false),
            Known::Kind(class) => of_class(class, true),
            Known::This(inside) if inside.is_static => plain(Value::Class(inside.class)),
            Known::This(inside) => of_class(inside.class, true),
            Known::Host(class) => plain(Value::Maker(class)),
            Known::Object(_) | Known::Written(..) | Known::Shaped(..) => return None,
        })
    }

    /// What a report calls something that is not of a type. If the type has values of that kind,
    /// it matters which one it is.
    fn told(&self, code: &Code<'a>, machine: &Machine, thing: &Thing, wanted: &Type) -> String {
        match &thing.exact {
            Some(exact) if self.has_near(code, thing, wanted, MAX_STEPS) => {
                exact.written(&machine.names)
            }
            _ => thing.said.clone(),
        }
    }

    /// Whether a type names a value of the kind of something.
    fn has_near(&self, code: &Code<'a>, thing: &Thing, wanted: &Type, steps: usize) -> bool {
        wanted.parts.iter().any(|part| match part {
            TypePart::Exact(exact, _) => is_near(exact, thing),
            TypePart::Name(name) => {
                self.stands_for(code, name.symbol).is_some_and(|(file, wanted)| {
                    steps > 0 && file.has_near(code, thing, wanted, steps - 1)
                })
            }
            _ => false,
        })
    }

    /// Whether something is sure not to be of a type that this file names.
    fn is_misfit(&self, code: &Code<'a>, machine: &Machine, thing: &Thing, wanted: &Type) -> bool {
        self.is_misfit_of(code, machine, thing, wanted, MAX_STEPS)
    }

    fn is_misfit_of(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        thing: &Thing,
        wanted: &Type,
        steps: usize,
    ) -> bool {
        if wanted.takes_null() && thing.class.is_none() && thing.kinds == Kinds::NULL {
            return false;
        }
        for part in &wanted.parts {
            let name = match part {
                TypePart::Name(name) => name,
                // What is in a value is not looked at.
                TypePart::Filled(name, _) if name.symbol == Symbol::SETS => {
                    if thing.class.is_none() && thing.kinds.has(Kinds::SET) {
                        return false;
                    }
                    continue;
                }
                TypePart::Filled(name, _) => name,
                TypePart::Fields(..) => {
                    if thing.class.is_none() && thing.kinds.has(Kinds::MAP) {
                        return false;
                    }
                    continue;
                }
                TypePart::Exact(exact, _) => {
                    if let Some(known) = &thing.exact {
                        if exact.is_same(*known) {
                            return false;
                        }
                        continue;
                    }
                    if thing.class.is_none() && is_near(exact, thing) {
                        return false;
                    }
                    continue;
                }
            };
            if let Some(kinds) = Kinds::named(name.symbol) {
                if thing.class.is_none() && kinds.has(thing.kinds) {
                    return false;
                }
                continue;
            }
            if let Some((file, wanted)) = self.stands_for(code, name.symbol) {
                let Some(steps) = steps.checked_sub(1) else { return false };
                if !file.is_misfit_of(code, machine, thing, wanted, steps) {
                    return false;
                }
                continue;
            }
            let named = self.named(code, machine, name.symbol, name.span, MAX_STEPS);
            let is_class = matches!(named, Some(Known::Class(_) | Known::Host(_)))
                || matches!(self.globals.known(name.symbol), Some(Value::Trait(_)));
            if !is_class {
                // It may be a name for any type.
                return false;
            }
            if let Some(Known::Host(class)) = named {
                match class.own {
                    Some(own) if thing.class.is_some() || !own.kinds().has(thing.kinds) => continue,
                    _ => return false,
                }
            }
            let Some((class, may_extend)) = thing.class else { continue };
            let Some(Known::Class(other)) = named else {
                // Traits and interfaces are not followed as far.
                match self.globals.known(name.symbol) {
                    Some(Value::Trait(body)) if !may_extend && !class.kinds.contains(&body) => {
                        continue;
                    }
                    _ => return false,
                }
            };
            if class.kinds.contains(&other.body) || may_extend && other.kinds.contains(&class.body)
            {
                return false;
            }
        }
        true
    }

    /// Checks what a call gives to a function that is read from the tree.
    pub(super) fn check_given(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        function: &Function,
        of: &Declared<'a>,
        given: &Given,
    ) -> Outcome<()> {
        for (index, parameter) in function.parameters.iter().enumerate() {
            let Some(wanted) = &parameter.wanted else { continue };
            let is_rest = function.rest && index + 1 == function.parameters.len();
            let name = parameter.name.symbol;
            self.check_argument(code, machine, (of, wanted), name, (index, is_rest), given)?;
        }
        Ok(())
    }

    /// The same for one that was made.
    pub(super) fn check_given_to_method(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        function: &crate::value::Function,
        given: &Given,
    ) -> Outcome<()> {
        let chunk = &function.chunk;
        let Some(of) = code.files.iter().find(|file| Some(file.source) == chunk.source) else {
            return Ok(());
        };
        for (_, check) in &chunk.checks {
            let index = match check.subject {
                Subject::Argument(index) => (index.into(), false),
                Subject::Rest(index) => (index.into(), true),
                _ => continue,
            };
            let wanted = &chunk.types[check.plan as usize].written;
            self.check_argument(code, machine, (of, wanted), check.name, index, given)?;
        }
        Ok(())
    }

    fn check_argument(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        (of, wanted): (&Declared<'a>, &Type),
        name: Symbol,
        (index, is_rest): (usize, bool),
        given: &Given,
    ) -> Outcome<()> {
        let count = if is_rest { usize::MAX } else { 1 };
        for argument in given.arguments.iter().skip(index).take(count) {
            let Some(thing) = self.thing(code, machine, *argument) else { continue };
            if !of.is_misfit(code, machine, &thing, wanted) {
                continue;
            }
            let text = machine.names.text(name);
            let shown = match name {
                Symbol::ARGUMENT => "its argument".into(),
                _ if is_rest => format!("each of `{text}`"),
                _ => format!("`{text}`"),
            };
            let said = wanted.said(&machine.names);
            let message = format!(
                "`{}` expects {shown} to be {said}, got {}",
                given.called,
                of.told(code, machine, &thing, wanted)
            );
            let mut fault = Fault::new(Kind::Type, message);
            let at = Position { source: of.source, span: wanted.span };
            fault.origin = (name != Symbol::ARGUMENT).then(|| machine.typed_at(text, at));
            return Err(Box::new(fault));
        }
        Ok(())
    }

    /// Checks what is about to be put in a field.
    pub(super) fn check_put(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        found: Option<ClassMember>,
        name: Symbol,
        value: ExprId,
    ) -> Outcome<()> {
        let Some(
            ClassMember::Field { wanted: Some(wanted), .. }
            | ClassMember::Static { wanted: Some(wanted), .. },
        ) = found
        else {
            return Ok(());
        };
        let source = wanted.types.chunk.source;
        let Some(of) = code.files.iter().find(|file| Some(file.source) == source) else {
            return Ok(());
        };
        let wanted = &wanted.plan().written;
        match self.thing(code, machine, value) {
            Some(thing) if of.is_misfit(code, machine, &thing, wanted) => {
                let text = machine.names.text(name);
                let said = wanted.said(&machine.names);
                let told = of.told(code, machine, &thing, wanted);
                let message = format!("`{text}` has to be {said}, got {told}");
                let mut fault = Fault::new(Kind::Type, message);
                let at = Position { source: of.source, span: wanted.span };
                fault.origin = Some(machine.typed_at(text, at));
                Err(Box::new(fault))
            }
            _ => Ok(()),
        }
    }

    /// Checks what fields begin as, and what functions give back.
    pub(super) fn look_at_types(&self, checker: &mut Checker, code: &Code<'a>) {
        let mut found: Vec<(Span, Fault)> = Vec::new();
        let machine = &checker.machine;
        let names = &machine.names;
        for member in self.classes.iter().flat_map(|body| body.members) {
            let MemberKind::Field { name, value: Some(value) } = member.kind else { continue };
            let Some(wanted) = &member.wanted else { continue };
            if let Some(thing) = self.thing(code, machine, value)
                && self.is_misfit(code, machine, &thing, wanted)
            {
                let (text, said) = (names.text(name.symbol), wanted.said(names));
                let message = format!(
                    "`{text}` has to be {said}, got {}",
                    self.told(code, machine, &thing, wanted)
                );
                found.push((self.tree[value].whole, Fault::new(Kind::Type, message)));
            }
        }
        for statement in self.tree.statements() {
            let (name, wanted, value) = match statement {
                Stmt::Declare { target, value: Some(value), wanted: Some(wanted), .. } => {
                    let name = match target {
                        Target::Place(Place::Name(name)) => Some(*name),
                        _ => None,
                    };
                    (name, wanted, *value)
                }
                Stmt::Assign { target: Target::Place(Place::Name(name)), value, .. } => {
                    let Some(wanted) = self.type_of_variable(*name) else { continue };
                    (Some(*name), wanted, *value)
                }
                _ => continue,
            };
            if let Some(thing) = self.thing(code, machine, value)
                && self.is_misfit(code, machine, &thing, wanted)
            {
                let shown = name.map(|name| format!("`{}`", names.text(name.symbol)));
                let shown = shown.unwrap_or_else(|| "what is taken apart".into());
                let message = format!(
                    "{shown} has to be {}, got {}",
                    wanted.said(names),
                    self.told(code, machine, &thing, wanted)
                );
                let mut fault = Fault::new(Kind::Type, message);
                if let Some(name) = name {
                    let at = Position { source: self.source, span: wanted.span };
                    fault.origin = Some(machine.typed_at(names.text(name.symbol), at));
                }
                found.push((self.tree[value].whole, fault));
            }
        }
        let functions = self.tree.functions();
        let mut answers = vec![false; functions.len()];
        for statement in self.tree.statements() {
            let (Stmt::Return { value: Some(value), span }
            | Stmt::Yield { value: Some(value), span }) = statement
            else {
                continue;
            };
            let around = functions.iter().enumerate();
            let around = around.filter(|(_, (_, whole))| contains(*whole, *span));
            let Some((index, (function, _))) =
                around.min_by_key(|(_, (_, whole))| whole.end - whole.start)
            else {
                continue;
            };
            answers[index] = true;
            let Some(wanted) = &function.gives else { continue };
            // An `async` function gives back what the promise comes to.
            let is_waited_for = |thing: &Thing| {
                let class = thing.class.map(|class| class.0);
                function.is_async && class.is_some() && class == machine.promise
            };
            if let Some(thing) = self.thing(code, machine, *value)
                && !is_waited_for(&thing)
                && self.is_misfit(code, machine, &thing, wanted)
            {
                let said = wanted.said(names);
                let verb = if function.yields { "yield" } else { "give back" };
                let called = self.called(machine, function);
                let message = format!(
                    "{called} has to {verb} {said}, got {}",
                    self.told(code, machine, &thing, wanted)
                );
                found.push((self.tree[*value].whole, Fault::new(Kind::Type, message)));
            }
        }
        let leaves = |id: &ExprKind| matches!(id, ExprKind::Throw(_) | ExprKind::While { .. });
        let leaving: Vec<Span> =
            self.tree.expressions.iter().filter(|e| leaves(&e.kind)).map(|e| e.whole).collect();
        for ((function, whole), answers) in functions.iter().zip(answers) {
            let Some(wanted) = &function.gives else { continue };
            let end = function.body.span.end;
            let is_promise = function.body.span.start == end;
            let may_leave = leaving.iter().any(|span| contains(*whole, *span));
            if answers || function.yields || is_promise || may_leave || wanted.takes_null() {
                continue;
            }
            let said = wanted.said(names);
            let called = self.called(machine, function);
            let message = format!("{called} has to give back {said}, but gives nothing back");
            found.push((Span { start: end - 1, end }, Fault::new(Kind::Type, message)));
        }
        for (span, fault) in found {
            // The compiler has seen those that are written out.
            let at = Some(Position { source: self.source, span });
            if checker.faults.iter().any(|known| known.position == at) {
                continue;
            }
            checker.note(self.source, span, Box::new(fault));
        }
    }

    /// The type of the variable that a name is at some place, if it has one.
    fn type_of_variable(&self, name: Name) -> Option<&'a Type> {
        let all = self.bindings.get(&name.symbol)?.iter();
        let near = all.filter(|binding| contains(binding.scope, name.span));
        match near.min_by_key(|binding| binding.scope.end - binding.scope.start)?.from {
            From::Value(_, wanted) => wanted,
            _ => None,
        }
    }

    /// What messages call a function.
    fn called(&self, machine: &Machine, function: &Function) -> String {
        let Some(name) = function.name else { return "this function".into() };
        let text = machine.names.text(name.symbol);
        let class = self.classes.iter().find_map(|body| {
            let is_own =
                |member: &&Member| member.function().is_some_and(|own| std::ptr::eq(own, function));
            Some((body.class?.body.name.clone(), &body.members.iter().find(is_own)?.kind))
        });
        match class {
            Some((class, MemberKind::Get(_) | MemberKind::Set(_))) => format!("`{class}.{text}`"),
            Some((class, _)) => format!("`{class}.{text}()`"),
            None => format!("`{text}()`"),
        }
    }
}
