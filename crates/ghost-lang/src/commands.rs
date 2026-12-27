//! What somebody writes after the name of a program: its commands, their arguments and options,
//! and the page that lists them. `ghost` has its own from here, and `Command` in
//! `ghost:terminal` gives them to programs.

use crate::color::{Profile, Role};
use crate::render::width_of;
pub use crate::suggest::nearest;

/// How a page of help is laid out at most, however wide the terminal is.
const WIDEST: usize = 100;
/// How long the names in a list may be before what is said about them begins below.
const LONGEST: usize = 28;

/// Something that a program can be told to do.
#[derive(Clone, Debug)]
pub struct Command {
    /// What it is called, which may be several words, or none if the program does one thing.
    words: Vec<String>,
    arguments: Vec<Argument>,
    options: Vec<Choice>,
    about: String,
}

#[derive(Clone, Debug)]
struct Argument {
    name: String,
    about: String,
    default: Given,
    /// Whether it can be left out.
    is_optional: bool,
    /// Whether it is all that is left.
    is_rest: bool,
}

/// An option, which is written with `--`.
#[derive(Clone, Debug)]
struct Choice {
    name: String,
    short: Option<char>,
    about: String,
    /// What it is unless it is written: a boolean for one that takes no value.
    default: Given,
}

/// What an argument or an option is.
#[derive(Clone, Debug, PartialEq)]
pub enum Given {
    /// It is left out.
    Nothing,
    /// Whether an option is written that takes no value.
    Flag(bool),
    /// What is written.
    Text(String),
    /// A whole number, if what it is otherwise is a number.
    Integer(i64),
    /// Any other number.
    Decimal(f64),
    /// All that is left, or every value of an option that can be repeated.
    Many(Vec<String>),
}

/// What is wrong with a description of a command, or with what somebody wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct Mistake {
    /// The mistake, in a sentence.
    pub message: String,
    /// What to do about it.
    pub help: Option<String>,
}

impl Mistake {
    fn new(message: String) -> Mistake {
        Mistake { message, help: None }
    }

    fn with_help(message: String, help: String) -> Mistake {
        Mistake { message, help: Some(help) }
    }

    /// The mistake as it is shown to whoever made it.
    pub fn render(&self, profile: Profile) -> String {
        let badge = match profile {
            Profile::Plain => "error:".to_owned(),
            Profile::Colored => profile.paint(Role::Badge, " ERROR "),
        };
        let mut text = format!("{badge} {}\n", quoted(&self.message, profile));
        if let Some(help) = &self.help {
            text +=
                &format!("{} {}\n", profile.paint(Role::Advice, "help:"), quoted(help, profile));
        }
        text
    }
}

/// Paints what is in backticks, which stay only where there is no colour.
fn quoted(text: &str, profile: Profile) -> String {
    if profile == Profile::Plain {
        return text.to_owned();
    }
    let parts = text.split('`').enumerate();
    parts
        .map(|(at, part)| if at % 2 == 1 { profile.paint(Role::First, part) } else { part.into() })
        .collect()
}

/// Reads one line of the kind `name {argument} {--option}`.
struct Reader<'a> {
    command: Command,
    whole: &'a str,
}

impl Command {
    /// Reads what a command is called and takes: `add {text} {--t|tag=misc: What it is about}`.
    pub fn read(signature: &str, about: &str) -> Result<Command, Mistake> {
        let command = Command {
            words: Vec::new(),
            arguments: Vec::new(),
            options: Vec::new(),
            about: about.trim().to_owned(),
        };
        let mut reader = Reader { command, whole: signature };
        let start = signature.find('{').unwrap_or(signature.len());
        let (words, mut rest) = signature.split_at(start);
        for word in words.split_whitespace() {
            if !is_name(word) {
                let message = format!("a command can't be called `{word}`");
                let help = "a name has letters, digits and dashes, and what it takes is in braces";
                return Err(Mistake::with_help(message, help.into()));
            }
            reader.command.words.push(word.to_owned());
        }
        while let Some(inside) = rest.strip_prefix('{') {
            let Some(end) = inside.find('}') else {
                return Err(Mistake::new(format!("there is no `}}` for `{{{}`", inside.trim())));
            };
            reader.part(inside[..end].trim())?;
            rest = inside[end + 1..].trim_start();
        }
        if !rest.is_empty() {
            let message = format!("`{}` has to be in braces, or before them", rest.trim());
            return Err(Mistake::new(message));
        }
        Ok(reader.command)
    }

