//! What a program is understood to mean, written out with every operator in
//! brackets.

use ghost_lang::color::Profile;
use ghost_lang::names::{Names, Symbol};
use ghost_lang::parser::{self, MAX_NESTING};
use ghost_lang::source::Sources;
use ghost_lang::tree::{
    BinaryOp, Block, Case, Exact, ExprId, ExprKind, Item, LogicalOp, MapKey, Member, MemberKind,
    Name, Place, Stmt, Target, Test, Tree, Type, TypePart, UnaryOp,
};

struct Printer<'a> {
    tree: &'a Tree,
    names: &'a Names,
}

impl Printer<'_> {
    fn text(&self, symbol: Symbol) -> &str {
        self.names.text(symbol)
    }

    fn all(&self, items: &[ExprId]) -> String {
        items.iter().map(|&item| self.expression(item)).collect::<Vec<_>>().join(", ")
    }

    fn block(&self, block: &Block) -> String {
        block.statements.iter().map(|s| self.statement(s)).collect::<Vec<_>>().join("; ")
    }

    fn statement(&self, statement: &Stmt) -> String {
        match statement {
            Stmt::Expression(value) => self.expression(*value),
            Stmt::Declare { target, value, constant, wanted } => {
                let word = if *constant { "const" } else { "let" };
                let value = value.map(|value| format!(" := {}", self.expression(value)));
                let value = value.unwrap_or_default();
                format!("{word} {}{}{value}", self.target(target), self.typed(wanted))
            }
            Stmt::Assign { target, value, .. } => {
                format!("{} := {}", self.target(target), self.expression(*value))
            }
            Stmt::Compound { target, operator, value, .. } => {
                let operator = symbol(*operator);
                format!("{} {operator}= {}", self.place(*target), self.expression(*value))
            }
            Stmt::Return { value, .. } => match value {
                Some(value) => format!("return {}", self.expression(*value)),
                None => "return".to_string(),
            },
            Stmt::Yield { value: Some(value), .. } => format!("yield {}", self.expression(*value)),
            Stmt::Yield { .. } => "yield".to_string(),
            Stmt::Assert(condition) => format!("assert {}", self.expression(*condition)),
        }
    }

    fn target(&self, target: &Target) -> String {
        match target {
            Target::Place(place) => self.place(*place),
            Target::List { items, .. } => {
                let items: Vec<_> = items.iter().map(|item| self.item(item)).collect();
                format!("[{}]", items.join(", "))
            }
            Target::Map { items, .. } => {
                let item = |(key, item): &(Name, Item)| {
                    format!("{}: {}", self.text(key.symbol), self.item(item))
                };
                format!("{{{}}}", items.iter().map(item).collect::<Vec<_>>().join(", "))
            }
        }
    }

    fn item(&self, item: &Item) -> String {
        let name = self.text(item.name.symbol);
        let default = item.default.map(|value| self.expression(value));
        default.map_or(name.to_string(), |value| format!("{name} = {value}"))
    }

    fn place(&self, place: Place) -> String {
        match place {
            Place::Name(name) => self.text(name.symbol).to_string(),
            Place::Property { object, name, .. } => {
                format!("{}.{}", self.expression(object), self.text(name.symbol))
            }
            Place::Index { object, index, .. } => {
                format!("{}[{}]", self.expression(object), self.expression(index))
            }
        }
    }

    fn expression(&self, id: ExprId) -> String {
        match &self.tree[id].kind {
            ExprKind::Null => "null".to_string(),
            ExprKind::Bool(value) => value.to_string(),
            ExprKind::Integer(value) => value.to_string(),
            ExprKind::Decimal(value) => format!("{value:?}"),
            ExprKind::String(value) => format!("{:?}", self.text(*value)),
            ExprKind::Name(name) => self.text(*name).to_string(),
            ExprKind::This => "this".to_string(),
            ExprKind::Super => "super".to_string(),
            ExprKind::Template { chunks, values } => {
                let mut out = format!("{:?}", self.text(chunks[0]));
                for (value, chunk) in values.iter().zip(&chunks[1..]) {
                    out += &format!(" ~ {} ~ {:?}", self.expression(*value), self.text(*chunk));
                }
                format!("({out})")
            }
            ExprKind::List(items) => format!("[{}]", self.all(items)),
            ExprKind::Map(entries) => {
                let entry = |(key, value): &(MapKey, ExprId)| {
                    let key = match key {
                        MapKey::Name(name) => self.text(name.symbol).to_string(),
                        MapKey::Value(key) => format!("<{}>", self.expression(*key)),
                        MapKey::Spread => return self.expression(*value),
                    };
                    format!("{key}: {}", self.expression(*value))
                };
                format!("{{{}}}", entries.iter().map(entry).collect::<Vec<_>>().join(", "))
            }
            ExprKind::Spread(list) => format!("...{}", self.expression(*list)),
            ExprKind::Unary(operator, operand) => {
                let operator = if *operator == UnaryOp::Not { "!" } else { "-" };
                format!("({operator}{})", self.expression(*operand))
            }
            ExprKind::Binary(operator, left, right) => {
                let operator = symbol(*operator);
                format!("({} {operator} {})", self.expression(*left), self.expression(*right))
            }
            ExprKind::Logical(operator, left, right) => {
                let operator = if *operator == LogicalOp::And { "and" } else { "or" };
                format!("({} {operator} {})", self.expression(*left), self.expression(*right))
            }
            ExprKind::Fallback(left, right) => {
                format!("({} ?? {})", self.expression(*left), self.expression(*right))
            }
            ExprKind::Maybe(object) => format!("{}?", self.expression(*object)),
            ExprKind::Chain(chain) => format!("<{}>", self.expression(*chain)),
            ExprKind::Function(function) => {
                let parameters = function.parameters.iter().map(|parameter| {
                    let name = match &parameter.pattern {
                        Some(pattern) => self.target(pattern),
                        None => self.text(parameter.name.symbol).to_string(),
                    };
                    let name = match &parameter.wanted {
                        Some(wanted) => format!("{name}: {}", self.wanted(wanted)),
                        None => name,
                    };
                    let default = parameter.default.map(|value| self.expression(value));
                    default.map_or(name.clone(), |value| format!("{name} = {value}"))
                });
                let mut parameters: Vec<_> = parameters.collect();
                if function.rest {
                    parameters.last_mut().unwrap().insert_str(0, "...");
                }
                let gives = function.gives.as_ref().map(|gives| self.wanted(gives));
                let gives = gives.map_or(String::new(), |gives| format!(": {gives}"));
                let parameters = parameters.join(", ");
                let word = if function.is_async { "async " } else { "" };
                format!("({word}{parameters}{gives} => {{{}}})", self.block(&function.body))
            }
            ExprKind::Ternary { condition, then, otherwise } => {
                let [condition, then, otherwise] =
                    [condition, then, otherwise].map(|&id| self.expression(id));
                format!("({condition} ? {then} : {otherwise})")
            }
            ExprKind::Step { target, increase } => {
                format!("({}{})", self.place(*target), if *increase { "++" } else { "--" })
            }
            ExprKind::Call { callee, arguments, is_tag } => {
                let tag = if *is_tag { "<>" } else { "" };
                format!("{}{tag}({})", self.expression(*callee), self.all(arguments))
            }
            ExprKind::Element(name) => format!("<{}>", self.text(*name)),
            ExprKind::Children { parts, lines: runs } => {
                let mut parts = parts.iter().map(|part| self.expression(*part));
                let run = |&count: &u32| parts.by_ref().take(count as usize).collect::<Vec<_>>();
                let runs: Vec<_> = runs.iter().map(run).map(|run| run.join(" ~ ")).collect();
                format!("[{}]", runs.join(", "))
            }
            ExprKind::Method { object, name, arguments } => {
                let name = self.text(name.symbol);
                format!("{}.{name}({})", self.expression(*object), self.all(arguments))
            }
            ExprKind::Property { object, name } => {
                format!("{}.{}", self.expression(*object), self.text(name.symbol))
            }
            ExprKind::Index { object, index } => {
                format!("{}[{}]", self.expression(*object), self.expression(*index))
            }
            ExprKind::New { class, arguments } => {
                format!("(new {}({}))", self.expression(*class), self.all(arguments))
            }
            ExprKind::If { branches, otherwise } => {
                let mut out = String::new();
                for (condition, body) in branches {
                    out += &format!("if {} {{{}}} ", self.expression(*condition), self.block(body));
                }
                if let Some(body) = otherwise {
                    out += &format!("else {{{}}}", self.block(body));
                }
                out
            }
            ExprKind::For(parts) => {
                let start = parts.start.map(|(name, value)| {
                    let wanted = self.typed(&parts.wanted);
                    format!("{}{wanted} := {}", self.text(name.symbol), self.expression(value))
                });
                let condition = parts.condition.map(|condition| self.expression(condition));
                let step = parts.step.as_ref().map(|step| self.statement(step));
                let clauses = [start, condition, step].map(Option::unwrap_or_default);
                format!("for {} {{{}}}", clauses.join("; "), self.block(&parts.body))
            }
            ExprKind::ForIn(parts) => {
                let value = match &parts.pattern {
                    Some(pattern) => self.target(pattern),
                    None => self.text(parts.value.symbol).to_string(),
                };
                let [key, wanted] = parts.wanted.each_ref().map(|wanted| self.typed(wanted));
                let key = parts.key.map(|name| format!("{}{key}, ", self.text(name.symbol)));
                let (key, items) = (key.unwrap_or_default(), self.expression(parts.items));
                format!("for {key}{value}{wanted} in {items} {{{}}}", self.block(&parts.body))
            }
            ExprKind::Switch { subject, cases } => {
                let case = |case: &Case| {
                    let test = |test: &Test| match test {
                        Test::Same(id) => self.expression(*id),
                        Test::Is(id, _) => format!("is {}", self.expression(*id)),
                    };
                    let tests = case.tests.as_ref();
                    let tests = tests.map(|tests| tests.iter().map(test).collect::<Vec<_>>());
                    let tests = tests.map_or("else".to_string(), |tests| tests.join(", "));
                    format!("{tests} {{{}}}", self.block(&case.body))
                };
                let cases: Vec<_> = cases.iter().map(case).collect();
                format!("switch {} {{{}}}", self.expression(*subject), cases.join(" "))
            }
            ExprKind::Enum(declared) => {
                let member = |member: &Member| match &member.kind {
                    MemberKind::Case { name, value: None } => self.text(name.symbol).to_string(),
                    MemberKind::Case { name, value: Some(value) } => {
                        format!("{} = {}", self.text(name.symbol), self.expression(*value))
                    }
                    _ => self.text(member.name().unwrap().symbol).to_string() + "()",
                };
                let members: Vec<_> = declared.members.iter().map(member).collect();
                format!("enum {} {{{}}}", self.text(declared.name.symbol), members.join(", "))
            }
            ExprKind::Type(declared) => {
                format!(
                    "type {} = {}",
                    self.text(declared.name.symbol),
                    self.wanted(&declared.wanted)
                )
            }
            ExprKind::Await(value) => format!("(await {})", self.expression(*value)),
            other => panic!("the printer cannot show {other:?}"),
        }
    }
}

