//! Classes, traits, and the layouts that instances share.
//!
//! Instances of a class that were given the same fields in the same order share
//! a [`Layout`], which says where each field is. Code that uses a property
//! remembers the last layout it met and what it found there, in a [`Site`], so
//! that the next instance like it needs no looking up.

use crate::heap::{Marker, Trace};
use crate::names::{Symbol, Symbols};
use crate::value::{Function, Gc, Heap, Module, Native, Str, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What the body of a class or trait declares.
pub(crate) struct Body {
    pub name: Rc<str>,
    pub methods: Vec<(Symbol, Gc<Function>)>,
    pub fields: Vec<Symbol>,
    /// The fields' first values, when all of them are known beforehand.
    pub constants: Option<Box<[Value]>>,
    /// Sets the fields of a new instance.
    pub initializer: Option<Gc<Function>>,
}

impl Body {
    pub fn has_method(&self, name: Symbol) -> bool {
        self.methods.iter().any(|method| method.0 == name)
    }

    pub fn has_field(&self, name: Symbol) -> bool {
        self.fields.contains(&name)
    }
}

impl Trace for Body {
    fn trace(&self, _: usize, marker: &mut Marker) -> Option<usize> {
        marker.mark_all(self.methods.iter().map(|method| &method.1));
        marker.mark_all(&self.initializer);
        self.constants.iter().for_each(|constants| marker.values(constants));
        None
    }
}

/// A class.
pub(crate) struct Class {
    pub body: Body,
    pub parent: Option<Gc<Class>>,
    pub traits: Vec<Gc<Body>>,
    /// Every method its instances have, inherited ones included.
    pub methods: Symbols<Gc<Function>>,
    pub constructor: Option<Gc<Function>>,
    /// How a new instance is laid out. No other class has the same one, so it
    /// also stands for the class.
    pub layout: Gc<Layout>,
    /// The fields of a new instance. One that is worked out for each instance
    /// starts as the marker for nothing.
    pub template: Vec<Value>,
    /// What works those out, in the order they run.
    pub initializers: Vec<Gc<Function>>,
    /// The most fields an instance has had so far.
    pub size: Cell<usize>,
}

impl Class {
    /// Where a method that this class did not declare itself comes from.
    pub fn owner_of_method(&self, name: Symbol) -> Option<&Rc<str>> {
        let found = self.traits.iter().find(|used| used.has_method(name));
        if let Some(found) = found {
            return Some(&found.name);
        }
        let mut next = &self.parent;
        while let Some(class) = next {
            if class.body.has_method(name) || class.traits.iter().any(|used| used.has_method(name))
            {
                return Some(&class.body.name);
            }
            next = &class.parent;
        }
        None
    }

    /// The same for a field.
    pub fn owner_of_field(&self, name: Symbol) -> Option<&Rc<str>> {
        let in_trait = |class: &Class| class.traits.iter().position(|used| used.has_field(name));
        if let Some(index) = in_trait(self) {
            return Some(&self.traits[index].name);
        }
        let mut next = &self.parent;
        while let Some(class) = next {
            if let Some(index) = in_trait(class) {
                return Some(&class.traits[index].name);
            }
            if class.body.has_field(name) {
                return Some(&class.body.name);
            }
            next = &class.parent;
        }
        None
    }

    /// Every name an instance answers to, for suggestions.
    pub fn members(&self) -> Vec<Symbol> {
        self.methods.keys().chain(self.layout.names()).copied().collect()
    }
}

impl Trace for Class {
    fn trace(&self, from: usize, marker: &mut Marker) -> Option<usize> {
        self.body.trace(from, marker);
        marker.mark_all(&self.parent);
        marker.mark_all(&self.traits);
        marker.mark_all(self.methods.values());
        marker.mark_all(&self.constructor);
        marker.mark(self.layout);
        marker.values(&self.template);
        marker.mark_all(&self.initializers);
        None
    }
}

/// How many names a layout looks through one by one.
const FEW: usize = 8;

/// Which fields an instance has, and where.
pub(crate) struct Layout {
    names: Vec<Symbol>,
    /// Where each is, once there are more than a few.
    places: Symbols<u32>,
    /// The layouts with one more field.
    next: RefCell<Vec<(Symbol, Gc<Layout>)>>,
}

impl Layout {
    pub fn new(names: Vec<Symbol>) -> Layout {
        let places = if names.len() > FEW {
            names.iter().enumerate().map(|(place, name)| (*name, place as u32)).collect()
        } else {
            Symbols::default()
        };
        Layout { names, places, next: RefCell::default() }
    }

    pub fn names(&self) -> &[Symbol] {
        &self.names
    }

    pub fn place(&self, name: Symbol) -> Option<u32> {
        if self.names.len() > FEW {
            return self.places.get(&name).copied();
        }
        self.names.iter().position(|known| *known == name).map(|place| place as u32)
    }

    /// The layout with one more field, the same one every time.
    pub fn with(&self, name: Symbol, heap: &mut Heap) -> Gc<Layout> {
        let mut next = self.next.borrow_mut();
        if let Some(found) = next.iter().find(|next| next.0 == name) {
            return found.1;
        }
        let names = self.names.iter().copied().chain([name]).collect();
        let made = heap.add(Layout::new(names));
        next.push((name, made));
        made
    }
}

impl Trace for Layout {
    fn trace(&self, _: usize, marker: &mut Marker) -> Option<usize> {
        marker.mark_all(self.next.borrow().iter().map(|next| &next.1));
        None
    }
}

/// A place in a program that uses a property or method by name, and what it
/// found the last time.
///
/// What is remembered depends on the instruction. Reading keeps where the field
/// is, or the key of a map. Assigning keeps that and, if it added the field, the layout the instance
/// went on to. Calling keeps the method.
#[derive(Default)]
pub(crate) struct Site {
    pub name: Symbol,
    layout: Cell<Option<Gc<Layout>>>,
    place: Cell<u32>,
    next: Cell<Option<Gc<Layout>>>,
    method: Cell<Option<Gc<Function>>>,
    native: Cell<Option<(Gc<Module>, Gc<Native>)>>,
    entry: Cell<Option<(Gc<Str>, usize)>>,
}

impl Site {
    pub fn new(name: Symbol) -> Site {
        Site { name, ..Site::default() }
    }

    /// Marks what is remembered. Another object could be where one of these was
    /// if it were freed, and it would be taken for the one that is remembered.
    /// The strings, modules and functions in Rust are permanent.
    pub fn trace(&self, marker: &mut Marker) {
        marker.mark_all(&self.layout.get());
        marker.mark_all(&self.next.get());
        marker.mark_all(&self.method.get());
    }

    /// Where the field is in an instance with a layout, if that is known.
    #[inline(always)]
    pub fn place(&self, layout: Gc<Layout>) -> Option<u32> {
        (self.layout.get() == Some(layout)).then(|| self.place.get())
    }

    /// The layout that an instance goes on to when the field is added.
    #[inline(always)]
    pub fn next(&self) -> Option<Gc<Layout>> {
        self.next.get()
    }

    /// The method that an instance with a layout has, if that is known.
    #[inline(always)]
    pub fn method(&self, layout: Gc<Layout>) -> Option<Gc<Function>> {
        if self.layout.get() == Some(layout) { self.method.get() } else { None }
    }

    /// The function that a module written in Rust has, if that is known.
    #[inline(always)]
    pub fn native(&self, module: Gc<Module>) -> Option<Gc<Native>> {
        self.native.get().filter(|known| known.0 == module).map(|known| known.1)
    }

    pub fn found_native(&self, module: Gc<Module>, native: Gc<Native>) {
        self.native.set(Some((module, native)));
    }

    /// The name as the key of a map, and where it was in the last one. Maps
    /// written the same way have it in the same place.
    #[inline(always)]
    pub fn entry(&self) -> Option<(Gc<Str>, usize)> {
        self.entry.get()
    }

    pub fn found_entry(&self, name: Gc<Str>, place: usize) {
        self.entry.set(Some((name, place)));
    }

    pub fn found_field(&self, layout: Gc<Layout>, place: u32, next: Option<Gc<Layout>>) {
        self.layout.set(Some(layout));
        self.place.set(place);
        self.next.set(next);
    }

    pub fn found_method(&self, layout: Gc<Layout>, method: Gc<Function>) {
        self.layout.set(Some(layout));
        self.method.set(Some(method));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::Names;

    #[test]
    fn layouts_are_shared_and_know_their_places() {
        let (mut heap, mut names) = (Heap::default(), Names::default());
        let fields: Vec<_> = (0..20).map(|index| names.intern(&format!("field{index}"))).collect();
        let empty = heap.add(Layout::new(Vec::new()));
        let build = |heap: &mut Heap| {
            fields.iter().fold(empty, |layout, name| {
                assert_eq!(layout.place(*name), None);
                layout.with(*name, heap)
            })
        };
        let full = build(&mut heap);
        assert!(full == build(&mut heap));
        for (index, name) in fields.iter().enumerate() {
            assert_eq!(full.place(*name), Some(index as u32));
        }
        assert!(empty.with(fields[1], &mut heap) != empty.with(fields[0], &mut heap));
    }
}