    /// What it is called.
    pub fn name(&self) -> String {
        self.words.join(" ")
    }

    /// The names of all that it takes, as [`Program::find`] gives them.
    fn names(&self) -> impl Iterator<Item = &str> {
        let arguments = self.arguments.iter().map(|argument| argument.name.as_str());
        arguments.chain(self.options.iter().map(|option| option.name.as_str()))
    }

    /// How it is written, after the name of the program.
    fn usage(&self) -> String {
        let mut parts = self.words.clone();
        parts.extend(self.arguments.iter().map(Argument::shown));
        if !self.options.is_empty() {
            parts.push("[options]".into());
        }
        parts.join(" ")
    }

    /// Reads what follows the name of the command.
    fn take(&self, called: &str, given: &[String]) -> Result<Vec<(String, Given)>, Mistake> {
        let mut options: Vec<_> =
            self.options.iter().map(|option| option.default.clone()).collect();
        let mut plain = Vec::new();
        let mut given = given.iter();
        let mut is_over = false;
        while let Some(part) = given.next() {
            if is_over || part == "-" || !part.starts_with('-') || self.is_number(part) {
                plain.push(part);
            } else if part == "--" {
                is_over = true;
            } else if let Some(long) = part.strip_prefix("--") {
                let (name, value) = match long.split_once('=') {
                    Some((name, value)) => (name, Some(value.to_owned())),
                    None => (long, None),
                };
                let at = self.options.iter().position(|option| option.name == name);
                let at = at.ok_or_else(|| self.unknown(called, name))?;
                self.options[at].take(&mut options[at], &format!("--{name}"), value, &mut given)?;
            } else {
                // Several that take no value can be written as one, and the value of the last
                // can follow it at once.
                let mut letters = part[1..].chars();
                while let Some(letter) = letters.next() {
                    let at = self.options.iter().position(|option| option.short == Some(letter));
                    let Some(at) = at else {
                        let message = format!("{called} has no option `-{letter}`");
                        let long = part.trim_start_matches('-');
                        let is_long = self.options.iter().any(|option| option.name == long);
                        let help = is_long.then(|| format!("did you mean `--{long}`?"));
                        return Err(Mistake { message, help });
                    };
                    let rest = letters.as_str();
                    let takes = !matches!(self.options[at].default, Given::Flag(_));
                    let value = (takes && !rest.is_empty())
                        .then(|| rest.strip_prefix('=').unwrap_or(rest).to_owned());
                    let is_last = value.is_some();
                    let shown = format!("-{letter}");
                    self.options[at].take(&mut options[at], &shown, value, &mut given)?;
                    if is_last {
                        break;
                    }
                }
            }
        }
        let mut all = Vec::new();
        let mut plain = plain.into_iter();
        for argument in &self.arguments {
            let value = if argument.is_rest {
                let rest: Vec<_> = plain.by_ref().cloned().collect();
                if rest.is_empty() && !argument.is_optional {
                    None
                } else {
                    Some(Given::Many(rest))
                }
            } else {
                match plain.next() {
                    Some(text) => Some(argument.default.like(&argument.shown(), text)?),
                    None => argument.is_optional.then(|| argument.default.clone()),
                }
            };
            let Some(value) = value else {
                let message = format!("{called} needs {}", quote(&argument.shown()));
                return Err(Mistake::new(message));
            };
            all.push((argument.key(), value));
        }
        if let Some(more) = plain.next() {
            let count = match self.arguments.len() {
                0 => "takes no arguments".to_owned(),
                1 => "takes one argument".to_owned(),
                count => format!("takes {count} arguments"),
            };
            return Err(Mistake::new(format!("{called} {count}, and `{more}` is one more")));
        }
        let options = self.options.iter().zip(options);
        all.extend(options.map(|(option, value)| (key(&option.name), value)));
        Ok(all)
    }

    /// Whether something that begins with a dash is a number, and no option.
    fn is_number(&self, part: &str) -> bool {
        let is_option = |option: &Choice| option.short.is_some_and(|short| short.is_ascii_digit());
        number(part).is_some() && !self.options.iter().any(is_option)
    }

    #[cold]
    fn unknown(&self, called: &str, name: &str) -> Mistake {
        let message = format!("{called} has no option `--{name}`");
        let names = self.options.iter().map(|option| option.name.as_str());
        match nearest(name, names.chain(["help"])) {
            Some(meant) => Mistake::with_help(message, format!("did you mean `--{meant}`?")),
            None => Mistake::new(message),
        }
    }
}