impl Printer<'_> {
    fn wanted(&self, wanted: &Type) -> String {
        let parts: Vec<_> = wanted.parts.iter().map(|part| self.part(part)).collect();
        format!("{}{}", parts.join("|"), if wanted.or_null { "?" } else { "" })
    }

    fn part(&self, part: &TypePart) -> String {
        match part {
            TypePart::Name(name) => self.text(name.symbol).to_string(),
            TypePart::Exact(Exact::String(text), _) => format!("{:?}", self.text(*text)),
            TypePart::Exact(Exact::Integer(value), _) => value.to_string(),
            TypePart::Exact(Exact::Decimal(value), _) => format!("{value:?}"),
            TypePart::Exact(Exact::Bool(value), _) => value.to_string(),
            TypePart::Filled(name, inner) => {
                let inner: Vec<_> = inner.iter().map(|inner| self.wanted(inner)).collect();
                format!("{}<{}>", self.text(name.symbol), inner.join(", "))
            }
            TypePart::Fields(fields, _) => {
                let field = |(name, wanted): &(Name, Type)| {
                    format!("{}: {}", self.text(name.symbol), self.wanted(wanted))
                };
                format!("{{{}}}", fields.iter().map(field).collect::<Vec<_>>().join(", "))
            }
        }
    }

    fn typed(&self, wanted: &Option<Type>) -> String {
        wanted.as_ref().map_or(String::new(), |wanted| format!(": {}", self.wanted(wanted)))
    }
}

