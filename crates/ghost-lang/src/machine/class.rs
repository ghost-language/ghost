//! Making classes and instances, and using their members.

use super::{Machine, not_callable};
use crate::bytecode::{ClassPlan, Reg};
use crate::class::{Body, Class, Layout, Site};
use crate::fault::{Fault, Kind, Part};
use crate::names::{Symbol, Symbols};
use crate::source::{Position, SourceId, Span};
use crate::suggest::nearest;
use crate::tree::Name;
use crate::value::{Function, Gc, Instance, Outcome, Value};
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

impl Machine {
    /// Makes a trait from the plan for it.
    #[inline(never)]
    pub(super) fn make_trait(&mut self, to: Reg, index: u32) {
        let around = self.frames[self.frames.len() - 1].function;
        let body = self.make_body(around, &around.chunk.classes[index as usize]);
        let made = Value::Trait(self.heap.add(body));
        self.set(to, made);
    }

    /// Makes a class from the plan for it. The class it extends is in the
    /// register after the first, and the traits it uses are after that.
    #[inline(never)]
    pub(super) fn make_class(&mut self, first: Reg, index: u32) -> Outcome<()> {
        let around = self.frames[self.frames.len() - 1].function;
        let plan = &around.chunk.classes[index as usize];
        let source = around.chunk.source;

        let parent = match (&plan.parent, self.get(first + 1)) {
            (None, _) => None,
            (Some(_), Value::Class(parent)) => Some(parent),
            (Some(name), found) => {
                let text = self.names.text(name.symbol);
                let fault = if found.is_unset() {
                    Fault::new(Kind::Name, format!("there is no class called `{text}`"))
                        .with_help("a class has to be declared before the class that extends it")
                } else {
                    let found = found.described();
                    let message = format!("can't extend `{text}`, which is {found}, not a class");
                    Fault::new(Kind::Type, message)
                };
                return Err(placed(fault, source, name.span));
            }
        };
        let mut traits = Vec::with_capacity(plan.traits.len());
        for (index, name) in plan.traits.iter().enumerate() {
            let found = self.get(first + 2 + index as Reg);
            let Value::Trait(found) = found else {
                let text = self.names.text(name.symbol);
                let fault = if found.is_unset() {
                    Fault::new(Kind::Name, format!("there is no trait called `{text}`"))
                } else {
                    let found = found.described();
                    let message = format!("can't use `{text}`, which is {found}, not a trait");
                    Fault::new(Kind::Type, message)
                };
                return Err(placed(fault, source, name.span));
            };
            traits.push(found);
        }

        // What it does not declare it takes from the trait it uses first, and
        // then from its parent.
        let body = self.make_body(around, plan);
        let mut methods = parent.map_or_else(Symbols::default, |parent| parent.methods.clone());
        let mut fields = Fields::of(parent);
        // A trait's methods look for `super` from the class that uses it.
        let mut own: Vec<Gc<Function>> = Vec::new();
        for used in &traits {
            let initializer = used.initializer.map(|function| self.copy_function(&function));
            own.extend(initializer);
            fields.add(used, initializer);
        }
        for used in traits.iter().rev() {
            for (name, function) in &used.methods {
                let function = self.copy_function(function);
                own.push(function);
                methods.insert(*name, function);
            }
        }
        fields.add(&body, body.initializer);
        own.extend(body.initializer);
        for (name, function) in &body.methods {
            own.push(*function);
            methods.insert(*name, *function);
        }

        let class = Class {
            constructor: methods.get(&self.constructor).copied(),
            size: Cell::new(fields.names.len()),
            layout: self.heap.add(Layout::new(fields.names)),
            template: fields.template,
            initializers: fields.initializers,
            body,
            parent,
            traits,
            methods,
        };
        self.check_inherited(&class, plan, source)?;
        let class = self.heap.add(class);
        for function in own {
            function.home.set(Some(class));
        }
        self.set(first, Value::Class(class));
        Ok(())
    }