impl Reader<'_> {
    /// Reads what is between two braces.
    fn part(&mut self, text: &str) -> Result<(), Mistake> {
        // What it is about comes after a colon and a space, so that a default can have a colon.
        let colon = text.char_indices().find(|(at, character)| {
            *character == ':' && text[at + 1..].chars().next().is_none_or(char::is_whitespace)
        });
        let (what, about) = match colon {
            Some((at, _)) => (text[..at].trim_end(), text[at + 1..].trim()),
            None => (text, ""),
        };
        // It may go over several lines, which is only how it is written.
        let about = about.split_whitespace().collect::<Vec<_>>().join(" ");
        let (name, default) = match what.split_once('=') {
            Some((name, default)) => (name.trim(), Some(default.trim())),
            None => (what, None),
        };
        let is_new = |command: &Command, name: &str| {
            let is_taken = command.names().any(|other| key(other) == key(name));
            if is_taken { Err(Mistake::new(format!("there are two of `{name}`"))) } else { Ok(()) }
        };
        if let Some(name) = name.strip_prefix("--") {
            let (short, name) = match name.split_once('|') {
                Some((short, name)) => (Some(short.trim()), name.trim()),
                None => (None, name),
            };
            self.expect_name(name)?;
            is_new(&self.command, name)?;
            let short = match short.map(|short| (short, short.chars().next())) {
                None => None,
                Some((text, Some(letter))) if text.len() == 1 && letter.is_ascii_alphanumeric() => {
                    Some(letter)
                }
                Some((text, _)) => {
                    let message = format!("`{text}` can't be short for `--{name}`");
                    return Err(Mistake::with_help(message, "one letter or digit can".into()));
                }
            };
            if let Some(short) = short
                && self.command.options.iter().any(|option| option.short == Some(short))
            {
                return Err(Mistake::new(format!("there are two of `-{short}`")));
            }
            let default = match default {
                None => Given::Flag(false),
                Some("") => Given::Nothing,
                Some("*") => Given::Many(Vec::new()),
                Some(default) => value(default),
            };
            let name = name.to_owned();
            self.command.options.push(Choice { name, short, about, default });
            return Ok(());
        }
        let (name, is_rest) = match name.strip_prefix("...") {
            Some(name) => (name, true),
            None => (name, false),
        };
        let (name, is_left) = match name.strip_suffix('?') {
            Some(name) => (name, true),
            None => (name, false),
        };
        self.expect_name(name)?;
        is_new(&self.command, name)?;
        if is_rest && default.is_some() {
            let message = format!("`...{name}` can't have a default");
            let help = format!("write `{{...{name}?}}` if there may be none");
            return Err(Mistake::with_help(message, help));
        }
        let is_optional = is_left || default.is_some();
        if let Some(last) = self.command.arguments.last() {
            if last.is_rest {
                let message = format!("`{name}` can't come after `...{}`", last.name);
                return Err(Mistake::with_help(message, "that is all that is left".into()));
            }
            if last.is_optional && !is_optional {
                let message = format!("`{name}` can't come after `{}`", last.name);
                let help = "what can be left out comes last";
                return Err(Mistake::with_help(message, help.into()));
            }
        }
        let default = default.filter(|text| !text.is_empty()).map_or(Given::Nothing, value);
        let name = name.to_owned();
        self.command.arguments.push(Argument { name, about, default, is_optional, is_rest });
        Ok(())
    }

    fn expect_name(&self, name: &str) -> Result<(), Mistake> {
        if is_name(name) {
            return Ok(());
        }
        let message = match name {
            "" => format!("there is no name in `{{}}` in `{}`", self.whole.trim()),
            _ => format!("nothing can be called `{name}` here"),
        };
        let help = "write `{name}`, `{name?}`, `{name=default}`, `{...names}`, `{--flag}` or \
                    `{--option=}`, and what it is about after a colon and a space";
        Err(Mistake::with_help(message, help.into()))
    }
}

impl Argument {
    fn shown(&self) -> String {
        let dots = if self.is_rest { "..." } else { "" };
        if self.is_optional {
            format!("[{}{dots}]", self.name)
        } else {
            format!("<{}{dots}>", self.name)
        }
    }

    fn key(&self) -> String {
        key(&self.name)
    }
}