fn symbol(operator: BinaryOp) -> &'static str {
    match operator {
        BinaryOp::Add => "+",
        BinaryOp::Subtract => "-",
        BinaryOp::Multiply => "*",
        BinaryOp::Divide => "/",
        BinaryOp::Remainder => "%",
        BinaryOp::Equal => "==",
        BinaryOp::NotEqual => "!=",
        BinaryOp::Less => "<",
        BinaryOp::LessEqual => "<=",
        BinaryOp::Greater => ">",
        BinaryOp::GreaterEqual => ">=",
        BinaryOp::Range => "..",
        BinaryOp::RangeBelow => "..<",
        BinaryOp::Is => "is",
    }
}

fn read(text: &str) -> Result<String, String> {
    let mut sources = Sources::default();
    let mut names = Names::default();
    let source = sources.add("main.gs", text);
    match parser::parse(&sources, source, &mut names) {
        Ok(tree) => Ok(Printer { tree: &tree, names: &names }.block(&tree.body)),
        Err(faults) => Err(faults
            .iter()
            .map(|fault| fault.render(&sources, Profile::Plain))
            .collect::<Vec<_>>()
            .join("\n")),
    }
}

fn check(table: &[(&str, &str)]) {
    for (text, meaning) in table {
        assert_eq!(read(text).as_deref(), Ok(*meaning), "{text}");
    }
}

