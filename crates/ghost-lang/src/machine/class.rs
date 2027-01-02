//! Making classes and instances, and using their members.
//!
//! Everything here is what happens the first time some code meets a class. What it
//! finds is kept in the [`Site`], where [`Machine::run`] looks first.

use super::{Machine, not_callable};
use crate::bytecode::{ClassPlan, Planned, Reg};
use crate::class::{
    Body, By, CASE_NAME, CASE_VALUE, Class, Declared, Member, Promise, Site, Static, Typed, What,
};
use crate::display;
use crate::fault::{Fault, Kind, Label, Origin, Part};
use crate::library::Args;
use crate::library::arguments::check_count;
use crate::names::{Symbol, Symbols};
use crate::ops;
use crate::parser::clash_help;
use crate::source::{Position, SourceId, Span};
use crate::suggest::nearest;
use crate::tree::{Name, Sort};
use crate::value::{Arity, Function, Gc, Instance, Outcome, Value};
use std::cell::Cell;

/// How a method call goes on.
pub(super) enum Called {
    /// It is over, and its answer is where the object was.
    Done,
    /// A function has taken the place of the object, to be called.
    Function,
    /// The object stays where it is and this is run with it.
    Method(Gc<Function>),
}

/// What code wants with a member.
#[derive(Clone, Copy, PartialEq)]
enum Wish {
    Read,
    Assign,
    Call,
}

/// A class being made.
pub(super) struct Making {
    pub(super) name: Name,
    pub(super) source: Option<SourceId>,
    pub(super) members: Symbols<Member>,
    statics: Symbols<Member>,
    template: Vec<Value>,
    initializers: Vec<Gc<Function>>,
    promises: Vec<Promise>,
    pub(super) kinds: Vec<Gc<Body>>,
}

impl Machine {
    /// Makes a class, a trait, an interface or an enum from the plan for it. What it is
    /// built on is in the registers after the first.
    #[inline(never)]
    pub(super) fn make_class(&mut self, first: Reg, index: u32) -> Outcome<()> {
        let around = self.frames[self.frames.len() - 1].function;
        let plan = &around.chunk.classes[index as usize];
        let source = around.chunk.source;

        let parent = match (&plan.parent, self.get(first + 1)) {
            (None, _) => None,
            (Some(_), Value::Class(parent)) if !parent.is_enum() => Some(parent),
            (Some(name), found) => return Err(self.unsuited(*name, found, "class", source)),
        };
        let wanted = plan.traits.iter().map(|name| (name, "trait"));
        let wanted = wanted.chain(plan.interfaces.iter().map(|name| (name, "interface")));
        let mut used = Vec::with_capacity(plan.traits.len() + plan.interfaces.len());
        for (index, (name, sort)) in wanted.enumerate() {
            match self.get(first + 2 + index as Reg) {
                Value::Trait(found)
                    if found.sort == Sort::Interface && sort == "interface"
                        || found.sort == Sort::Trait && sort == "trait" =>
                {
                    used.push(found);
                }
                found => return Err(self.unsuited(*name, found, sort, source)),
            }
        }
        let interfaces = used.split_off(plan.traits.len());
        let traits = used;

        let body = self.make_body(around, plan, interfaces);
        let body = self.place_body(body);
        if matches!(plan.sort, Sort::Trait | Sort::Interface | Sort::Type) {
            self.set(first, Value::Trait(body));
            return Ok(());
        }

        // What it does not declare it takes from the trait it uses first, and
        // then from its parent.
        let mut making = Making {
            name: plan.name,
            source,
            members: parent.map(|parent| parent.members.clone()).unwrap_or_default(),
            statics: parent.map(|parent| parent.statics.clone()).unwrap_or_default(),
            template: parent.map(|parent| parent.template.clone()).unwrap_or_default(),
            initializers: parent.map(|parent| parent.initializers.clone()).unwrap_or_default(),
            promises: parent.map(|parent| parent.promises.clone()).unwrap_or_default(),
            kinds: parent.map(|parent| parent.kinds.clone()).unwrap_or_default(),
        };
        // A trait's functions look for `super` from the class that uses it, so each
        // class has its own.
        let mut own: Vec<Gc<Function>> = Vec::new();
        for (used, name) in traits.iter().zip(&plan.traits) {
            let initializer = used.initializer.map(|function| self.copy_function(&function));
            own.extend(initializer);
            making.fields(self, *used, initializer, Some(*name))?;
        }
        for (used, name) in traits.iter().zip(&plan.traits).rev() {
            for declared in &used.members {
                let function =
                    declared.what.function().map(|function| self.copy_function(&function));
                own.extend(function);
                making.member(self, declared, *used, function, Some(*name))?;
            }
        }
        if plan.sort == Sort::Enum {
            for (name, place) in [(Symbol::NAME, CASE_NAME), (Symbol::VALUE, CASE_VALUE)] {
                let by = By { body, private: false };
                let field = Member::Field { place, readonly: true, by, wanted: None };
                making.members.insert(name, field);
                making.template.push(Value::Null);
            }
        }
        making.fields(self, body, body.initializer, None)?;
        own.extend(body.initializer);
        own.extend(body.statics);
        for declared in &body.members {
            let function = declared.what.function();
            own.extend(function);
            making.member(self, declared, body, function, None)?;
        }
        for body in [body].into_iter().chain(traits) {
            making.is_also(body);
        }
        making.check_promises(self, plan)?;

        let constructor = making.members.get(&Symbol::CONSTRUCTOR).copied();
        let Making { members, statics, template, initializers, promises, kinds, .. } = making;
        let class = self.place_class(Class {
            body,
            parent,
            members,
            statics,
            constructor: constructor.and_then(|constructor| match constructor {
                Member::Method { function, .. } => Some(function),
                _ => None,
            }),
            is_guarded: matches!(plan.sort, Sort::Abstract | Sort::Enum)
                || constructor.is_some_and(|constructor| constructor.by().private),
            template,
            initializers,
            promises,
            kinds,
        });
        for function in own {
            function.home.set(Some(class));
        }
        self.set(first, Value::Class(class));
        if plan.sort == Sort::Enum {
            self.make_cases(class);
        }
        Ok(())
    }