impl Choice {
    /// Takes in one use of the option. If its value is not in the same part, it is the next.
    fn take<'a>(
        &self,
        to: &mut Given,
        shown: &str,
        value: Option<String>,
        given: &mut impl Iterator<Item = &'a String>,
    ) -> Result<(), Mistake> {
        if matches!(self.default, Given::Flag(_)) {
            if let Some(value) = value {
                return Err(Mistake::new(format!("`{shown}` takes no value, but got `{value}`")));
            }
            *to = Given::Flag(true);
            return Ok(());
        }
        let Some(value) = value.or_else(|| given.next().cloned()) else {
            return Err(Mistake::new(format!("`{shown}` needs a value after it")));
        };
        match to {
            Given::Many(all) => all.push(value),
            _ => *to = self.default.like(shown, &value)?,
        }
        Ok(())
    }

    /// How it stands in a list: `-t, --tag <value>`.
    fn shown(&self) -> String {
        let short = self.short.map_or("    ".to_owned(), |short| format!("-{short}, "));
        let value = if matches!(self.default, Given::Flag(_)) { "" } else { " <value>" };
        format!("{short}--{}{value}", self.name)
    }
}

impl Given {
    /// A text as what this is, which is what it stands for if nobody writes anything.
    fn like(&self, shown: &str, text: &str) -> Result<Given, Mistake> {
        if !matches!(self, Given::Integer(_) | Given::Decimal(_)) {
            return Ok(Given::Text(text.to_owned()));
        }
        let message = || format!("{} has to be a number, and `{text}` is none", quote(shown));
        number(text).ok_or_else(|| Mistake::new(message()))
    }

    /// What is said about it in a list.
    fn noted(&self) -> Option<String> {
        match self {
            Given::Nothing | Given::Flag(_) => None,
            Given::Text(text) => Some(format!("[{text}]")),
            Given::Integer(number) => Some(format!("[{number}]")),
            Given::Decimal(number) => Some(format!("[{number}]")),
            Given::Many(_) => Some("[can be repeated]".into()),
        }
    }
}

fn quote(text: &str) -> String {
    format!("`{text}`")
}

fn number(text: &str) -> Option<Given> {
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    // `inf` is a number to Rust.
    if !digits.starts_with(|first: char| first.is_ascii_digit() || first == '.') {
        return None;
    }
    if let Ok(number) = text.parse() {
        return Some(Given::Integer(number));
    }
    text.parse().ok().filter(|number: &f64| number.is_finite()).map(Given::Decimal)
}

fn value(text: &str) -> Given {
    number(text).unwrap_or_else(|| Given::Text(text.to_owned()))
}

/// Whether something can be the name of a command, an argument or an option.
fn is_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_alphabetic())
        && name.chars().all(|character| character.is_ascii_alphanumeric() || character == '-')
        && !name.ends_with('-')
}

/// What a program calls it: `dry-run` is `dryRun`.
fn key(name: &str) -> String {
    let mut parts = name.split('-');
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |key, part| {
        let mut letters = part.chars();
        let first = letters.next().map(|first| first.to_ascii_uppercase());
        key + &first.into_iter().chain(letters).collect::<String>()
    })
}

/// A program and all that it can be told to do.
#[derive(Clone, Copy, Debug)]
pub struct Program<'a> {
    /// What it is called.
    pub name: &'a str,
    /// Its version, if it has one to show.
    pub version: Option<&'a str>,
    /// What it is for, in a sentence.
    pub about: &'a str,
    /// Its commands, in the order that they are listed in.
    pub commands: &'a [Command],
}

/// What somebody wants.
#[derive(Clone, Debug, PartialEq)]
pub enum Wanted {
    /// The command with this number, with what it takes.
    Command(usize, Vec<(String, Given)>),
    /// Something to read: the version or the page about a command.
    Text(String),
}

