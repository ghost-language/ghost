//! What is true of HTML, whoever writes it: which elements there are, and what has to be written
//! differently so that it stays text.

/// The elements that can have nothing in them, and so have no end.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

/// All others that a page can have, those of drawings and formulas among them.
const ELEMENTS: &[&str] = &[
    // The page and its parts.
    "a",
    "abbr",
    "address",
    "article",
    "aside",
    "audio",
    "b",
    "bdi",
    "bdo",
    "blockquote",
    "body",
    "button",
    "canvas",
    "caption",
    "cite",
    "code",
    "colgroup",
    "data",
    "datalist",
    "dd",
    "del",
    "details",
    "dfn",
    "dialog",
    "div",
    "dl",
    "dt",
    "em",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hgroup",
    "html",
    "i",
    "iframe",
    "ins",
    "kbd",
    "label",
    "legend",
    "li",
    "main",
    "map",
    "mark",
    "menu",
    "meter",
    "nav",
    "noscript",
    "object",
    "ol",
    "optgroup",
    "option",
    "output",
    "p",
    "picture",
    "pre",
    "progress",
    "q",
    "rp",
    "rt",
    "ruby",
    "s",
    "samp",
    "script",
    "search",
    "section",
    "select",
    "slot",
    "small",
    "span",
    "strong",
    "style",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "template",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "time",
    "title",
    "tr",
    "u",
    "ul",
    "var",
    "video",
    // Drawings.
    "animate",
    "animateMotion",
    "animateTransform",
    "circle",
    "clipPath",
    "defs",
    "desc",
    "ellipse",
    "feBlend",
    "feColorMatrix",
    "feComponentTransfer",
    "feComposite",
    "feConvolveMatrix",
    "feDiffuseLighting",
    "feDisplacementMap",
    "feDistantLight",
    "feDropShadow",
    "feFlood",
    "feFuncA",
    "feFuncB",
    "feFuncG",
    "feFuncR",
    "feGaussianBlur",
    "feImage",
    "feMerge",
    "feMergeNode",
    "feMorphology",
    "feOffset",
    "fePointLight",
    "feSpecularLighting",
    "feSpotLight",
    "feTile",
    "feTurbulence",
    "filter",
    "foreignObject",
    "g",
    "image",
    "line",
    "linearGradient",
    "marker",
    "mask",
    "metadata",
    "mpath",
    "path",
    "pattern",
    "polygon",
    "polyline",
    "radialGradient",
    "rect",
    "set",
    "stop",
    "svg",
    "switch",
    "symbol",
    "text",
    "textPath",
    "tspan",
    "use",
    "view",
    // Formulas.
    "annotation",
    "math",
    "menclose",
    "merror",
    "mfrac",
    "mi",
    "mmultiscripts",
    "mn",
    "mo",
    "mover",
    "mpadded",
    "mphantom",
    "mprescripts",
    "mroot",
    "mrow",
    "ms",
    "mspace",
    "msqrt",
    "mstyle",
    "msub",
    "msubsup",
    "msup",
    "mtable",
    "mtd",
    "mtext",
    "mtr",
    "munder",
    "munderover",
    "semantics",
];

/// Whether an element has no end.
pub(crate) fn is_void(name: &str) -> bool {
    VOID.contains(&name)
}

/// Whether there is such an element. One with a `-` is a page's own.
pub(crate) fn is_element(name: &str) -> bool {
    name.contains('-') || is_void(name) || ELEMENTS.contains(&name)
}

/// The names of all elements.
pub(crate) fn elements() -> impl Iterator<Item = &'static str> {
    ELEMENTS.iter().chain(VOID).copied()
}

/// What an attribute is called that is called something else in other languages with tags.
pub(crate) fn meant(attribute: &str) -> Option<&'static str> {
    Some(match attribute {
        "className" => "class",
        "htmlFor" => "for",
        "tabIndex" => "tabindex",
        "readOnly" => "readonly",
        "maxLength" => "maxlength",
        "autoFocus" => "autofocus",
        "colSpan" => "colspan",
        "rowSpan" => "rowspan",
        "srcSet" => "srcset",
        "charSet" => "charset",
        _ => return None,
    })
}

/// What is written in an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Content {
    /// Text and other elements.
    Page,
    /// JavaScript, where nothing that is escaped would be read as what it stands for.
    Script,
    /// CSS, for which the same is true.
    Style,
}

impl Content {
    pub fn of(element: &str) -> Content {
        match element {
            "script" => Content::Script,
            "style" => Content::Style,
            _ => Content::Page,
        }
    }
}

/// Writes text that stands between tags, so that nothing in it has a meaning.
pub(crate) fn escape(out: &mut String, text: &str) {
    write(out, text, false);
}

/// Writes text that stands between double quotes.
pub(crate) fn escape_quoted(out: &mut String, text: &str) {
    write(out, text, true);
}

