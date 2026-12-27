//! The pages in `docs/reference` say what there is, and their examples do what they say.

use ghost_lang::fault::{Fault, Kind};
use ghost_lang::reference::{Example, PAGES, Page};
use ghost_lang::{Checker, Interpreter};
use std::cell::RefCell;
use std::io::{self, Write};
use std::rc::Rc;

#[test]
fn pages_are_true() {
    let pages: Vec<Page> = PAGES.iter().map(|(path, text)| Page::read(path, text)).collect();
    let untrue = Checker::new().untrue(&pages, "ghost");
    assert!(untrue.is_empty(), "{}", untrue.join("\n"));
}

#[derive(Clone, Default)]
struct Written(Rc<RefCell<Vec<u8>>>);

impl Write for Written {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// What an example says that it prints: in a comment after `console.log()`, or in those that
/// stand under some code.
fn promised(text: &str) -> Vec<&str> {
    let mut promised = Vec::new();
    let mut is_after = false;
    for line in text.lines() {
        if let Some(words) = line.strip_prefix("// ") {
            promised.extend(is_after.then_some(words));
        } else {
            let prints = line.contains("console.log(");
            promised.extend(line.rsplit_once("; // ").filter(|_| prints).map(|it| it.1.trim()));
            is_after = line == "}" || prints && !line.contains("; // ");
        }
    }
    promised
}

#[test]
fn examples_do_what_they_say() {
    let mut wrong = Vec::new();
    for (path, page) in PAGES {
        for Example { text, line } in Page::examples(page) {
            let mut say = |what: String| wrong.push(format!("{path}:{line}: {what}"));
            let promised = promised(&text);
            // Some show a mistake, and say what Ghost says to it. Others need a file that isn't
            // there, or are nothing but imports.
            let is_list = text.lines().all(|line| line.is_empty() || line.starts_with("import "));
            let mut fail = |faults: &[Fault]| {
                let is_new = |it: &&Fault| {
                    let is_file = it.message.starts_with("no module found at");
                    let is_idle = is_list && it.kind == Kind::Unused;
                    !is_file && !is_idle && !page.contains(&it.message)
                };
                faults.iter().filter(is_new).for_each(|it| say(it.message.clone()));
            };
            if promised.is_empty() {
                let mut checker = Checker::new();
                checker.add_text("example.gs", &text);
                fail(&checker.finish());
                continue;
            }
            let written = Written::default();
            let mut ghost = Interpreter::new(written.clone());
            let ran = ghost.run("example.gs", &text);
            let written = String::from_utf8(written.0.borrow().clone()).unwrap();
            let mut lines = written.lines();
            if let Some(missing) =
                promised.iter().find(|&&it| !lines.any(|line| line.trim_end() == it))
            {
                say(format!("it doesn't print `{missing}` but\n{written}"));
            } else if let Err(faults) = ran {
                fail(&faults);
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
