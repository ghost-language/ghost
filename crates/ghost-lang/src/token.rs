//! What the scanner produces.

use crate::names::Symbol;
use crate::source::Span;

/// One token.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Token {
    /// What it is.
    pub kind: TokenKind,
    /// The text it was read from, quotes included.
    pub span: Span,
    /// The text of a name, or what a string or piece of a template says once its
    /// escapes are read. Meaningless for the rest.
    pub text: Symbol,
}

macro_rules! tokens {
    ($($(#[$doc:meta])* $name:ident $spelling:literal)*) => {
        /// The kinds of token.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum TokenKind {
            $($(#[$doc])* #[doc = concat!("`", $spelling, "`")] $name,)*
        }

        impl TokenKind {
            /// How the token is written. For the kinds with no single spelling
            /// this is the name of the kind.
            pub fn spelling(self) -> &'static str {
                match self {
                    $(TokenKind::$name => $spelling,)*
                }
            }
        }
    };
}

tokens! {
    Colon ":"
    Comma ","
    LeftBrace "{"
    LeftBracket "["
    LeftParen "("
    Minus "-"
    Plus "+"
    Question "?"
    QuestionDot "?."
    QuestionQuestion "??"
    RightBrace "}"
    RightBracket "]"
    RightParen ")"
    Semicolon ";"
    Slash "/"
    Star "*"
    Percent "%"
    Bang "!"
    Bar "|"
    BangEqual "!="
    Dot "."
    DotDot ".."
    DotDotLess "..<"
    Ellipsis "..."
    Equal "="
    EqualEqual "=="
    Arrow "=>"
    Greater ">"
    GreaterEqual ">="
    Less "<"
    LessEqual "<="
    PlusEqual "+="
    PlusPlus "++"
    MinusEqual "-="
    MinusMinus "--"
    StarEqual "*="
    SlashEqual "/="
    PercentEqual "%="

    Name "a name"
    String "a string"
    Number "a number"
    /// Template text that an interpolation follows.
    TemplateText "a template literal"
    /// The last piece of template text.
    TemplateEnd "a template literal"

    /// The `<` that a tag begins with.
    TagStart "<"
    /// The `>` after what a tag begins or ends with.
    TagEnd ">"
    /// The end of a tag with nothing in it.
    TagDone "/>"
    /// What the end of a tag begins with.
    TagClose "</"
    /// Text between tags. What only sets its lines in is not part of it.
    TagText "text"

    And "and"
    As "as"
    Assert "assert"
    Async "async"
    Await "await"
    Break "break"
    Case "case"
    Catch "catch"
    Class "class"
    Const "const"
    Continue "continue"
    Default "default"
    Else "else"
    Export "export"
    Extends "extends"
    False "false"
    For "for"
    From "from"
    Function "function"
    If "if"
    Import "import"
    In "in"
    Let "let"
    New "new"
    Null "null"
    Or "or"
    Return "return"
    Super "super"
    Switch "switch"
    This "this"
    Throw "throw"
    Trait "trait"
    True "true"
    Try "try"
    Use "use"
    While "while"
    Yield "yield"

    EndOfFile "the end of the file"
}

const KEYWORDS: [TokenKind; 37] = {
    use TokenKind::*;
    [
        And, As, Assert, Async, Await, Break, Case, Catch, Class, Const, Continue, Default, Else,
        Export, Extends, False, For, From, Function, If, Import, In, Let, New, Null, Or, Return,
        Super, Switch, This, Throw, Trait, True, Try, Use, While, Yield,
    ]
};

impl TokenKind {
    /// The reserved word a name spells, if it is one.
    pub fn keyword(name: &str) -> Option<TokenKind> {
        // The longest are `continue` and `function`.
        (2..=8)
            .contains(&name.len())
            .then(|| KEYWORDS.into_iter().find(|k| k.spelling() == name))?
    }

    /// Whether this is a reserved word.
    pub fn is_keyword(self) -> bool {
        KEYWORDS.contains(&self)
    }

    /// The kind as a sentence needs to read it. An operator or reserved word is
    /// quoted, since that is exactly what has to be typed.
    pub fn describe(self) -> String {
        use TokenKind::*;
        match self {
            Name | String | Number | TemplateText | TemplateEnd | TagText | EndOfFile => {
                self.spelling().to_string()
            }
            _ => format!("`{}`", self.spelling()),
        }
    }
}