#[inline(always)]
fn write(out: &mut String, text: &str, is_quoted: bool) {
    let mut done = 0;
    for (at, byte) in text.bytes().enumerate() {
        let written = match byte {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' if is_quoted => "&quot;",
            _ => continue,
        };
        out.push_str(&text[done..at]);
        out.push_str(written);
        done = at + 1;
    }
    out.push_str(&text[done..]);
}

/// Writes JSON as JavaScript that can stand in a page: nothing in it can end the script.
pub(crate) fn script(out: &mut String, json: &str) {
    let mut done = 0;
    for (at, character) in json.char_indices() {
        let written = match character {
            // Outside of a string JSON has none of these.
            '<' => "\\u003c",
            '>' => "\\u003e",
            '&' => "\\u0026",
            '\u{2028}' => "\\u2028",
            '\u{2029}' => "\\u2029",
            _ => continue,
        };
        out.push_str(&json[done..at]);
        out.push_str(written);
        done = at + character.len_utf8();
    }
    out.push_str(&json[done..]);
}

/// Writes text into a style sheet, which it can't end.
pub(crate) fn style(out: &mut String, text: &str) {
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        // What comes after the last one may belong to another value.
        if letter == '<' && matches!(letters.peek(), None | Some('/' | '!')) {
            out.push_str("\\3c ");
        } else {
            out.push(letter);
        }
    }
}

/// Whether an attribute says where something leads.
pub(crate) fn is_address(name: &str) -> bool {
    matches!(name, "href" | "src" | "action" | "formaction" | "xlink:href" | "poster" | "data")
}

/// Whether an address is a program that would run in the page.
pub(crate) fn is_program(address: &str) -> bool {
    // A browser skips these before the name of a scheme, and in it.
    let mut letters = address
        .chars()
        .skip_while(|letter| *letter <= ' ')
        .filter(|letter| !matches!(letter, '\t' | '\n' | '\r'));
    let start: String = letters.by_ref().take_while(|letter| *letter != ':').take(12).collect();
    start.eq_ignore_ascii_case("javascript") || start.eq_ignore_ascii_case("vbscript")
}

/// Whether an attribute has the words `true` and `false` where others are there or not.
pub(crate) fn says_whether(name: &str) -> bool {
    name.starts_with("aria-")
        || name.starts_with("data-")
        || matches!(name, "contenteditable" | "draggable" | "spellcheck")
}

/// Whether this can be the name of an attribute.
pub(crate) fn is_attribute(name: &str) -> bool {
    let is_part = |letter: char| {
        !letter.is_whitespace() && !letter.is_control() && !"\"'<>/=&`".contains(letter)
    };
    !name.is_empty() && name.chars().all(is_part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_put_in_stays_text() {
        let made = |write: fn(&mut String, &str), text: &str| {
            let mut out = String::new();
            write(&mut out, text);
            out
        };
        assert_eq!(made(escape, "a<b>&\"é"), "a&lt;b&gt;&amp;\"é");
        assert_eq!(made(escape_quoted, "a<b>&\"é"), "a&lt;b&gt;&amp;&quot;é");
        assert_eq!(made(script, "\"</script>\u{2028}\""), "\"\\u003c/script\\u003e\\u2028\"");
        assert_eq!(made(style, "a < b</STYLE><!--<"), "a < b\\3c /STYLE>\\3c !--\\3c ");
    }

    #[test]
    fn nothing_gets_out_unescaped() {
        const PARTS: [&str; 16] = [
            "<", ">", "&", "\"", "'", "</", "script>", "style>", "<!--", "-->", "]]>", "\\", "\0",
            "é", "\u{2028}", "a",
        ];
        let mut state = 1_u32;
        for _ in 0..if cfg!(miri) { 50 } else { 20_000 } {
            let mut text = String::new();
            for _ in 0..6 {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                text += PARTS[state as usize >> 28];
            }
            let made = |write: fn(&mut String, &str)| {
                let mut out = String::new();
                write(&mut out, &text);
                out
            };
            let back = |text: String| {
                let text = text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"");
                text.replace("&#39;", "'").replace("&amp;", "&")
            };
            let (between, quoted) = (made(escape), made(escape_quoted));
            assert!(!between.contains(['<', '>']) && !quoted.contains(['<', '>', '"']), "{text:?}");
            assert_eq!([back(between), back(quoted)], [text.clone(), text.clone()]);
            let style = made(style);
            assert!(!style.contains("</") && !style.contains("<!") && !style.ends_with('<'));
            let string = format!("\"{}\"", text.escape_debug());
            let mut out = String::new();
            script(&mut out, &string);
            assert!(!out.contains(['<', '>', '\u{2028}']), "{out:?}");
        }
    }

    #[test]
    fn programs_are_no_addresses() {
        for address in ["javascript:a", " \u{1}JavaScript:a", "java\nscript\t:a", "vbscript:a"] {
            assert!(is_program(address), "{address:?}");
        }
        for address in ["/javascript:a", "https://a", "javascript", "mailto:a", "", "a:b"] {
            assert_eq!(is_program(address), address == "javascript", "{address:?}");
        }
    }

    #[test]
    fn names_are_listed_once() {
        let mut names: Vec<_> = elements().collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }
}
