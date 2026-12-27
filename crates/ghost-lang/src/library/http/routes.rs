//! Which function answers a request: a tree with a level for each part of a path.

use crate::value::{Gc, List, Value};
use std::collections::HashMap;

/// What a path of a route is made of.
#[derive(Debug, PartialEq)]
enum Part {
    Fixed(String),
    /// Written `{name}`.
    Any(String),
    /// Written `{...name}`, for all that is left, which may be nothing.
    Rest(String),
}

/// One route.
#[derive(Clone)]
pub(super) struct Route {
    pub method: &'static str,
    pub answer: Value,
    pub middleware: Gc<List>,
    /// What its parameters are called.
    pub names: Vec<String>,
    /// Whether the last of them is all that is left of a path.
    pub takes_rest: bool,
}

/// Everything that is known from here on.
#[derive(Default)]
pub(super) struct Table {
    fixed: HashMap<String, Table>,
    any: Option<Box<Table>>,
    /// Those that take the rest of the path.
    rest: Vec<Route>,
    routes: Vec<Route>,
}

/// What there is for a request.
pub(super) enum Found<'a> {
    /// With a value for each parameter.
    Route(&'a Route, Vec<String>),
    /// There is something, but only for other methods.
    Others(Vec<&'static str>),
    Nothing,
}

/// Reads the path of a route, or says what is wrong with it.
fn parts(path: &str) -> Result<Vec<Part>, &'static str> {
    let Some(path) = path.strip_prefix('/') else { return Err("it has to begin with `/`") };
    let mut parts = Vec::new();
    let mut names: Vec<&str> = Vec::new();
    for part in path.split('/').filter(|part| !part.is_empty()) {
        if matches!(parts.last(), Some(Part::Rest(_))) {
            return Err("nothing can follow what takes the rest of it");
        }
        if !part.contains(['{', '}']) {
            if part.contains(['?', '#', '%']) {
                return Err("it is written as people read it, without `?`, `#` and `%`");
            }
            parts.push(Part::Fixed(part.into()));
            continue;
        }
        let inside = part.strip_prefix('{').and_then(|part| part.strip_suffix('}'));
        let Some(inside) = inside else {
            return Err("a parameter is all that is between two `/`");
        };
        let (name, takes_rest) = match inside.strip_prefix("...") {
            Some(name) => (name, true),
            None => (inside, false),
        };
        let is_name = !name.is_empty()
            && !name.starts_with(|first: char| first.is_ascii_digit())
            && name.chars().all(|letter| letter.is_alphanumeric() || letter == '_');
        if !is_name {
            return Err("what stands in `{` and `}` is a name");
        }
        if names.contains(&name) {
            return Err("each parameter needs a name of its own");
        }
        names.push(name);
        parts.push(if takes_rest { Part::Rest(name.into()) } else { Part::Any(name.into()) });
    }
    Ok(parts)
}

/// Which of these is for a method. If none is, theirs are noted.
fn pick(routes: &[Route], method: &str, others: &mut Vec<&'static str>) -> Option<usize> {
    let is = |wanted: &str| routes.iter().position(|route| route.method == wanted);
    // A page can always be asked for without its content.
    let found = is(method).or_else(|| if method == "HEAD" { is("GET") } else { None });
    if found.is_none() {
        for route in routes {
            if !others.contains(&route.method) {
                others.push(route.method);
            }
        }
    }
    found
}