impl Program<'_> {
    /// Finds out what is wanted. A page is painted for `profile` and wrapped at `width`.
    pub fn find(
        &self,
        given: &[String],
        profile: Profile,
        width: usize,
    ) -> Result<Wanted, Mistake> {
        // `help add` is another way to write `add --help`.
        let has_help = self.commands.iter().any(|command| command.words == ["help"]);
        let (given, is_help) = match given.split_first() {
            Some((first, rest)) if first == "help" && !has_help && !self.takes_any() => {
                (rest, true)
            }
            _ => (given, false),
        };
        let starts = |command: &&Command| {
            given.len() >= command.words.len()
                && command.words.iter().zip(given).all(|(a, b)| a == b)
        };
        let found = self.commands.iter().filter(starts);
        let found = found.max_by_key(|command| command.words.len());
        let words = found.map_or(0, |command| command.words.len());
        let rest = &given[words..];
        let asked = rest.iter().take_while(|part| *part != "--");
        let asks = |long: &str, short: char| {
            let is_free =
                |command: &Command| !command.options.iter().any(|option| option.name == long);
            let is_short_free = |command: &Command| {
                !command.options.iter().any(|option| option.short == Some(short))
            };
            let (long, short) = (format!("--{long}"), format!("-{short}"));
            asked.clone().any(|part| {
                *part == long && found.is_none_or(is_free)
                    || *part == short && found.is_none_or(is_short_free)
            })
        };
        if is_help || asks("help", 'h') {
            let before: Vec<_> = given.iter().take_while(|part| !part.starts_with('-')).collect();
            return match found.filter(|command| !command.words.is_empty()) {
                Some(command) => Ok(Wanted::Text(self.page_of(command, profile, width))),
                // Somebody may ask about what there is not.
                None if !before.is_empty() && !self.takes_any() && !self.is_group(&before) => {
                    Err(self.no_command(&before))
                }
                None => Ok(Wanted::Text(self.page(&before, profile, width))),
            };
        }
        if let Some(version) = self.version
            && words == 0
            && asks("version", 'v')
        {
            return Ok(Wanted::Text(format!("{} {version}\n", self.name)));
        }
        if let Some(command) = found {
            let at = self.commands.iter().position(|other| std::ptr::eq(other, command));
            let called = format!("{} {}", self.name, command.name());
            // Where nothing can follow but another command, it is one that there is not.
            let more: Vec<_> = given.iter().take_while(|part| !part.starts_with('-')).collect();
            if command.arguments.is_empty() && more.len() > words && self.is_group(&more[..words]) {
                return Err(self.no_command(&more));
            }
            let taken = command.take(&quote(called.trim()), rest);
            let taken = taken.map_err(|mistake| self.helped(mistake, command))?;
            return Ok(Wanted::Command(at.expect("it is among them"), taken));
        }
        let before: Vec<_> = given.iter().take_while(|part| !part.starts_with('-')).collect();
        match given.first() {
            None => Ok(Wanted::Text(self.page(&[], profile, width))),
            Some(first) if first.starts_with('-') => {
                let message = format!("`{}` has no option `{first}`", self.name);
                Err(Mistake::with_help(
                    message,
                    format!("`{} --help` shows what there is", self.name),
                ))
            }
            Some(_) if before.len() == given.len() && self.is_group(&before) => {
                Ok(Wanted::Text(self.page(&before, profile, width)))
            }
            Some(_) => Err(self.no_command(&before)),
        }
    }

    /// Whether anything can follow the name of the program.
    fn takes_any(&self) -> bool {
        let takes = |command: &Command| command.words.is_empty() && !command.arguments.is_empty();
        self.commands.iter().any(takes)
    }

    /// Whether there are commands that begin with some words.
    fn is_group(&self, words: &[&String]) -> bool {
        let begins = |command: &Command| {
            command.words.len() > words.len()
                && command.words.iter().zip(words).all(|(a, b)| a == *b)
        };
        self.commands.iter().any(begins)
    }

    /// Says where to read more, if there is nothing better to say.
    fn helped(&self, mut mistake: Mistake, command: &Command) -> Mistake {
        mistake.help.get_or_insert_with(|| {
            let whole = format!("{} {}", self.name, command.name());
            format!("`{} --help` shows what it takes", whole.trim())
        });
        mistake
    }

    /// The mistake of some words that are the name of nothing.
    #[cold]
    fn no_command(&self, given: &[&String]) -> Mistake {
        // As many of them as there is something for.
        let known = (0..given.len()).rev().find(|count| self.is_group(&given[..*count]));
        let (known, word) = (&given[..known.unwrap_or(0)], given[known.unwrap_or(0)]);
        let before: String = known.iter().map(|word| format!(" {word}")).collect();
        let whole = format!("{}{before}", self.name);
        let message = format!("`{whole}` has no command `{word}`");
        let inside = self
            .commands
            .iter()
            .filter(|command| command.words.iter().zip(known).all(|(a, b)| a == *b));
        let names = inside.filter_map(|command| command.words.get(known.len()));
        let help = match nearest(word, names.map(String::as_str)) {
            Some(meant) => format!("did you mean `{whole} {meant}`?"),
            None => format!("`{whole} --help` shows what there is"),
        };
        Mistake::with_help(message, help)
    }

    /// The page about everything, or about all that begins with some words.
    fn page(&self, words: &[&String], profile: Profile, width: usize) -> String {
        let mut page = Page::new(profile, width);
        let mut name = profile.paint(Role::Strong, self.name);
        if let Some(version) = self.version {
            name += &format!(" {}", profile.paint(Role::Dim, version));
        }
        page.line(&name);
        page.say(self.about);
        let is_inside = |command: &&Command| {
            !command.words.is_empty()
                && command.words.len() > words.len()
                && command.words.iter().zip(words).all(|(a, b)| a == *b)
        };
        let commands: Vec<_> = self.commands.iter().filter(is_inside).collect();
        let whole = self.commands.iter().find(|command| command.words.is_empty());
        let whole = whole.filter(|_| words.is_empty());
        page.heading("Usage");
        if let Some(whole) = whole {
            page.line(format!("  {} {}", self.name, whole.usage()).trim_end());
        }
        if !commands.is_empty() {
            let words: String = words.iter().map(|word| format!(" {word}")).collect();
            page.line(&format!("  {}{words} <command>", self.name));
        }
        let mut options = Vec::new();
        if let Some(whole) = whole {
            page.list("Arguments", whole.arguments.iter().map(Row::of_argument).collect());
            options.extend(whole.options.iter().map(Row::of_option));
        }
        page.list("Commands", commands.into_iter().map(Row::of_command).collect());
        let has = |short| {
            whole
                .is_some_and(|whole| whole.options.iter().any(|option| option.short == Some(short)))
        };
        options.push(Row::usual('h', "help", "Shows this", has('h')));
        if self.version.is_some() && words.is_empty() {
            options.push(Row::usual('v', "version", "Shows the version", has('v')));
        }
        page.list("Options", options);
        page.finish()
    }

    /// The page about one command.
    fn page_of(&self, command: &Command, profile: Profile, width: usize) -> String {
        let mut page = Page::new(profile, width);
        let name = format!("{} {}", self.name, command.name());
        page.line(&profile.paint(Role::Strong, &name));
        page.say(&command.about);
        page.heading("Usage");
        page.line(&format!("  {} {}", self.name, command.usage()));
        if self.is_group(&command.words.iter().collect::<Vec<_>>()) {
            page.line(&format!("  {name} <command>"));
        }
        page.list("Arguments", command.arguments.iter().map(Row::of_argument).collect());
        // The name of one command can be the beginning of others.
        let inside = self.commands.iter().filter(|other| {
            other.words.len() > command.words.len() && other.words.starts_with(&command.words)
        });
        page.list("Commands", inside.map(Row::of_command).collect());
        let mut options: Vec<_> = command.options.iter().map(Row::of_option).collect();
        let has_short = command.options.iter().any(|option| option.short == Some('h'));
        options.push(Row::usual('h', "help", "Shows this", has_short));
        page.list("Options", options);
        page.finish()
    }
}