    /// Makes the only instances that an enum will ever have.
    fn make_cases(&mut self, class: Gc<Class>) {
        for declared in &class.body.members {
            let What::Case(value) = declared.what else { continue };
            let Some(Member::Static { cell, .. }) = class.statics.get(&declared.name) else {
                unreachable!("each case is a static member");
            };
            if let Value::Instance(case) = cell.get() {
                // It was there before the program was changed.
                case.set(&mut self.heap, CASE_VALUE, value);
                continue;
            }
            let name = self.strings.get(declared.name, &self.names, &mut self.heap);
            let case = Instance::new(class);
            case.set(&mut self.heap, CASE_NAME, name);
            case.set(&mut self.heap, CASE_VALUE, value);
            let case = Value::Instance(self.heap.add(case));
            self.heap.assign(cell, case);
        }
    }

    /// Calls a method that every enum has: `cases()` and `from(value)`.
    #[inline(never)]
    pub(super) fn call_enum(
        &mut self,
        class: Gc<Class>,
        name: Symbol,
        first: Reg,
        count: usize,
    ) -> Outcome<bool> {
        let wanted = match name {
            Symbol::CASES => 0,
            Symbol::FROM => 1,
            _ => return Ok(false),
        };
        let called = format!("{}.{}()", class.body.name, self.names.text(name));
        check_count(&called, Arity(wanted, wanted), count)?;
        let cases = class.cases().filter_map(|name| match class.statics.get(&name) {
            Some(Member::Static { cell, .. }) => Some(cell.get()),
            _ => None,
        });
        let answer = if name == Symbol::CASES {
            let cases = cases.collect();
            self.heap.list(cases)
        } else {
            let value = self.get(first + 1);
            let is_it = |case: &Value| matches!(case, Value::Instance(case) if ops::same(case.get(CASE_VALUE), value));
            cases.into_iter().find(is_it).unwrap_or(Value::Null)
        };
        self.set(first, answer);
        Ok(true)
    }

    /// Reports something that a class cannot be built on.
    fn unsuited(
        &self,
        name: Name,
        found: Value,
        wanted: &str,
        source: Option<SourceId>,
    ) -> Box<Fault> {
        let text = self.names.text(name.symbol);
        let (way, article) = match wanted {
            "class" => ("extend", "a"),
            "trait" => ("use", "a"),
            _ => ("implement", "an"),
        };
        if found.is_unset() {
            let mut fault = Fault::new(Kind::Name, format!("there is no {wanted} called `{text}`"));
            if wanted == "class" {
                fault =
                    fault.with_help("a class has to be declared before the class that extends it");
            }
            let visible = self.visible_names(self.frames[self.frames.len() - 1].pc);
            if let Some(meant) = nearest(text, visible.iter().map(|name| self.names.text(*name))) {
                fault = fault.meaning(meant);
            }
            return placed(fault, source, name.span);
        }
        let message = match found {
            Value::Maker(_) => format!("can't {way} `{text}`, which is not written in Ghost"),
            _ => {
                let got = found.described();
                format!("can't {way} `{text}`, which is {got}, not {article} {wanted}")
            }
        };
        let mut fault = Fault::new(Kind::Type, message);
        let instead = match found {
            Value::Class(_) => Some(format!("class … extends {text}")),
            Value::Trait(body) if body.sort == Sort::Trait => Some(format!("use {text};")),
            Value::Trait(body) if body.sort == Sort::Interface => {
                Some(format!("implements {text}"))
            }
            _ => None,
        };
        if let Some(instead) = instead {
            fault = fault.with_help(format!("write `{instead}`"));
        }
        placed(fault, source, name.span)
    }

    fn make_body(
        &mut self,
        around: Gc<Function>,
        plan: &ClassPlan,
        interfaces: Vec<Gc<Body>>,
    ) -> Body {
        let mut make = |index: u32| self.close_over(around, index);
        let members = plan.members.iter().map(|member| Declared {
            name: member.name.symbol,
            span: member.name.span,
            what: match member.what {
                Planned::Field(known) => What::Field(known),
                Planned::Case(value) => What::Case(value),
                Planned::Assigned => What::Assigned,
                Planned::Method(index) => What::Method(make(index)),
                Planned::Get(index) => What::Get(make(index)),
                Planned::Set(index) => What::Set(make(index)),
                Planned::Required(index) => What::Required(make(index)),
            },
            private: member.private,
            is_static: member.is_static,
            readonly: member.readonly,
            wanted: member.wanted,
        });
        let members = members.collect();
        Body {
            sort: plan.sort,
            members,
            interfaces,
            initializer: plan.initializer.map(&mut make),
            statics: plan.statics.map(&mut make),
            types: plan.types.map(&mut make),
            name: self.names.shared(plan.name.symbol),
            was: Vec::new(),
            at: around.chunk.source.map(|source| Position { source, span: plan.whole }),
        }
    }

    fn copy_function(&mut self, function: &Function) -> Gc<Function> {
        self.heap.add(function.clone())
    }

    /// Starts what works out the static fields of a class that was just made.
    #[inline(never)]
    pub(super) fn set_up_class(&mut self, register: Reg) -> Outcome<()> {
        let made = self.get(register);
        let Value::Class(class) = made else { unreachable!("the class was just made") };
        if self.renewal.is_some() && !self.begins_statics(class) {
            return Ok(());
        }
        self.set(register + 1, made);
        let statics = class.body.statics.expect("there are some to set");
        self.enter::<true>(statics, self.base() + register as usize + 1, 0)
    }