#[test]
fn operators_bind_as_they_do_elsewhere() {
    check(&[
        ("a + b * c", "(a + (b * c))"),
        ("a * b % c / d", "(((a * b) % c) / d)"),
        ("a - b - c", "((a - b) - c)"),
        ("-a * b", "((-a) * b)"),
        ("-a.b", "(-a.b)"),
        ("!a == b", "((!a) == b)"),
        ("a + 1 .. b", "((a + 1) .. b)"),
        ("a < b == c > d", "((a < b) == (c > d))"),
        ("a or b and c == d", "(a or (b and (c == d)))"),
        ("!a.b(c)[d]++", "(!(a.b(c)[d]++))"),
        ("[1, ...a.b, 2]", "[1, ...a.b, 2]"),
    ]);
}

#[test]
fn a_ternary_is_looser_than_every_operator() {
    check(&[
        ("a and b ? c : d", "((a and b) ? c : d)"),
        ("a ? b : c or d", "(a ? b : (c or d))"),
        ("a ? b : c ? d : e", "(a ? b : (c ? d : e))"),
        ("a ? b ? c : d : e", "(a ? (b ? c : d) : e)"),
        ("x = a ? b : c", "x := (a ? b : c)"),
    ]);
}

#[test]
fn an_assignment_takes_the_whole_right_side() {
    check(&[
        ("x = 1 + 2", "x := (1 + 2)"),
        ("x += 1 + 2", "x += (1 + 2)"),
        ("x %= a or b", "x %= (a or b)"),
        ("a.b[c].d -= 1", "a.b[c].d -= 1"),
        ("[a, b] = [b, a]", "[a, b] := [b, a]"),
        ("{a, b: c} = m", "{a: a, b: c} := m"),
        ("x = y++ - 1", "x := ((y++) - 1)"),
    ]);
}

#[test]
fn values_are_taken_apart_where_they_arrive() {
    check(&[
        ("function f({ a, b: c = 1 }, [d = a]) { }", "({a: a, b: c = 1}, [d = a] => {})"),
        ("({ a }) => a", "({a: a} => {return a})"),
        ("({ a = {} }, b) => a", "({a: a = {}}, b => {return a})"),
        ("([a, b] = [1, 2]) => a", "([a, b] = [1, 2] => {return a})"),
        ("({ a: `${b}` }).a", "{a: (\"\" ~ b ~ \"\")}.a"),
        ("([a, b])[0]", "[a, b][0]"),
        ("for (let { a } in b) { }", "for {a: a} in b {}"),
        ("for (let i, [a, b = 2] in c) { a; }", "for i, [a, b = 2] in c {a}"),
    ]);
}