impl Table {
    /// Adds a route, and answers the one that was written the same way before.
    pub fn add(&mut self, path: &str, mut route: Route) -> Result<Option<Route>, &'static str> {
        let mut table = self;
        route.takes_rest = false;
        for part in parts(path)? {
            match part {
                Part::Fixed(part) => table = table.fixed.entry(part).or_default(),
                Part::Any(name) => {
                    route.names.push(name);
                    table = table.any.get_or_insert_default();
                }
                Part::Rest(name) => {
                    route.names.push(name);
                    route.takes_rest = true;
                }
            }
        }
        let routes = if route.takes_rest { &mut table.rest } else { &mut table.routes };
        if let Some(old) = routes.iter_mut().find(|old| old.method == route.method) {
            return Ok(Some(std::mem::replace(old, route)));
        }
        routes.push(route);
        Ok(None)
    }

    /// Finds the route that says most about a path.
    pub fn find(&self, method: &str, path: &[String]) -> Found<'_> {
        let mut values = Vec::new();
        let mut others = Vec::new();
        if let Some(route) = self.look(method, path, &mut values, &mut others) {
            return Found::Route(route, values);
        }
        if others.is_empty() { Found::Nothing } else { Found::Others(others) }
    }

    /// It is only as deep as the longest route.
    fn look(
        &self,
        method: &str,
        path: &[String],
        values: &mut Vec<String>,
        others: &mut Vec<&'static str>,
    ) -> Option<&Route> {
        let Some((first, after)) = path.split_first() else {
            if let Some(place) = pick(&self.routes, method, others) {
                return Some(&self.routes[place]);
            }
            let place = pick(&self.rest, method, others)?;
            values.push(String::new());
            return Some(&self.rest[place]);
        };
        let fixed = self.fixed.get(first);
        if let Some(route) = fixed.and_then(|table| table.look(method, after, values, others)) {
            return Some(route);
        }
        if let Some(any) = &self.any {
            values.push(first.clone());
            if let Some(route) = any.look(method, after, values, others) {
                return Some(route);
            }
            values.pop();
        }
        let place = pick(&self.rest, method, others)?;
        values.push(path.join("/"));
        Some(&self.rest[place])
    }

    /// Everything the routes hold on to.
    pub fn values(&self, see: &mut impl FnMut(&Route)) {
        self.rest.iter().chain(&self.routes).for_each(&mut *see);
        for table in self.fixed.values().chain(self.any.as_deref()) {
            table.values(see);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_leads_to_the_route_that_says_most() {
        let mut heap = crate::heap::Heap::default();
        let Value::List(middleware) = heap.list(Vec::new()) else { unreachable!() };
        let mut table = Table::default();
        for (index, (method, path)) in [
            ("GET", "/"),
            ("GET", "/towers/{id}"),
            ("GET", "/towers/new"),
            ("POST", "/towers"),
            ("DELETE", "/towers/{id}"),
            ("GET", "/{...path}"),
            ("GET", "/{kind}/{id}/edit"),
        ]
        .into_iter()
        .enumerate()
        {
            let answer = Value::Integer(index as i64);
            assert!(
                table
                    .add(
                        path,
                        Route { method, answer, middleware, names: vec![], takes_rest: false }
                    )
                    .is_ok(),
                "{path}"
            );
        }
        let find = |method: &str, path: &str| {
            let path: Vec<_> =
                path.split('/').filter(|part| !part.is_empty()).map(String::from).collect();
            match table.find(method, &path) {
                Found::Route(route, values) => {
                    let Value::Integer(index) = route.answer else { unreachable!() };
                    format!("{index} {}", values.join(","))
                }
                Found::Others(methods) => methods.join(","),
                Found::Nothing => "nothing".into(),
            }
        };
        for (method, path, want) in [
            ("GET", "/", "0 "),
            ("HEAD", "/", "0 "),
            ("GET", "/towers/3", "1 3"),
            ("GET", "/towers/new", "2 "),
            ("DELETE", "/towers/new", "4 new"),
            ("GET", "/towers", "5 towers"),
            ("PUT", "/towers", "POST,GET"),
            ("GET", "/towers/3/edit", "6 towers,3"),
            ("GET", "/towers/3/other", "5 towers/3/other"),
            ("PUT", "/", "GET"),
        ] {
            assert_eq!(find(method, path), want, "{method} {path}");
        }
        assert!(matches!(Table::default().find("GET", &[]), Found::Nothing));
    }

    #[test]
    fn a_path_of_a_route_has_to_be_one() {
        for path in ["a", "/{a}b", "/{", "/{1}", "/{}", "/{a}/{a}", "/{...a}/b", "/a?b", "/a%20b"] {
            assert!(parts(path).is_err(), "{path}");
        }
        let any = |name: &str| Part::Any(name.into());
        assert_eq!(parts("/a//{b}/"), Ok(vec![Part::Fixed("a".into()), any("b")]));
    }
}