    /// Makes an instance and starts whatever sets it up: first what works out
    /// its fields, the oldest ancestor's first, and then the constructor.
    #[inline(never)]
    pub(super) fn construct(&mut self, to: Reg, first: Reg, count: usize) -> Outcome<()> {
        let class = match self.get(first) {
            Value::Class(class) if !class.is_guarded => class,
            Value::Class(class) => {
                self.check_makeable(&class)?;
                class
            }
            Value::Maker(class) => {
                let start = self.base() + first as usize + 1;
                let made = self.make_host(class, start, count)?;
                self.set(to, made);
                return Ok(());
            }
            other => return Err(not_a_class(other)),
        };
        let instance = Value::Instance(self.heap.instance(class));
        self.set(to, instance);
        self.set(first, instance);

        let depth = self.frames.len();
        let started = self.set_up(class, instance, self.base() + first as usize, count);
        if started.is_err() {
            // Whatever did start has not run, so the fault is not in there.
            self.frames.truncate(depth);
        }
        started
    }

    fn set_up(
        &mut self,
        class: Gc<Class>,
        instance: Value,
        base: usize,
        count: usize,
    ) -> Outcome<()> {
        if let Some(constructor) = class.constructor {
            self.enter::<true>(constructor, base, count)?;
        }
        // The last to be entered is the first to run.
        for initializer in class.initializers.iter().rev() {
            let base = self.above().max(base);
            self.put(base, instance);
            self.enter::<true>(*initializer, base, 0)?;
        }
        Ok(())
    }

    /// The first place on the stack that no call uses.
    pub(super) fn above(&self) -> usize {
        self.frames.last().map_or(0, |frame| frame.base + frame.function.chunk.registers)
    }

    /// Puts a value on the stack, which may not go that far yet.
    fn put(&mut self, place: usize, value: Value) {
        if place >= self.stack.len() {
            self.grow(place + 1);
        }
        self.stack[place] = value;
    }

    /// Starts a getter, or a setter with the new value.
    fn enter_accessor(
        &mut self,
        function: Gc<Function>,
        object: Value,
        value: Option<Value>,
    ) -> Outcome<bool> {
        let base = self.above();
        self.put(base, object);
        if let Some(value) = value {
            self.put(base + 1, value);
        }
        self.enter::<true>(function, base, usize::from(value.is_some()))?;
        Ok(true)
    }

    // Who may do what

    pub(super) fn check_makeable(&self, class: &Class) -> Outcome<()> {
        let name = &class.body.name;
        if class.body.sort == Sort::Abstract {
            let message = format!("can't make an instance of `{name}`, which is abstract");
            let help = "make one of a class that extends it";
            return Err(Box::new(Fault::new(Kind::Type, message).with_help(help)));
        }
        if class.is_enum() {
            let message = format!("can't make an instance of `{name}`, which is an enum");
            let help = format!("use one of its cases, as in `{name}.{}`", self.a_case(class));
            return Err(Box::new(Fault::new(Kind::Type, message).with_help(help)));
        }
        let by = class.members[&Symbol::CONSTRUCTOR].by();
        if self.may_use(by) {
            return Ok(());
        }
        let owner = &by.body.name;
        let message = format!("the constructor of `{owner}` is private");
        let fault = Fault::new(Kind::Property, message);
        let fault = fault.with_help(format!("only the code of `{owner}` can make one"));
        Err(Box::new(self.with_declaration(fault, by, Symbol::CONSTRUCTOR)))
    }

    /// The name of the first case of an enum, for an example.
    fn a_case(&self, class: &Class) -> &str {
        class.cases().next().map_or("Name", |name| self.names.text(name))
    }

    /// Whether the code that is running can use a member. What it remembers of
    /// that has to be the same every time, so only where the code is counts.
    fn may_use(&self, by: By) -> bool {
        !by.private || self.is_inside(&by.body)
    }

    /// Whether the code that is running is written in a class or trait.
    fn is_inside(&self, body: &Body) -> bool {
        let outside = self.frames.last().map(|frame| &frame.function.chunk.outside);
        let outside = outside.into_iter().flat_map(|outside| outside.iter().copied());
        let mut places = self.position().into_iter().chain(outside);
        if body.at.is_none() {
            // Classes of Ghost's own are nowhere, and all code that is nowhere is theirs.
            return self.frames.last().is_some_and(|frame| frame.function.chunk.source.is_none());
        }
        places.any(|at| {
            body.at.iter().chain(&body.was).any(|owner| {
                at.source == owner.source
                    && owner.span.start <= at.span.start
                    && at.span.end <= owner.span.end
            })
        })
    }

    fn private(&self, name: Symbol, by: By) -> Box<Fault> {
        let (text, owner) = (self.names.text(name), &by.body.name);
        let fault = Fault::new(Kind::Property, format!("`{text}` is private to `{owner}`"));
        let fault = fault.with_help(format!("only code inside `{owner}` can use it"));
        self.about_member(fault, by, name)
    }

    fn no_getter(&self, name: Symbol, by: By) -> Box<Fault> {
        let text = self.names.text(name);
        let fault = Fault::new(Kind::Property, format!("`{text}` has a setter and no getter"));
        let fault = fault.with_help(format!("add one to read it: `get {text}() {{…}}`"));
        self.about_member(fault, by, name)
    }

    /// Adds where a member was declared to a fault about it.
    fn about_member(&self, fault: Fault, by: By, name: Symbol) -> Box<Fault> {
        let mut fault = self.with_declaration(fault, by, name);
        // The name is at fault, and not the dot.
        fault.position = self.position();
        Box::new(fault)
    }

    fn with_declaration(&self, mut fault: Fault, by: By, name: Symbol) -> Fault {
        fault.origin = by.body.declares(name).map(|position| Origin {
            name: self.names.text(name).into(),
            what: "is declared",
            label: Label { position, what: String::new(), value: String::new() },
        });
        fault
    }

    // Reading and assigning