/// One line of a list.
struct Row {
    name: String,
    /// What comes after the name, and matters less.
    rest: String,
    about: String,
    note: Option<String>,
}

impl Row {
    fn of_command(command: &Command) -> Row {
        let arguments = command.arguments.iter().map(|argument| format!(" {}", argument.shown()));
        let (name, about) = (command.name(), command.about.clone());
        Row { name, rest: arguments.collect(), about, note: None }
    }

    fn of_argument(argument: &Argument) -> Row {
        let note = argument.default.noted();
        let about = argument.about.clone();
        Row { name: argument.shown(), rest: String::new(), about, note }
    }

    fn of_option(option: &Choice) -> Row {
        let shown = option.shown();
        let (name, rest) = shown.split_at(shown.find(" <").unwrap_or(shown.len()));
        Row {
            name: name.into(),
            rest: rest.into(),
            about: option.about.clone(),
            note: option.default.noted(),
        }
    }

    fn usual(short: char, name: &str, about: &str, is_taken: bool) -> Row {
        let short = if is_taken { "    ".to_owned() } else { format!("-{short}, ") };
        let name = format!("{short}--{name}");
        Row { name, rest: String::new(), about: about.into(), note: None }
    }
}

/// A page of help while it is written.
struct Page {
    text: String,
    lists: Vec<(&'static str, Vec<Row>)>,
    profile: Profile,
    width: usize,
}

impl Page {
    fn new(profile: Profile, width: usize) -> Page {
        let width = width.clamp(40, WIDEST);
        Page { text: String::from("\n"), lists: Vec::new(), profile, width }
    }