    fn make_body(&mut self, around: Gc<Function>, plan: &ClassPlan) -> Body {
        let mut make = |index: u32| self.close_over(around, index);
        Body {
            methods: plan.methods.iter().map(|(name, index)| (name.symbol, make(*index))).collect(),
            initializer: plan.initializer.map(&mut make),
            fields: plan.fields.iter().map(|name| name.symbol).collect(),
            constants: plan.constants.clone(),
            name: self.names.shared(plan.name),
        }
    }

    fn copy_function(&mut self, function: &Function) -> Gc<Function> {
        self.heap.add(function.clone())
    }

    /// Reports a field that has the name of a method from elsewhere, or the
    /// other way round. The parser has compared those of the one body.
    fn check_inherited(
        &self,
        class: &Class,
        plan: &ClassPlan,
        source: Option<SourceId>,
    ) -> Outcome<()> {
        let clash = |name: &Name, sort: &str, other_sort: &str, owner: &str| {
            let text = self.names.text(name.symbol);
            let message =
                format!("`{text}` is declared as a {sort} here and as a {other_sort} on `{owner}`");
            let fault =
                Fault::new(Kind::Syntax, message).with_help(crate::parser::clash_help(text));
            Err(placed(fault, source, name.span))
        };
        for name in &plan.fields {
            if let Some(owner) = class.owner_of_method(name.symbol) {
                return clash(name, "field", "method", owner);
            }
        }
        for (name, _) in &plan.methods {
            if let Some(owner) = class.owner_of_field(name.symbol) {
                return clash(name, "method", "field", owner);
            }
        }
        Ok(())
    }