    /// Reads a property of an instance or a class, or starts the getter that does.
    /// It answers whether it did that.
    pub(super) fn read_member(&mut self, object: Value, to: Reg, site: &Site) -> Outcome<bool> {
        let (class, found) = match object {
            Value::Class(class) => {
                if let Some(Static::Field(cell)) = site.on_class(class) {
                    self.set(to, cell.get());
                    return Ok(false);
                }
                (class, class.statics.get(&site.name).copied())
            }
            Value::Instance(instance) => {
                if let Some(getter) = site.accessor(instance.class) {
                    return self.enter_accessor(getter, object, None);
                }
                (instance.class, instance.class.members.get(&site.name).copied())
            }
            _ => unreachable!("nothing else has members"),
        };
        self.check_read(class, object, found, site.name, false)?;
        let value = match found {
            Some(Member::Accessor { get: Some((getter, _)), .. }) => {
                if let Value::Instance(_) = object {
                    site.found_accessor(class, getter);
                }
                return self.enter_accessor(getter, object, None);
            }
            Some(Member::Field { place, .. }) => {
                let Value::Instance(instance) = object else {
                    unreachable!("a class only has static ones")
                };
                site.found_field(class, place);
                instance.get(place)
            }
            Some(Member::Static { cell, .. }) => {
                site.found_on_class(class, Static::Field(cell));
                cell.get()
            }
            Some(Member::Method { function, .. }) => self.bind(function, object),
            _ => unreachable!("nothing else can be read"),
        };
        self.set(to, value);
        Ok(false)
    }

    /// Assigns to a property of an instance or a class, or starts the setter that
    /// does. It `is_first` where a `readonly` field gets its value.
    pub(super) fn assign_member(
        &mut self,
        object: Value,
        value: Value,
        site: &Site,
        is_first: bool,
    ) -> Outcome<bool> {
        let (class, found) = match object {
            Value::Class(class) => {
                if let Some(Static::Field(cell)) = site.on_class(class) {
                    self.heap.assign(&cell, value);
                    return Ok(false);
                }
                (class, class.statics.get(&site.name).copied())
            }
            Value::Instance(instance) => {
                if let Some((place, wanted)) = site.typed(instance.class) {
                    self.check_field(site.name, wanted, value)?;
                    instance.set(&mut self.heap, place, value);
                    return Ok(false);
                }
                if let Some(setter) = site.accessor(instance.class) {
                    return self.enter_accessor(setter, object, Some(value));
                }
                (instance.class, instance.class.members.get(&site.name).copied())
            }
            _ => unreachable!("nothing else has members"),
        };
        self.check_assigned(class, object, found, site.name, is_first)?;
        match found {
            Some(Member::Accessor { set: Some((setter, _)), .. }) => {
                if let Value::Instance(_) = object {
                    site.found_accessor(class, setter);
                }
                return self.enter_accessor(setter, object, Some(value));
            }
            Some(Member::Field { place, wanted, .. }) => {
                let Value::Instance(instance) = object else {
                    unreachable!("a class only has static ones")
                };
                if let Some(wanted) = wanted {
                    self.check_field(site.name, wanted, value)?;
                    site.found_typed(class, place, wanted);
                } else {
                    site.found_field(class, place);
                }
                instance.set(&mut self.heap, place, value);
            }
            Some(Member::Static { cell, wanted, .. }) => {
                // One with a type is looked up every time.
                match wanted {
                    Some(wanted) => self.check_field(site.name, wanted, value)?,
                    None => site.found_on_class(class, Static::Field(cell)),
                }
                self.heap.assign(&cell, value);
            }
            _ => unreachable!("nothing else can be assigned to"),
        }
        Ok(false)
    }

    /// Assigns to a property of an instance for a function of the host's. That is never inside
    /// of its class, whoever calls it.
    pub fn assign_for_host(
        &mut self,
        caller: Args,
        object: Value,
        name: Symbol,
        value: Value,
    ) -> Outcome<()> {
        let Value::Instance(instance) = object else {
            let message = format!("can't set a property on {}", object.described());
            return Err(Box::new(Fault::new(Kind::Type, message)));
        };
        let class = instance.class;
        let found = class.members.get(&name).copied();
        if let Some(member) = found
            && member.by().private
        {
            return Err(self.private(name, member.by()));
        }
        self.check_assigned(class, object, found, name, false)?;
        match found {
            Some(Member::Accessor { set: Some((setter, _)), .. }) => {
                let setter = self.bind(setter, object);
                self.hold(vec![setter, value]);
                self.call(caller, setter, &[value])?;
            }
            Some(Member::Field { place, wanted, .. }) => {
                if let Some(wanted) = wanted {
                    self.check_field(name, wanted, value)?;
                }
                instance.set(&mut self.heap, place, value);
            }
            _ => unreachable!("nothing else can be assigned to"),
        }
        Ok(())
    }

    /// Checks that the code here can assign to a member that was `found`.
    pub(super) fn check_assigned(
        &self,
        class: Gc<Class>,
        object: Value,
        found: Option<Member>,
        name: Symbol,
        is_first: bool,
    ) -> Outcome<()> {
        let text = self.names.text(name);
        match found {
            None => Err(self.no_member(&class, object, name, Wish::Assign)),
            Some(Member::Accessor { get, set: None }) => {
                let by = get.expect("it has one of them").1;
                let message = format!("`{text}` has a getter and no setter");
                let mut fault = Fault::new(Kind::Property, message);
                // Nobody can add one to a class of Ghost's own.
                fault.help = Some(match by.body.at {
                    Some(_) => format!("add one to assign to it: `set {text}(value) {{…}}`"),
                    None => format!("only `{}` itself decides what it is", by.body.name),
                });
                Err(self.about_member(fault, by, name))
            }
            Some(Member::Accessor { set: Some((_, by)), .. }) => {
                if self.may_use(by) {
                    Ok(())
                } else {
                    Err(self.private(name, by))
                }
            }
            Some(member) if !self.may_use(member.by()) => Err(self.private(name, member.by())),
            Some(Member::Method { by, .. }) => {
                let message = format!("`{text}` is a method, so it can't be assigned to");
                let help = "a function that can change belongs in a field";
                let fault = Fault::new(Kind::Property, message).with_help(help);
                Err(self.about_member(fault, by, name))
            }
            Some(
                Member::Field { readonly: true, by, .. }
                | Member::Static { readonly: true, by, .. },
            ) if !is_first || !self.is_inside(&by.body) => {
                let message = format!("`{text}` is readonly, so it can't be assigned to again");
                let fault = Fault::new(Kind::Property, message);
                let owner = &by.body.name;
                let fault = fault.with_help(if class.is_enum() {
                    "an enum and its cases never change".into()
                } else if let Value::Class(_) = object {
                    "it keeps the value it was declared with".into()
                } else {
                    format!("only the constructor of `{owner}` can set it, as `this.{text} = …`")
                });
                Err(self.about_member(fault, by, name))
            }
            Some(_) => Ok(()),
        }
    }