#[test]
fn waiting_and_the_words_around_it() {
    check(&[
        ("await a.b(c) + 1", "((await a.b(c)) + 1)"),
        ("-await a[0]", "(-(await a[0]))"),
        ("await -a", "(await (-a))"),
        ("await await a", "(await (await a))"),
        ("(await a).b", "(await a).b"),
        ("x = await a ? b : c", "x := ((await a) ? b : c)"),
        ("async function() { await a; }", "(async  => {(await a)})"),
        ("async (a, b = 1) => a", "(async a, b = 1 => {return a})"),
        ("async a => await a", "(async a => {return (await a)})"),
        (
            "async () => { return () => { yield a + b; yield } }",
            "(async  => {return ( => {yield (a + b); yield})})",
        ),
        ("a.async.await.yield", "a.async.await.yield"),
        ("({async: 1, await: 2, yield: 3})", "{async: 1, await: 2, yield: 3}"),
    ]);
    for (text, problem) in [
        ("function f() { await a; }", "only an `async` function can `await`"),
        ("async () => { () => { await a; }; };", "only an `async` function can `await`"),
        ("yield 1;", "`yield`"),
        ("async () => { yield 1; };", "`yield`"),
        ("() => { yield 1; return 2; };", "a function with `yield`"),
        ("let x = yield 1;", "`yield`"),
        ("let await = 1;", "expected a name, found `await`"),
        ("async 5;", "`async`"),
    ] {
        let report = read(text).unwrap_err();
        assert!(report.contains(problem), "{text}\n{report}");
        assert_eq!(report.matches("syntax error").count(), 1, "{text}\n{report}");
    }
}

#[test]
fn an_enum_and_the_words_around_it() {
    check(&[
        ("enum A { B, C = -1, }", "enum A {B, C = (-1)}"),
        ("enum A { B; f() { } static g() { } }", "enum A {B, f(), g()}"),
        ("enum = enum + 1", "enum := (enum + 1)"),
        (
            "switch (a) { case is B, 1 { } case is { } default { } }",
            "switch a {is B, 1 {} is {} else {}}",
        ),
        ("switch (a) { case is.b { } }", "switch a {is.b {}}"),
    ]);
}

#[test]
fn statements_end_where_they_can_go_no_further() {
    check(&[
        ("a; b", "a; b"),
        ("a; b;", "a; b"),
        ("a\n-b", "(a - b)"),
        ("a; -b", "a; (-b)"),
        ("a[b]\n.c", "a[b].c"),
        ("if (a) {}\n[b]", "if a {} ; [b]"),
        ("if (a) {} (b)", "if a {} ; b"),
        ("if (a) { b } else if (c) { d } else { e }", "if a {b} if c {d} else {e}"),
        ("for (let i = 0; i < 3; i += 2) { a }", "for i := 0; (i < 3); i += 2 {a}"),
        ("for (;;) { return }", "for ; ;  {return}"),
    ]);
}

#[test]
fn a_missing_semicolon_is_reported_after_the_statement() {
    for (text, places) in [
        ("a b", "1:2"),
        ("let a = 1\nlet b = 2", "1:10"),
        ("a\n[b]", "1:2"),
        ("a\n(b)", "1:2"),
        ("let f = function() {}\nf()", "1:22"),
        ("class A { b = 1\nc = 2 }", "1:16"),
        // No more than three are named, however many there are.
        ("a\nb\nc\nd\ne\nf", "1:2 2:2 3:2"),
    ] {
        let report = read(text).unwrap_err();
        let found: Vec<_> = report
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix("--> main.gs:"))
            .collect();
        assert_eq!(found.join(" "), places, "{text}");
        assert!(report.starts_with("syntax error: this statement has to end with `;`"), "{report}");
    }
}

