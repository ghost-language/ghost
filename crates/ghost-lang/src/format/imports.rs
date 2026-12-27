//! Puts the imports of a program in order: what comes with Ghost or a host first, then
//! files, and of each the shortest line first. The names in braces go by length as well.
//!
//! An import runs the file it names, so files only change places if none of them does more
//! than declare something. What is not a file does nothing when it is imported.

use crate::machine::import::place;
use crate::names::Names;
use crate::parser::{self, is_package, scheme};
use crate::source::{SourceId, Sources, Span};
use crate::token::Token;
use crate::tree::{ExprId, ExprKind, Import, MapKey, Member, MemberKind, Name, Stmt, Target, Tree};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// What an import is sorted by: how long it is on one line, and then what it says.
type Key = (usize, String);

/// An import of a formatted program, with the comments above it.
struct Line<'a> {
    import: &'a Import,
    /// All of it, up to where the next line begins, and the import by itself.
    whole: Span,
    code: Span,
}

/// Answers a formatted program with its imports in order, unless they are already. `path`
/// is its file, if it has one.
pub(super) fn in_order(
    sources: &Sources,
    source: SourceId,
    tree: &Tree,
    names: &mut Names,
    path: Option<&Path>,
) -> Option<String> {
    let text = sources.text(source);
    let mut ordered = String::with_capacity(text.len());
    let mut done = 0;
    let tokens = super::tokens(sources, source, names);
    let names = &*names;
    for run in runs(text, tree, &tokens) {
        let (Some(first), Some(last)) = (run.first(), run.last()) else { continue };
        ordered += &text[done..first.whole.start as usize];
        done = last.whole.end as usize;
        let is_file = |line: &Line<'_>| scheme(names.text(line.import.path)).is_none();
        let (mut files, mut others) = (Vec::new(), Vec::new());
        for line in &run {
            let entry = (key(line.code.of(text)), with_names_in_order(line, text));
            if is_file(line) { &mut files } else { &mut others }.push(entry);
        }
        if !can_move(&run, names) {
            // Only the names in them do.
            run.iter().for_each(|line| ordered += &with_names_in_order(line, text));
            continue;
        }
        others.sort();
        if !files.is_sorted()
            && path.is_some_and(|path| {
                let mut known = Known::from([(path.to_path_buf(), false)]);
                let mut imports = run.iter().filter(|line| is_file(line));
                imports.all(|line| only_declares(path, names.text(line.import.path), &mut known))
            })
        {
            files.sort();
        }
        others.iter().chain(&files).for_each(|entry| ordered += &entry.1);
    }
    ordered += &text[done..];
    (ordered != text).then_some(ordered)
}

/// The imports at the top of a program that no empty line and nothing else is between.
fn runs<'a>(text: &str, tree: &'a Tree, tokens: &[Token]) -> Vec<Vec<Line<'a>>> {
    let mut runs: Vec<Vec<Line<'_>>> = Vec::new();
    for statement in &tree.body.statements {
        let Stmt::Expression(id) = statement else { continue };
        let ExprKind::Import(import) = &tree[*id].kind else { continue };
        let code = Span { start: tree[*id].span.start, end: import.path_span.end };
        let code = match import.module {
            crate::tree::ModuleName::Given(name) => {
                Span { end: code.end.max(name.span.end), ..code }
            }
            _ => code,
        };
        let line_end = text[code.end as usize..]
            .find('\n')
            .map_or(text.len(), |end| code.end as usize + end + 1);
        let mut start = text[..code.start as usize].rfind('\n').map_or(0, |end| end + 1);
        // A comment that the file begins with is about the file.
        let before = tokens.partition_point(|token| token.span.start < code.start);
        let before = before.checked_sub(1).map_or(0, |last| tokens[last].span.end as usize);
        let mut above = start;
        while above > before {
            let line = text[..above - 1].rfind('\n').map_or(0, |end| end + 1);
            if line < before || !text[line..above].starts_with("//") {
                break;
            }
            above = line;
        }
        if above > 0 {
            start = above;
        }
        let whole = Span { start: start as u32, end: line_end as u32 };
        let line = Line { import, whole, code };
        match runs.last_mut() {
            Some(run) if run.last().is_some_and(|last| last.whole.end == whole.start) => {
                run.push(line);
            }
            _ => runs.push(vec![line]),
        }
    }
    runs
}