    /// Checks that the code here can read a member that was `found`, or call it.
    pub(super) fn check_read(
        &self,
        class: Gc<Class>,
        object: Value,
        found: Option<Member>,
        name: Symbol,
        is_called: bool,
    ) -> Outcome<()> {
        match found {
            None if is_called => Err(self.no_member(&class, object, name, Wish::Call)),
            None => Err(self.no_member(&class, object, name, Wish::Read)),
            Some(Member::Accessor { get: None, set }) => {
                Err(self.no_getter(name, set.expect("it has one of them").1))
            }
            Some(member) if !self.may_use(member.by()) => Err(self.private(name, member.by())),
            Some(_) => Ok(()),
        }
    }

    /// Makes a method into a function that keeps hold of what it was read from.
    pub(crate) fn bind(&mut self, method: Gc<Function>, receiver: Value) -> Value {
        let bound = Function { receiver, ..(*method).clone() };
        Value::Function(self.heap.add(bound))
    }

    /// Finds the method of an instance or a class that a call means.
    pub(super) fn find_method(
        &mut self,
        object: Value,
        site: &Site,
        first: Reg,
        count: usize,
    ) -> Outcome<Option<Called>> {
        let found = match object {
            Value::Class(class) => {
                if let Some(Static::Method(method)) = site.on_class(class) {
                    return Ok(Some(Called::Method(method)));
                }
                class.statics.get(&site.name).copied()
            }
            Value::Instance(instance) => instance.class.members.get(&site.name).copied(),
            _ => unreachable!("nothing else has members"),
        };
        let Some(member) = found else { return Ok(None) };
        let value = match member {
            Member::Accessor { get: None, set } => {
                return Err(self.no_getter(site.name, set.expect("it has one of them").1));
            }
            Member::Accessor { get: Some((getter, by)), .. } => {
                if !self.may_use(by) {
                    return Err(self.private(site.name, by));
                }
                let getter = self.bind(getter, object);
                let start = self.base() + first as usize + 1;
                self.call(Args { name: "a getter", start, count }, getter, &[])?
            }
            _ if !self.may_use(member.by()) => return Err(self.private(site.name, member.by())),
            Member::Method { function, .. } => {
                match object {
                    Value::Instance(instance) => site.found_method(instance.class, function),
                    Value::Class(class) => site.found_on_class(class, Static::Method(function)),
                    _ => {}
                }
                return Ok(Some(Called::Method(function)));
            }
            Member::Static { cell, .. } => cell.get(),
            Member::Field { place, .. } => {
                let Value::Instance(instance) = object else {
                    unreachable!("a class only has static ones")
                };
                instance.get(place)
            }
        };
        // A function kept in a field is called as any other.
        if !matches!(value, Value::Function(_) | Value::Native(_) | Value::Class(_)) {
            let text = self.names.text(site.name);
            let sort = member.sort();
            let message = format!("`{text}` is a {sort} with {}, not a method", value.described());
            let help = format!("read it without the brackets: `{text}`");
            let fault = Fault::new(Kind::Type, message).with_help(help);
            return Err(self.about_member(fault, member.by(), site.name));
        }
        self.set(first, value);
        Ok(Some(Called::Function))
    }

    // `super`

    /// Faults unless the class that declared the running method extends another.
    #[inline(never)]
    pub(super) fn check_super(&mut self, object: Reg) -> Outcome<()> {
        if self.parent().is_some() {
            return Ok(());
        }
        let class = match self.get(object) {
            Value::Instance(instance) => instance.class,
            Value::Class(class) => class,
            other => return Err(not_callable(other)),
        };
        let name = &class.body.name;
        let fault = Fault::new(Kind::Name, format!("class `{name}` has no superclass"));
        Err(Box::new(fault.with_help(format!("declare one with `class {name} extends Parent`"))))
    }

    /// The class that `super` means in the running function.
    pub(super) fn parent(&self) -> Option<Gc<Class>> {
        self.frames[self.frames.len() - 1].function.home.get()?.parent
    }

    /// What `super` has of a name, in an instance or in a class.
    fn super_member(&self, object: Value, name: Symbol) -> (Gc<Class>, Option<Member>) {
        let parent = self.parent().expect("it was just checked");
        let table = match object {
            Value::Class(_) => &parent.statics,
            _ => &parent.members,
        };
        (parent, table.get(&name).copied())
    }

    /// Finds the method that a call through `super` means.
    #[inline(never)]
    pub(super) fn find_super(&mut self, first: Reg, count: usize, site: &Site) -> Outcome<Called> {
        let object = self.get(first);
        let (parent, found) = self.super_member(object, site.name);
        if let (Some(method), Value::Instance(_)) = (site.method(parent), object) {
            return Ok(Called::Method(method));
        }
        match found {
            Some(member) if !self.may_use(member.by()) => Err(self.private(site.name, member.by())),
            Some(Member::Method { function, .. }) => {
                if let Value::Instance(_) = object {
                    site.found_method(parent, function);
                }
                Ok(Called::Method(function))
            }
            // As for `new`, a class without one has nothing to do.
            None if site.name == Symbol::CONSTRUCTOR => {
                self.set(first, Value::Null);
                Ok(Called::Done)
            }
            None if site.name != Symbol::TO_STRING => {
                Err(self.no_member(&parent, object, site.name, Wish::Call))
            }
            // A field or a getter is the same through `this`.
            Some(_) => match self.find_method(object, site, first, count)? {
                Some(called) => Ok(called),
                None => Err(self.no_member(&parent, object, site.name, Wish::Call)),
            },
            // The one that every value has, and not the one of the class itself, which
            // may be what is running.
            None => {
                let name = format!("{}.toString()", object.type_name());
                check_count(&name, Arity(0, 0), count)?;
                let text = self.text(display::text(object))?;
                self.set(first, text);
                Ok(Called::Done)
            }
        }
    }