    /// Makes an instance and starts whatever sets it up: first what works out
    /// its fields, the oldest ancestor's first, and then the constructor.
    #[inline(never)]
    pub(super) fn construct(&mut self, to: Reg, first: Reg, count: usize) -> Outcome<()> {
        let class = match self.get(first) {
            Value::Class(class) => class,
            other => {
                let message = format!(
                    "can't make an instance of {}, which is not a class",
                    other.described()
                );
                let help = "`new` needs a class, as in `new Point(1, 2)`";
                let fault = Fault::new(Kind::Type, message).with_help(help);
                return Err(Box::new(fault.about(Part::Callee, other)));
            }
        };
        let instance = Value::Instance(self.heap.add(Instance::new(class)));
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
            let frame = &self.frames[self.frames.len() - 1];
            let base = (frame.base + frame.function.chunk.registers).max(base);
            if base >= self.stack.len() {
                self.grow(base + 1);
            }
            self.stack[base] = instance;
            self.enter::<true>(*initializer, base, 0)?;
        }
        Ok(())
    }

    /// Reads a property of an instance: a field, or else a method, which keeps
    /// hold of the instance it was read from.
    pub(super) fn member(&mut self, instance: Gc<Instance>, site: &Site) -> Value {
        let layout = instance.layout();
        if let Some(place) = layout.place(site.name) {
            let value = instance.get(place);
            if !value.is_unset() {
                site.found_field(layout, place, None);
                return value;
            }
        }
        match instance.class.methods.get(&site.name) {
            Some(method) => self.bind(*method, instance),
            None => Value::Null,
        }
    }

    pub(super) fn set_member(&mut self, instance: Gc<Instance>, site: &Site, value: Value) {
        let layout = instance.layout();
        if let Some(place) = layout.place(site.name) {
            instance.set(&mut self.heap, place, value);
            site.found_field(layout, place, None);
            return;
        }
        let next = layout.with(site.name, &mut self.heap);
        self.heap.count(size_of::<Value>());
        instance.add(value, next);
        site.found_field(layout, 0, Some(next));
    }

    fn bind(&mut self, method: Gc<Function>, instance: Gc<Instance>) -> Value {
        let bound = Function { receiver: Some(instance), ..(*method).clone() };
        Value::Function(self.heap.add(bound))
    }

    /// Finds the method of an instance that a call means.
    pub(super) fn find_method(
        &mut self,
        instance: Gc<Instance>,
        site: &Site,
        first: Reg,
    ) -> Option<Called> {
        if let Some(method) = instance.class.methods.get(&site.name) {
            site.found_method(instance.layout(), *method);
            return Some(Called::Method(*method));
        }
        // A function kept in a field is called as any other.
        let field = instance.layout().place(site.name).map(|place| instance.get(place));
        match field {
            Some(field @ (Value::Function(_) | Value::Native(_))) => {
                self.set(first, field);
                Some(Called::Function)
            }
            _ => None,
        }
    }

    /// Faults unless the class that declared the running method extends another.
    #[inline(never)]
    pub(super) fn check_super(&mut self, object: Reg) -> Outcome<()> {
        if self.parent().is_some() {
            return Ok(());
        }
        let Value::Instance(instance) = self.get(object) else {
            return Err(not_callable(self.get(object)));
        };
        let name = &instance.class.body.name;
        let fault = Fault::new(Kind::Name, format!("class `{name}` has no superclass"));
        Err(Box::new(fault.with_help(format!("declare one with `class {name} extends Parent`"))))
    }

    /// The class that `super` means in the running function.
    fn parent(&self) -> Option<Gc<Class>> {
        self.frames[self.frames.len() - 1].function.home.get()?.parent
    }

    /// Finds the method that a call through `super` means.
    #[inline(never)]
    pub(super) fn find_super(&mut self, first: Reg, count: usize, site: &Site) -> Outcome<Called> {
        let object = self.get(first);
        let parent = self.parent().expect("it was just checked");
        if let Some(method) = site.method(parent.layout) {
            return Ok(Called::Method(method));
        }
        if let Some(method) = parent.methods.get(&site.name) {
            site.found_method(parent.layout, *method);
            return Ok(Called::Method(*method));
        }
        self.universal_method(object, first, count, site.name)
    }

    #[inline(never)]
    pub(super) fn get_super(&mut self, to: Reg, object: Reg, site: &Site) {
        let parent = self.parent().expect("it was just checked");
        let value = match (parent.methods.get(&site.name), self.get(object)) {
            (Some(method), Value::Instance(instance)) => self.bind(*method, instance),
            _ => Value::Null,
        };
        self.set(to, value);
    }

    pub(super) fn no_member(&self, class: &Class, name: Symbol) -> Box<Fault> {
        let name = self.names.text(name);
        let message = format!("class `{}` has no method `{name}`", class.body.name);
        let fault = Fault::new(Kind::Property, message);
        let members = class.members();
        Box::new(match nearest(name, members.iter().map(|name| self.names.text(*name))) {
            Some(meant) => fault.meaning(meant),
            None => fault,
        })
    }
}

/// The fields of a new instance, gathered from each body that declares some.
#[derive(Default)]
struct Fields {
    names: Vec<Symbol>,
    template: Vec<Value>,
    initializers: Vec<Gc<Function>>,
}

impl Fields {
    fn of(parent: Option<Gc<Class>>) -> Fields {
        let Some(parent) = parent else { return Fields::default() };
        Fields {
            names: parent.layout.names().to_vec(),
            template: parent.template.clone(),
            initializers: parent.initializers.clone(),
        }
    }

    fn add(&mut self, body: &Body, initializer: Option<Gc<Function>>) {
        // Something that runs before could look at a field that is not set yet,
        // so known values can only be put in beforehand if nothing does.
        let known = body.constants.as_ref().filter(|_| self.initializers.is_empty());
        for (index, name) in body.fields.iter().enumerate() {
            let place = self.names.iter().position(|known| known == name).unwrap_or_else(|| {
                self.names.push(*name);
                self.template.push(Value::Unset);
                self.names.len() - 1
            });
            if let Some(known) = known {
                self.template[place] = known[index];
            }
        }
        if known.is_none() {
            self.initializers.extend(initializer);
        }
    }
}

fn placed(mut fault: Fault, source: Option<SourceId>, span: Span) -> Box<Fault> {
    fault.position = source.map(|source| Position { source, span });
    Box::new(fault)
}