    fn line(&mut self, text: &str) {
        self.text += &format!("  {text}\n");
    }

    fn heading(&mut self, text: &str) {
        self.text += &format!("\n  {}\n", self.profile.paint(Role::Strong, text));
    }

    fn say(&mut self, text: &str) {
        for line in text.lines() {
            for line in wrapped(line.trim(), self.width - 2) {
                self.line(&quoted(&line, self.profile));
            }
        }
    }

    fn list(&mut self, heading: &'static str, rows: Vec<Row>) {
        if !rows.is_empty() {
            self.lists.push((heading, rows));
        }
    }

    /// Writes the lists, all of which have what they say in one column.
    fn finish(mut self) -> String {
        let length = |row: &Row| width_of(&row.name) + width_of(&row.rest);
        let rows = self.lists.iter().flat_map(|(_, rows)| rows);
        let widest = rows.map(length).filter(|length| *length <= LONGEST).max();
        // Four before the names, and three behind the longest.
        let start = 4 + widest.unwrap_or(LONGEST) + 3;
        for (heading, rows) in std::mem::take(&mut self.lists) {
            self.heading(heading);
            for row in rows {
                let mut line = self.profile.paint(Role::First, &row.name);
                line += &self.profile.paint(Role::Dim, &row.rest);
                let used = 4 + length(&row);
                // What it stands for otherwise belongs to what is said about it.
                let note = row.note.as_deref().unwrap_or_default();
                let whole = format!("{} {note}", row.about);
                let mut lines = wrapped(whole.trim(), self.width - start).into_iter();
                if used + 2 <= start
                    && let Some(first) = lines.next()
                {
                    line += &" ".repeat(start - used);
                    line += &self.noted(&first, note);
                }
                self.line(&format!("  {}", line.trim_end()));
                for more in lines {
                    let more = self.noted(&more, note);
                    self.text += &format!("{}{more}\n", " ".repeat(start));
                }
            }
        }
        self.text.push('\n');
        self.text
    }