    /// Reads `super.name`, or starts the getter that does.
    #[inline(never)]
    pub(super) fn get_super(&mut self, to: Reg, object: Reg, site: &Site) -> Outcome<bool> {
        let object = self.get(object);
        let (parent, found) = self.super_member(object, site.name);
        let value = match found {
            None => return Err(self.no_member(&parent, object, site.name, Wish::Read)),
            Some(Member::Accessor { get: Some((getter, by)), .. }) if self.may_use(by) => {
                return self.enter_accessor(getter, object, None);
            }
            Some(Member::Method { function, by }) if self.may_use(by) => {
                self.bind(function, object)
            }
            // A field is the same through `this`, and so is whatever is wrong.
            Some(_) => return self.read_member(object, to, site),
        };
        self.set(to, value);
        Ok(false)
    }

    /// Assigns to `super.name`, or starts the setter that does.
    #[inline(never)]
    pub(super) fn set_super(&mut self, object: Reg, value: Reg, site: &Site) -> Outcome<bool> {
        let (object, value) = (self.get(object), self.get(value));
        let (parent, found) = self.super_member(object, site.name);
        match found {
            None => Err(self.no_member(&parent, object, site.name, Wish::Assign)),
            Some(Member::Accessor { set: Some((setter, by)), .. }) if self.may_use(by) => {
                self.enter_accessor(setter, object, Some(value))
            }
            Some(_) => self.assign_member(object, value, site, false),
        }
    }

    // `is`

    /// `value is Type`
    #[inline(never)]
    pub(super) fn is_a(&self, value: Value, wanted: Value) -> Outcome<bool> {
        let wanted = match wanted {
            Value::Class(class) => class.body,
            Value::Trait(_) if let Some(holds) = self.is_named(value, wanted)? => return Ok(holds),
            Value::Trait(body) => body,
            Value::Maker(class) => {
                let is_object = matches!(value, Value::Object(object) if object.class == class);
                return Ok(is_object || class.makes(&value));
            }
            other => {
                let message =
                    format!("`is` needs a class or a type on the right, got {}", other.described());
                let mut fault = Fault::new(Kind::Type, message).about(Part::Right, other);
                if let Value::String(_) = other {
                    let name = display::brief(other);
                    fault = fault.with_help(format!("write `type(value) == {name}` instead"));
                }
                return Err(Box::new(fault));
            }
        };
        Ok(matches!(value, Value::Instance(instance) if instance.class.kinds.contains(&wanted)))
    }

    // Text

    /// What the `toString()` of an instance's own class answers, if it has one.
    pub fn own_text(&mut self, args: Args, object: Gc<Instance>) -> Outcome<Option<Value>> {
        let method = match object.class.members.get(&Symbol::TO_STRING) {
            Some(&Member::Method { function, by }) if !by.private => function,
            _ => return Ok(None),
        };
        let method = self.bind(method, Value::Instance(object));
        match self.call(Args { name: super::TO_STRING, ..args }, method, &[])? {
            text @ Value::String(_) => Ok(Some(text)),
            other => {
                let name = &object.class.body.name;
                let message = format!(
                    "`{name}.toString()` has to answer a string, got {}",
                    other.described()
                );
                Err(Box::new(Fault::new(Kind::Type, message)))
            }
        }
    }

    // Faults

    /// The method that a call means is not there.
    pub(super) fn no_such_method(&self, object: Value, name: Symbol) -> Box<Fault> {
        let class = match object {
            Value::Instance(instance) => instance.class,
            Value::Class(class) => class,
            _ => unreachable!("nothing else has members"),
        };
        self.no_member(&class, object, name, Wish::Call)
    }

    fn no_member(&self, class: &Class, object: Value, name: Symbol, wish: Wish) -> Box<Fault> {
        let is_one = |waiting: Option<Gc<Class>>| waiting.is_some_and(|w| w.body == class.body);
        let waits = match object {
            Value::Class(_) => None,
            _ if is_one(self.promise) => Some(("a promise", crate::explain::AWAIT_HELP)),
            _ if is_one(self.generator) => {
                Some(("a generator", "`[...it]` makes a list of all its values"))
            }
            _ => None,
        };
        // What it is says more than which class it is of.
        if let Some((what, help)) = waits {
            let sort = if wish == Wish::Call { "method" } else { "property" };
            let message = format!("{what} has no {sort} `{}`", self.names.text(name));
            let mut fault = Fault::new(Kind::Property, message);
            fault.position = self.position();
            return Box::new(fault.with_help(help));
        }
        let on_class = matches!(object, Value::Class(_));
        let (table, other) = if on_class {
            (&class.statics, &class.members)
        } else {
            (&class.members, &class.statics)
        };
        let (owner, text) = (&class.body.name, self.names.text(name));
        let sort = if wish == Wish::Call { "method" } else { "property" };
        let word = if on_class { "static " } else { "" };
        let message = match object {
            _ if !class.is_enum() => format!("class `{owner}` has no {word}{sort} `{text}`"),
            Value::Class(_) if wish != Wish::Call => format!("enum `{owner}` has no case `{text}`"),
            Value::Class(_) => format!("enum `{owner}` has no {word}{sort} `{text}`"),
            _ => format!("the cases of `{owner}` have no {sort} `{text}`"),
        };
        let mut fault = Fault::new(Kind::Property, message);
        fault.position = self.position();

        if on_class && class.is_enum() && matches!(name, Symbol::CASES | Symbol::FROM) {
            return Box::new(fault.with_help(format!("it is a method: `{owner}.{text}(…)`")));
        }
        let brackets = if wish == Wish::Call { "()" } else { "" };
        if let Some(member) = other.get(&name) {
            let help = if on_class && class.is_enum() {
                let case = self.a_case(class);
                format!("each case has one, as in `{owner}.{case}.{text}{brackets}`")
            } else if class.is_enum() {
                format!("it belongs to the enum: `{owner}.{text}{brackets}`")
            } else if on_class {
                format!("it belongs to each instance, as in `new {owner}().{text}{brackets}`")
            } else {
                format!("it is static, so it belongs to the class: `{owner}.{text}{brackets}`")
            };
            return Box::new(self.with_declaration(fault.with_help(help), member.by(), name));
        }
        let usable = |entry: &(&Symbol, &Member)| {
            *entry.0 != Symbol::CONSTRUCTOR && self.may_use(entry.1.by())
        };
        let mut known: Vec<_> = table.iter().filter(usable).map(|entry| *entry.0).collect();
        // The order of a table is not the same every time.
        known.sort_unstable_by_key(|name| name.index());
        let known = known.into_iter().map(|name| self.names.text(name));
        Box::new(match nearest(text, known) {
            Some(meant) => fault.meaning(meant),
            None if class.is_enum() => fault,
            None if wish == Wish::Assign && on_class => {
                fault.with_help(format!("declare it in the class: `static {text} = …;`"))
            }
            None if wish == Wish::Assign => fault.with_help(format!(
                "declare it in the class: `{text};`, or use a map for names that are not known \
                 beforehand"
            )),
            None => fault,
        })
    }
}