#[test]
fn variables_are_declared() {
    check(&[
        ("let a", "let a"),
        ("let a = 1; const b = a", "let a := 1; const b := a"),
        ("let [a, b] = c", "let [a, b] := c"),
        ("const { a, b: c } = d", "const {a: a, b: c} := d"),
        ("a.let.const.export", "a.let.const.export"),
        ("({let: 1, const: 2, export: 3})", "{let: 1, const: 2, export: 3}"),
    ]);
    for (text, problem) in [
        ("const a;", "a `const` needs its value where it is made"),
        ("let [a, b];", "a pattern needs something to take apart"),
        ("let [a, b.c] = d;", "a list pattern can only have plain names"),
        ("let 5 = a;", "expected a name, found `5`"),
        ("let let = 1;", "expected a name, found `let`"),
        ("let a.b = 1;", "this statement has to end with `;`"),
        ("for (i in a) {}", "the variable of a loop needs `let` or `const`"),
    ] {
        let report = read(text).unwrap_err();
        assert!(report.contains(problem), "{text}\n{report}");
        assert_eq!(report.matches("syntax error").count(), 1, "{text}\n{report}");
    }
}

#[test]
fn an_instance_is_built_before_anything_is_chained_to_it() {
    check(&[
        ("new A(1).b(2)", "(new A(1)).b(2)"),
        ("new a.b.C(1).d", "(new a.b.C(1)).d"),
        ("new A", "(new A())"),
        ("new a[0](1)(2)", "(new a[0](1))(2)"),
        ("-new A(1).b", "(-(new A(1)).b)"),
    ]);
}

#[test]
fn reserved_words_are_names_where_nothing_else_fits() {
    check(&[
        ("a.default.if(b)", "a.default.if(b)"),
        ("a.class = 1", "a.class := 1"),
        ("m = {from: 1, in: 2, true: 3, [1]: 4}", "m := {from: 1, in: 2, <true>: 3, <1>: 4}"),
        ("m = {[a]: 1, a: 2, [[a]]: 3}", "m := {<a>: 1, a: 2, <[a]>: 3}"),
        ("m = {[a, b]: 1, [a][0]: 2}", "m := {<[a, b]>: 1, <[a][0]>: 2}"),
    ]);
}