    /// Paints what is at the end of a line if that is the note.
    fn noted(&self, line: &str, note: &str) -> String {
        match line.strip_suffix(note).filter(|_| !note.is_empty()) {
            Some(before) => quoted(before, self.profile) + &self.profile.paint(Role::Dim, note),
            None => quoted(line, self.profile),
        }
    }
}

/// A text in lines of at most so many columns, unless a word is longer.
fn wrapped(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if width_of(line) + 1 + width_of(word) <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(signatures: &[&str], given: &str) -> Result<Wanted, String> {
        let commands = signatures.iter().map(|signature| Command::read(signature, "Does it"));
        let commands: Vec<_> = commands.collect::<Result<_, _>>().map_err(|why| why.message)?;
        let program = Program { name: "app", version: Some("1.0"), about: "", commands: &commands };
        let given: Vec<_> = given.split_whitespace().map(str::to_owned).collect();
        program.find(&given, Profile::Plain, 80).map_err(|mistake| {
            mistake.message + &mistake.help.map_or(String::new(), |help| format!(" | {help}"))
        })
    }

    fn taken(signature: &str, given: &str) -> String {
        match find(&[signature], given) {
            Ok(Wanted::Command(_, values)) => {
                let shown = values.iter().map(|(name, value)| match value {
                    Given::Nothing => format!("{name} null"),
                    Given::Flag(value) => format!("{name} {value}"),
                    Given::Text(text) => format!("{name} {text:?}"),
                    Given::Integer(value) => format!("{name} {value}"),
                    Given::Decimal(value) => format!("{name} {value:?}"),
                    Given::Many(all) => format!("{name} {all:?}"),
                });
                shown.collect::<Vec<_>>().join(", ")
            }
            Ok(Wanted::Text(_)) => "a page".into(),
            Err(why) => why,
        }
    }

    #[test]
    fn what_is_given_is_taken_apart() {
        let many = "{a} {b?} {--x|long=} {--y|yes} {--n|count=2} {--all=*}";
        for (signature, given, wanted) in [
            ("{a}", "one", "a \"one\""),
            ("{a?}", "", "a null"),
            ("{a=5}", "", "a 5"),
            ("{a=5}", "2.5", "a 2.5"),
            ("{a=5}", "-3", "a -3"),
            ("{a} {...b?}", "1 2 3", "a \"1\", b [\"2\", \"3\"]"),
            ("{a} {...b?}", "1", "a \"1\", b []"),
            ("{--dry-run} {--a=x: y}", "--dry-run", "dryRun true, a \"x\""),
            ("{--url=http://x:80/}", "", "url \"http://x:80/\""),
            (many, "p", "a \"p\", b null, long null, yes false, count 2, all []"),
            (
                many,
                "--long 1 p -yn3 --all a --all=b q",
                "a \"p\", b \"q\", long \"1\", yes true, count 3, all [\"a\", \"b\"]",
            ),
            (many, "p -xy -n=4", "a \"p\", b null, long \"y\", yes false, count 4, all []"),
            ("{a} {--y}", "-- --y", "a \"--y\", y false"),
            ("{a} {--y}", "- --y", "a \"-\", y true"),
            ("{a}", "", "`app` needs `<a>` | `app --help` shows what it takes"),
            ("{...a}", "", "`app` needs `<a...>` | `app --help` shows what it takes"),
            (
                "{a}",
                "1 2",
                "`app` takes one argument, and `2` is one more | `app --help` shows what it takes",
            ),
            ("{--yes}", "--yse", "`app` has no option `--yse` | did you mean `--yes`?"),
            ("{--yes}", "-yes", "`app` has no option `-y` | did you mean `--yes`?"),
            (
                "{--yes}",
                "--yes=1",
                "`--yes` takes no value, but got `1` | `app --help` shows what it takes",
            ),
            ("{--a=}", "--a", "`--a` needs a value after it | `app --help` shows what it takes"),
            (
                "{--a=1}",
                "--a inf",
                "`--a` has to be a number, and `inf` is none | `app --help` shows what it takes",
            ),
            ("{a}", "-h", "a page"),
            ("{a} {--h|high}", "-h 1", "a \"1\", high true"),
            ("{a} {--h|high}", "--help", "a page"),
            ("{a}", "--version", "a page"),
            ("{a}", "help", "a \"help\""),
        ] {
            assert_eq!(taken(signature, given), wanted, "{signature} with {given}");
        }
    }

    #[test]
    fn commands_are_told_apart() {
        let all = ["add {text}", "remote", "remote add {url}", "remote remove {url}", "group one"];
        let number = |given| match find(&all, given) {
            Ok(Wanted::Command(at, _)) => at.to_string(),
            Ok(Wanted::Text(text)) => text.lines().nth(1).unwrap_or(&text).trim().to_owned(),
            Err(why) => why,
        };
        for (given, wanted) in [
            ("add x", "0"),
            ("remote", "1"),
            ("remote add x", "2"),
            ("group", "app 1.0"),
            ("", "app 1.0"),
            ("help", "app 1.0"),
            ("help add", "app add"),
            ("remote remove -h", "app remote remove"),
            (
                "group two",
                "`app group` has no command `two` | `app group --help` shows what there is",
            ),
            ("group on", "`app group` has no command `on` | did you mean `app group one`?"),
            ("remote ad x", "`app remote` has no command `ad` | did you mean `app remote add`?"),
            ("ad", "`app` has no command `ad` | did you mean `app add`?"),
            ("zzz", "`app` has no command `zzz` | `app --help` shows what there is"),
            ("help zzz", "`app` has no command `zzz` | `app --help` shows what there is"),
            ("--fast", "`app` has no option `--fast` | `app --help` shows what there is"),
        ] {
            assert_eq!(number(given), wanted, "{given}");
        }
    }

    #[test]
    fn descriptions_with_mistakes_are_refused() {
        for (signature, wanted) in [
            ("a!", "a command can't be called `a!`"),
            ("a {b", "there is no `}` for `{b`"),
            ("a {b} c", "`c` has to be in braces, or before them"),
            ("a {}", "there is no name in `{}` in `a {}`"),
            ("a {b c}", "nothing can be called `b c` here"),
            ("a {b} {--b}", "there are two of `b`"),
            ("a {b-c} {bC}", "there are two of `bC`"),
            ("a {--x|b} {--x|c}", "there are two of `-x`"),
            ("a {--xy|b}", "`xy` can't be short for `--b`"),
            ("a {...b} {c}", "`c` can't come after `...b`"),
            ("a {b?} {c}", "`c` can't come after `b`"),
            ("a {...b=1}", "`...b` can't have a default"),
        ] {
            assert_eq!(find(&[signature], ""), Err(wanted.into()), "{signature}");
        }
    }
}