impl Making {
    /// Adds the fields of a body that get a value before the constructor runs, which
    /// come first in an instance.
    fn fields(
        &mut self,
        machine: &mut Machine,
        body: Gc<Body>,
        initializer: Option<Gc<Function>>,
        used_as: Option<Name>,
    ) -> Outcome<()> {
        // Something that runs before could look at a field that is not set yet,
        // so known values can only be put in beforehand if nothing does.
        let is_known =
            |member: &Declared| member.is_static || !matches!(member.what, What::Field(None));
        let all_known = self.initializers.is_empty() && body.members.iter().all(is_known);
        for declared in &body.members {
            let What::Field(known) = declared.what else { continue };
            self.member(machine, declared, body, None, used_as)?;
            if let (Some(known), None) = (known, declared.wanted) {
                self.check_first(machine, declared, known, used_as)?;
            }
            if let (Some(Member::Field { place, .. }), Some(known), true, false) =
                (self.members.get(&declared.name), known, all_known, declared.is_static)
            {
                self.template[*place as usize] = known;
            }
        }
        if !all_known {
            self.initializers.extend(initializer);
        }
        Ok(())
    }

    /// Adds a member, which replaces one that was there if it may. A trait it comes
    /// from is one the class has `used_as` that name.
    fn member(
        &mut self,
        machine: &mut Machine,
        declared: &Declared,
        body: Gc<Body>,
        function: Option<Gc<Function>>,
        used_as: Option<Name>,
    ) -> Outcome<()> {
        let Declared { name, private, is_static, readonly, .. } = *declared;
        let table = if is_static { &self.statics } else { &self.members };
        let known = table.get(&name).copied();
        if name != Symbol::CONSTRUCTOR
            && let Some(known) = &known
        {
            self.check_replaced(machine, declared, known, body, used_as)?;
        }
        let by = By { body, private };
        let wanted = declared.wanted.zip(body.types).map(|(plan, types)| Typed { types, plan });
        let made = match (declared.what, function) {
            (What::Assigned, _) if known.is_some() => return Ok(()),
            (What::Required(function), _) => {
                self.promises.push(Promise { name, function, by: body });
                return Ok(());
            }
            (What::Field(_) | What::Case(_), _) if is_static => match known {
                // It is only met again on the way through the other members.
                Some(known @ Member::Static { .. }) if known.by().body == body => return Ok(()),
                _ => {
                    let cell = machine.heap.add(Cell::new(Value::Null));
                    Member::Static { cell, readonly, by, wanted }
                }
            },
            (What::Field(_) | What::Assigned, _) => {
                let (place, inherited) = match known {
                    Some(Member::Field { place, wanted, .. }) => (place, wanted),
                    _ => {
                        self.template.push(Value::Null);
                        (self.template.len() as u32 - 1, None)
                    }
                };
                // Code that knows the parent counts on its type.
                Member::Field { place, readonly, by, wanted: wanted.or(inherited) }
            }
            (What::Method(_), Some(function)) => Member::Method { function, by },
            // The other half can come from somewhere else.
            (What::Get(_), Some(function)) => {
                let set = match known {
                    Some(Member::Accessor { set, .. }) => set,
                    _ => None,
                };
                Member::Accessor { get: Some((function, by)), set }
            }
            (What::Set(_), Some(function)) => {
                let get = match known {
                    Some(Member::Accessor { get, .. }) => get,
                    _ => None,
                };
                Member::Accessor { get, set: Some((function, by)) }
            }
            _ => unreachable!("the rest come with a function"),
        };
        let table = if is_static { &mut self.statics } else { &mut self.members };
        table.insert(name, made);
        Ok(())
    }