#[test]
fn literals() {
    check(&[
        ("-9223372036854775808", "-9223372036854775808"),
        ("-1", "(-1)"),
        ("1e+3 + 1E-1", "(1000.0 + 0.1)"),
        ("1.5.a", "1.5.a"),
        (r#""a\tb\q\"" "#, r#""a\tb\\q\"""#),
        ("`a${ {x: `${1}`}.x }b`", r#"("a" ~ {x: ("" ~ 1 ~ "")}.x ~ "b")"#),
        ("x /* one */+ // two\n1 # three", "(x + 1)"),
    ]);
}

/// Every way of nesting, just within the limit and then far beyond it, on the
/// smallest stack a host is likely to have.
#[test]
#[cfg_attr(miri, ignore = "takes minutes")]
fn nesting_has_a_limit_and_reaching_it_is_safe() {
    let nested = |open: &str, middle: &str, close: &str, count: usize| {
        open.repeat(count) + middle + &close.repeat(count)
    };
    let ways = [
        ("(", "1", ")", 1),
        ("[", "1", "]", 1),
        ("{a: ", "1", "}", 1),
        ("- ", "1", "", 1),
        ("!", "1", "", 1),
        ("a[", "1", "]", 1),
        ("f(", "1", ")", 1),
        ("a.b(", "1", ")", 1),
        ("a ? b : ", "1", "", 1),
        ("a.(", "1", ")", 2),
        ("`${", "1", "}`", 1),
        ("new a[", "1", "]", 1),
        ("f(...", "a", ")", 1),
        ("if (a) {", "1", "}", 2),
        ("if (", "1", ") {}", 1),
        ("while (a) {", "1", "}", 2),
        ("for (;;) {", "1", "}", 2),
        ("for (let a in b) {", "1", "}", 2),
        ("switch (a) { case b {", "1", "}}", 2),
        ("function() {", "1", "}", 2),
        ("function(a = ", "1", ") {}", 1),
        ("class A { b() {", "1", "}}", 2),
        ("class A { b = ", "1", "}", 2),
        ("return function() {", "1", "}", 2),
        ("x = function() {", "1", "}", 2),
    ];
    let test = move || {
        for (open, middle, close, levels) in ways {
            let fits = nested(open, middle, close, MAX_NESTING / levels - 1);
            if open != "a.(" {
                assert!(accepts(&fits), "{open} {:?}", read(&fits));
            }
            for count in [MAX_NESTING + 1, 100_000] {
                let report = read(&nested(open, middle, close, count)).unwrap_err();
                assert!(
                    report.starts_with("syntax error: this is nested too deeply"),
                    "{open}: {report}"
                );
                assert_eq!(report.matches("syntax error").count(), 1, "{open}: {report}");
            }
        }
    };
    std::thread::Builder::new().stack_size(1 << 20).spawn(test).unwrap().join().unwrap();
}

fn accepts(text: &str) -> bool {
    let mut sources = Sources::default();
    let source = sources.add("main.gs", text);
    parser::parse(&sources, source, &mut Names::default()).is_ok()
}

#[test]
fn a_long_program_is_not_a_deep_one() {
    let long = if cfg!(miri) { 500 } else { 100_000 };
    for text in [
        "/* a */ // b\n# c\n".repeat(long),
        "x = 1;\n".repeat(long),
        "a.b(c)".to_string() + &".b(c)".repeat(long),
        "1".to_string() + &" + 1".repeat(long),
        "if (a) { b }".to_string() + &" else if (a) { b }".repeat(long),
        ") ".repeat(long),
    ] {
        let start = &text[..12];
        let accepted = accepts(&text);
        assert_eq!(accepted, !start.starts_with(')'), "{start}");
    }
}

#[test]
fn short_functions_go_on_for_as_long_as_they_can() {
    check(&[
        ("x => x + 1", "(x => {return (x + 1)})"),
        ("() => a", "( => {return a})"),
        ("(a, b = 1, ...c) => a", "(a, b = 1, ...c => {return a})"),
        ("a => b => c", "(a => {return (b => {return c})})"),
        ("(a) => a ? b : c", "(a => {return (a ? b : c)})"),
        ("f(x => x, 1)", "f((x => {return x}), 1)"),
        ("(x => x)(1)", "(x => {return x})(1)"),
        ("a ?? x => x or b", "(a ?? (x => {return (x or b)}))"),
        ("x => a.b = x", "(x => {a.b := x})"),
        ("x => a += x", "(x => {a += x})"),
        ("x => { a; }", "(x => {a})"),
        ("x => {}", "(x => {})"),
        ("() => ({ a })", "( => {return {a: a}})"),
        ("(a)\n=> a", "(a => {return a})"),
    ]);
}

#[test]
fn types_belong_to_what_is_before_them() {
    check(&[
        ("(a: number) => a", "(a: number => {return a})"),
        (
            "(a: number | string? = 1, ...b: A): list => a",
            "(a: number|string? = 1, ...b: A: list => {return a})",
        ),
        ("(a) : B | C => { }", "(a: B|C => {})"),
        ("function({ x }: map?): null {}", "({x: x}: map?: null => {})"),
        ("a ? (b) : c", "(a ? b : c)"),
        ("a ? (b) => b : c", "(a ? (b => {return b}) : c)"),
        ("a ? ((b): c => d) : e", "(a ? (b: c => {return d}) : e)"),
        ("a ? (b) : (c) => d", "(a ? b : (c => {return d}))"),
        ("a ? b ? (c) : d : (e): f => g", "(a ? (b ? c : d) : (e: f => {return g}))"),
        ("a ? [(b): c => d] : e", "(a ? [(b: c => {return d})] : e)"),
        ("a ? (b: c) => d : e", "(a ? (b: c => {return d}) : e)"),
    ]);
}

#[test]
fn types_can_say_what_is_in_a_value() {
    check(&[
        ("(a): map<b, list<c?>>? => d", "(a: map<b, list<c?>>? => {return d})"),
        (
            "a ? ((b): { x: 1, if: \"c\" | -2.5 } => d) : e",
            "(a ? (b: {x: 1, if: \"c\"|-2.5} => {return d}) : e)",
        ),
        ("[a ? (b) : c < d, e => f]", "[(a ? b : (c < d)), (e => {return f})]"),
        ("a ? (b) : c < d", "(a ? b : (c < d))"),
        ("a ? (b) : [c > d]", "(a ? b : [(c > d)])"),
        ("let a: Set<b>= c", "let a: Set<b> := c"),
        ("let a: number? = 1", "let a: number? := 1"),
        ("const a: true | false? = b", "const a: true|false? := b"),
        ("const { a }: { a: b } = c", "const {a: a}: {a: b} := c"),
        ("for (let a: b, { c }: d in e) {}", "for a: b, {c: c}: d in e {}"),
        ("for (let a: b = 1; ; ) {}", "for a: b := 1; ;  {}"),
        ("type a = b | 1", "type a = b|1"),
        ("type(a)", "type(a)"),
        ("type = a", "type := a"),
        ("type; a", "type; a"),
    ]);
}

#[test]
fn a_chain_ends_where_its_members_do() {
    check(&[
        ("a?.b", "<a?.b>"),
        ("a?.b.c(d)[e] + f", "(<a?.b.c(d)[e]> + f)"),
        ("a?.b?.c", "<a?.b?.c>"),
        ("(a?.b).c", "<a?.b>.c"),
        ("a?.[b]", "<a?[b]>"),
        ("a?.(b)", "<a?(b)>"),
        ("-a?.b", "(-<a?.b>)"),
        ("a ? b : c", "(a ? b : c)"),
        ("a\n?.b", "<a?.b>"),
        ("a?.if", "<a?.if>"),
    ]);
}

#[test]
fn a_fallback_is_looser_than_a_sum_and_tighter_than_a_comparison() {
    check(&[
        ("a ?? b ?? c", "(a ?? (b ?? c))"),
        ("a ?? 0 > 5", "((a ?? 0) > 5)"),
        ("a == b ?? c", "(a == (b ?? c))"),
        ("a ?? b + 1", "(a ?? (b + 1))"),
        ("a ?? b or c", "((a ?? b) or c)"),
        ("0 ..< a ?? 1", "(0 ..< (a ?? 1))"),
        ("a?.b ?? c", "(<a?.b> ?? c)"),
        ("{ ...a ?? {}, b: 1 }.c", "{...(a ?? {}), b: 1}.c"),
    ]);
}

#[test]
fn a_tag_is_read_as_a_call() {
    check(&[
        ("a(<B />)", "a(B<>({}))"),
        ("a(<b.C d e={1} f=\"g\" {...h} />)", "a(b.C<>({d: true, e: 1, f: \"g\", ...h}))"),
        ("a(<B></B>)", "a(B<>({}))"),
        ("a(<B>{/* c */}</B>)", "a(B<>({}))"),
        ("a(<B>c {d}!{e}</B>)", "a(B<>({children: [\"c \" ~ d ~ \"!\" ~ e]}))"),
        ("a(<B>{d}{e}<C /><C /></B>)", "a(B<>({children: [d ~ e ~ C<>({}) ~ C<>({})]}))"),
        ("a(<b><C.d /></b>)", "a(<b><>({children: [C.d<>({})]}))"),
        ("a(<B>\n{d}\n  c\n\n d {e}\n</B>)", "a(B<>({children: [d, \"c d \" ~ e]}))"),
        ("a(<>c<D /></>)", "a([\"c\" ~ D<>({})])"),
        // A tag is a value like any other.
        ("<A /> == b", "(A<>({}) == b)"),
        ("a ? <B /> : <C />", "(a ? B<>({}) : C<>({}))"),
        ("[<A />, <B />.c]", "[A<>({}), B<>({}).c]"),
        // After a value it is `<`.
        ("a <b", "(a < b)"),
        ("a() <b", "(a() < b)"),
        ("a[0] <b", "(a[0] < b)"),
        ("{ a: 1 } <b", "({a: 1} < b)"),
    ]);
}