/// Whether it makes no difference which of some imports comes first, but for what the
/// files do. Of two that give the same name, the later one counts.
fn can_move(run: &[Line<'_>], names: &Names) -> bool {
    let mut known = HashSet::new();
    run.iter().all(|line| {
        let import = line.import;
        // A comment can be about all that follows.
        !import.everything
            && import
                .module_name()
                .into_iter()
                .chain(import.names.iter().map(|name| name.1.symbol))
                .all(|name| known.insert(names.text(name)))
    })
}

fn key(code: &str) -> Key {
    let mut line = code.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.contains(", }") {
        line = line.replace(", }", " }");
    }
    (line.chars().count(), line)
}

/// The lines of an import with the names in it in order, each where another one was.
fn with_names_in_order(line: &Line<'_>, text: &str) -> String {
    let whole = line.whole.of(text);
    let places: Vec<Span> = line.import.names.iter().map(both).collect();
    let mut sorted = places.clone();
    sorted.sort_by_key(|name| key(name.of(text)));
    let (Some(first), Some(last)) = (places.first(), places.last()) else { return whole.into() };
    // A comment among them is about one of them, and there is no telling which.
    let between = &text[first.start as usize..line.import.path_span.start as usize];
    if sorted == places || between.contains("//") || between.contains("/*") {
        return whole.into();
    }
    let mut written = text[line.whole.start as usize..first.start as usize].to_owned();
    for (index, name) in sorted.iter().enumerate() {
        written += name.of(text);
        let next = places.get(index + 1).map_or(last.end, |next| next.start);
        written += &text[places[index].end as usize..next as usize];
    }
    written + &text[last.end as usize..line.whole.end as usize]
}

/// `a as b`
fn both((name, alias): &(Name, Name)) -> Span {
    Span { start: name.span.start, end: alias.span.end }
}

/// Which files only declare things. One that is being looked at counts as one that does
/// more, since where files import each other it matters which comes first.
type Known = HashMap<PathBuf, bool>;

/// Whether importing a file does nothing but declare what is in it, and in what it imports.
fn only_declares(from: &Path, name: &str, known: &mut Known) -> bool {
    if is_package(name) {
        return false;
    }
    let path = place(from.parent().unwrap_or(Path::new("")), name);
    if let Some(&known) = known.get(&path) {
        return known;
    }
    known.insert(path.clone(), false);
    let Ok(text) = fs::read_to_string(&path) else { return false };
    let (mut sources, mut names) = (Sources::default(), Names::default());
    let source = sources.add(name, text);
    let Ok((tree, _)) = parser::parse_noting(&sources, source, &mut names) else { return false };
    let is_plain = tree.body.statements.iter().all(|statement| match statement {
        Stmt::Expression(id) => match &tree[*id].kind {
            ExprKind::Import(import) => {
                let name = names.text(import.path);
                scheme(name).is_some() || only_declares(&path, name, known)
            }
            _ => is_plain(&tree, *id),
        },
        Stmt::Declare { target: Target::Place(_), value, .. } => {
            value.is_none_or(|value| is_plain(&tree, value))
        }
        _ => false,
    });
    known.insert(path, is_plain);
    is_plain
}

/// Whether working out a value runs no code of the program's.
fn is_plain(tree: &Tree, id: ExprId) -> bool {
    let is_plain = |id: &ExprId| is_plain(tree, *id);
    match &tree[id].kind {
        ExprKind::Null
        | ExprKind::Bool(_)
        | ExprKind::Integer(_)
        | ExprKind::Decimal(_)
        | ExprKind::String(_)
        | ExprKind::Name(_)
        | ExprKind::Function(_) => true,
        ExprKind::Unary(_, value) => is_plain(value),
        ExprKind::Binary(_, left, right) => is_plain(left) && is_plain(right),
        ExprKind::List(items) => items.iter().all(is_plain),
        ExprKind::Map(entries) => entries.iter().all(|(key, value)| {
            is_plain(value) && !matches!(key, MapKey::Value(key) if !is_plain(key))
        }),
        ExprKind::Class(class) => class.members.iter().all(|member| is_quiet(tree, member)),
        ExprKind::Trait(declared) => declared.members.iter().all(|member| is_quiet(tree, member)),
        ExprKind::Interface(_) | ExprKind::Enum(_) | ExprKind::Type(_) => true,
        _ => false,
    }
}

/// Whether a member does nothing until there is an instance.
fn is_quiet(tree: &Tree, member: &Member) -> bool {
    match &member.kind {
        MemberKind::Field { value: Some(value), .. } if member.is_static => is_plain(tree, *value),
        _ => true,
    }
}