    /// Reports a member that cannot take the place of the one that is there. A name
    /// means one thing in an object, whoever looks at it.
    fn check_replaced(
        &self,
        machine: &Machine,
        declared: &Declared,
        known: &Member,
        body: Gc<Body>,
        used_as: Option<Name>,
    ) -> Outcome<()> {
        let by = match (known, declared.what) {
            (Member::Accessor { get: Some((_, by)), .. }, What::Get(_))
            | (Member::Accessor { set: Some((_, by)), .. }, What::Set(_)) => *by,
            _ => known.by(),
        };
        if by.body == body {
            return Ok(());
        }
        let text = machine.names.text(declared.name);
        let (owner, this) = (&by.body.name, &body.name);
        let span = used_as.map_or(declared.span, |name| name.span);
        let report = |message: String, help: String| {
            let fault = Fault::new(Kind::Type, message).with_help(help);
            Err(placed(machine.with_declaration(fault, by, declared.name), self.source, span))
        };
        let (sort, other) = (declared.what.sort(), known.sort());
        let is_accessor = |sort| matches!(sort, "getter" | "setter");
        let is_half = is_accessor(sort) && is_accessor(other);
        let changes = is_accessor(other) && matches!(declared.what, What::Assigned);
        if by.private {
            let class = machine.names.text(self.name.symbol);
            let message =
                format!("`{text}` is private to `{owner}`, so `{class}` can't have one too");
            return report(message, "give one of them another name".into());
        }
        if sort != other && !is_half && !changes {
            let message = match used_as {
                None => {
                    format!("`{text}` is declared as a {sort} here and as a {other} on `{owner}`")
                }
                Some(_) => {
                    format!("`{text}` is a {sort} on `{this}` and a {other} on `{owner}`")
                }
            };
            // One that is not in a program can't be renamed.
            let help = match by.body.at {
                Some(_) => clash_help(text, sort, other),
                None => "give this one another name".into(),
            };
            return report(message, help);
        }
        if let Some((message, span)) = self.changed_type(machine, declared, known, body, by, text) {
            let fault =
                machine.with_declaration(Fault::new(Kind::Type, message), by, declared.name);
            return Err(placed(fault, self.source, used_as.map_or(span, |name| name.span)));
        }
        if declared.private {
            let place = if used_as.is_some() { format!("on `{this}`") } else { "here".into() };
            let message =
                format!("`{text}` is public on `{owner}`, so it can't be private {place}");
            return report(message, "give one of them another name".into());
        }
        Ok(())
    }

    /// Notes that instances are what a body says, and everything that is built on.
    fn is_also(&mut self, body: Gc<Body>) {
        let mut waiting = vec![body];
        while let Some(body) = waiting.pop() {
            if self.kinds.contains(&body) {
                continue;
            }
            self.kinds.push(body);
            waiting.extend(body.interfaces.iter().rev());
            if body.sort == Sort::Interface {
                self.promises.extend(body.members.iter().filter_map(|member| {
                    let What::Required(function) = member.what else { return None };
                    Some(Promise { name: member.name, function, by: body })
                }));
            }
        }
    }

    /// Checks that every method that has to be there is, and can be called as was
    /// promised. An abstract class can leave some out.
    fn check_promises(&self, machine: &Machine, plan: &ClassPlan) -> Outcome<()> {
        let class = machine.names.text(self.name.symbol);
        let mut missing: Vec<&Promise> = Vec::new();
        for promise in &self.promises {
            let text = machine.names.text(promise.name);
            let owner = &promise.by.name;
            let own = plan.members.iter().find(|member| {
                member.name.symbol == promise.name
                    && !member.is_static
                    && !matches!(member.what, Planned::Required(_))
            });
            let span = own.map_or(self.name.span, |member| member.name.span);
            let report = |message: String| {
                let mut fault = Fault::new(Kind::Type, message);
                let by = By { body: promise.by, private: false };
                fault = machine.with_declaration(fault, by, promise.name);
                placed(fault, self.source, span)
            };
            match self.members.get(&promise.name) {
                None if plan.sort == Sort::Abstract => {}
                None => {
                    if !missing.iter().any(|known| known.name == promise.name) {
                        missing.push(promise);
                    }
                }
                Some(Member::Method { function, by }) => {
                    if by.private {
                        return Err(report(format!(
                            "`{text}` is private, but `{owner}` promises it"
                        )));
                    }
                    let needed = function.chunk.required;
                    let given = promise.function.chunk.required;
                    if needed > given {
                        let enough = match given {
                            0 => "it needs none".into(),
                            1 => "1 is enough".into(),
                            given => format!("{given} are enough"),
                        };
                        let mut fault = report(format!(
                            "`{class}.{text}()` needs {needed} argument{}, but `{owner}` promises \
                             that {enough}",
                            if needed == 1 { "" } else { "s" },
                        ));
                        fault.help =
                            Some("give the rest a value to start with, as in `x = 0`".into());
                        return Err(fault);
                    }
                    let (own, promised) = (*function, promise.function);
                    if let Some((message, _)) =
                        self.changed_types(machine, own, promised, owner, &format!("{text}()"))
                    {
                        return Err(report(message));
                    }
                }
                Some(other) => {
                    let sort = other.sort();
                    return Err(report(format!(
                        "`{text}` is a {sort}, but `{owner}` promises a method"
                    )));
                }
            }
        }
        if missing.is_empty() {
            return Ok(());
        }

        // Those from one place are named together, in the order they were met.
        let mut owners: Vec<(Gc<Body>, Vec<String>)> = Vec::new();
        for promise in &missing {
            let method = format!("`{}()`", machine.names.text(promise.name));
            match owners.iter_mut().find(|owner| owner.0 == promise.by) {
                Some(owner) => owner.1.push(method),
                None => owners.push((promise.by, vec![method])),
            }
        }
        let parts: Vec<_> = owners
            .iter()
            .map(|(owner, methods)| format!("{} from `{}`", listed(methods), owner.name))
            .collect();
        let sort = if plan.sort == Sort::Enum { "enum" } else { "class" };
        let message = format!("{sort} `{class}` leaves out {}", listed(&parts));
        let it = if missing.len() == 1 { "it" } else { "them" };
        let help = match plan.sort {
            Sort::Enum => format!("write {it} after the cases"),
            _ => format!("write {it}, or make this an `abstract class`"),
        };
        let fault = Fault::new(Kind::Type, message).with_help(help);
        Err(placed(fault, self.source, self.name.span))
    }
}

/// For `new` with something that is not a class.
pub(super) fn not_a_class(value: Value) -> Box<Fault> {
    let message = format!("can't make an instance of {}, which is not a class", value.described());
    let help = "`new` needs a class, as in `new Point(1, 2)`";
    let fault = Fault::new(Kind::Type, message).with_help(help);
    Box::new(fault.about(Part::Callee, value))
}

/// `a, b and c`
fn listed(parts: &[String]) -> String {
    match parts {
        [all @ .., last] if !all.is_empty() => format!("{} and {last}", all.join(", ")),
        _ => parts.concat(),
    }
}

pub(super) fn placed(mut fault: Fault, source: Option<SourceId>, span: Span) -> Box<Fault> {
    fault.position = source.map(|source| Position { source, span });
    Box::new(fault)
}
