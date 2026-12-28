//! Writing programs in one style.

use ghost_lang::color::Profile;
use ghost_lang::format::{format, format_file};

fn formatted(text: &str) -> String {
    format("main.gs", text, Profile::Plain).unwrap()
}

fn check(table: &[(&str, &str)]) {
    for (before, after) in table {
        assert_eq!(formatted(before), *after);
        // What is formatted already stays as it is.
        assert_eq!(formatted(after), *after);
    }
}

#[test]
fn spaces_go_where_they_belong() {
    check(&[
        ("let a=1+2*-3;", "let a = 1 + 2 * -3;\n"),
        ("let n = - - 1 - - 2;", "let n = - -1 - -2;\n"),
        ("if(a){b()}else if(c){d()}else{}", "if (a) { b(); } else if (c) { d(); } else {}\n"),
        ("if(a)b();else   if(c)d();else{e()}", "if (a) b(); else if (c) d(); else { e(); }\n"),
        ("if(a)b();\n  else c();\nd();", "if (a) b();\nelse c();\nd();\n"),
        (
            "while(a)-b;for(;;)(c)();if(a)[b]=c;",
            "while (a) -b;\nfor (;;) (c)();\nif (a) [b] = c;\n",
        ),
        ("if(a)!b;if(a){b;}else-c;", "if (a) !b;\nif (a) { b; } else -c;\n"),
        (
            "if(a)f(\nb\n);else for(;;){\nc()\n}",
            "if (a) f(\n    b,\n); else for (;;) {\n    c();\n}\n",
        ),
        ("function f(){if(a)return 1}", "function f() { if (a) return 1; }\n"),
        ("if(a)for(;;){};else b();", "if (a) for (;;) {} else b();\n"),
        ("if(a) /* why */ b(); // c", "if (a) /* why */ b(); // c\n"),
        ("let m={a:1,'b':[ 1,2 ]};", "let m = { a: 1, \"b\": [1, 2] };\n"),
        ("let r = 0 ..< 10; ", "let r = 0..<10;\n"),
        ("x = a?.b ?. (1) ?? !c;", "x = a?.b?.(1) ?? !c;\n"),
        ("x = a?b:c?d:e;", "x = a ? b : c ? d : e;\n"),
        ("let f=function (a,b=1,...c){return};", "let f = function(a, b = 1, ...c) { return; };\n"),
        ("let f=(a)=>({a});", "let f = (a) => ({ a });\n"),
        ("for(;;){break}", "for (;;) { break }\n"),
        ("for(let i=0;i<3;i ++){}", "for (let i = 0; i < 3; i++) {}\n"),
        ("let t=`a${ {b:1}.b+1 }c`;", "let t = `a${{ b: 1 }.b + 1}c`;\n"),
        ("import \"a\";import{b as c}from\"d\";", "import \"a\";\nimport { b as c } from \"d\";\n"),
        ("enum E{A,B=2;get x(){return 1}}", "enum E { A, B = 2; get x() { return 1; } }\n"),
        ("assert(a)==b ;assert!a;assert[1];", "assert (a) == b;\nassert !a;\nassert [1];\n"),
        ("function f(a:A ?,b : c|d ?=null) :e ?{}", "function f(a: A?, b: c | d? = null): e? {}\n"),
        ("let f=(a:b) :c=>a?b:c;", "let f = (a: b): c => a ? b : c;\n"),
        ("class A{x:b ?;y : c=1;get z() :d{}}", "class A { x: b?; y: c = 1; get z(): d {} }\n"),
        ("let a:b=1;const c :d ?=null;", "let a: b = 1;\nconst c: d? = null;\n"),
        ("let a:list < b >= [];", "let a: list<b>= [];\n"),
        (
            "function f(a:map<b,list<c|d> >?):Set <e>{g<h;i>j;k}",
            "function f(a: map<b, list<c | d>>?): Set<e> { g < h; i > j; k }\n",
        ),
        ("type a={b:c,d:{e:f}}|-1| 'x' ;", "type a = { b: c, d: { e: f } } | -1 | \"x\";\n"),
        ("type a={\nb:list<\nc>,\n};", "type a = {\n    b: list<\n        c\n    >,\n};\n"),
        ("export  type a=b;type(a);type=a;", "export type a = b;\ntype(a);\ntype = a;\n"),
        ("for(let a:b in c){}", "for (let a: b in c) {}\n"),
        ("a . class . if ( 1 ) [ 2 ];", "a.class.if(1)[2];\n"),
        (
            "async function f(){await(a);await[b];await -c}",
            "async function f() { await (a); await [b]; await -c; }\n",
        ),
        ("let f=async(a,b)=>await a ( b ) . c;", "let f = async (a, b) => await a(b).c;\n"),
        ("let f=async  a=>{await!a};", "let f = async a => { await !a; };\n"),
        (
            "let f=function (){yield(1);yield[2];yield-3;yield ;};",
            "let f = function() { yield (1); yield [2]; yield -3; yield; };\n",
        ),
        ("class A{static async  a(){}}", "class A { static async a() {} }\n"),
        ("a . async ( 1 ) . await;", "a.async(1).await;\n"),
    ]);
}

#[test]
fn strings_have_double_quotes_unless_they_hold_some() {
    check(&[
        ("a('b');", "a(\"b\");\n"),
        (r"a('it\'s');", "a(\"it's\");\n"),
        (r"a('\\\'\n\q');", "a(\"\\\\'\\n\\q\");\n"),
        ("a('say \"b\"');", "a('say \"b\"');\n"),
    ]);
}

#[test]
fn a_line_ends_where_it_did() {
    check(&[
        ("a();b();", "a();\nb();\n"),
        ("\n\na();\n\n\n\nb();\n\n", "a();\n\nb();\n"),
        ("if (a) {\n\nb()\n\n}", "if (a) {\n    b();\n}\n"),
        ("if (a) {\nb() }\nelse\n{ c() }", "if (a) {\n    b();\n} else { c(); }\n"),
        ("let l = [\n1,\n2\n];", "let l = [\n    1,\n    2,\n];\n"),
        ("let l = [1,\n2\n];", "let l = [1,\n    2];\n"),
        ("import {\n*\n} from \"a\";", "import {\n    *\n} from \"a\";\n"),
        ("let l = [1, 2,];", "let l = [1, 2];\n"),
        ("a(b, {\nc: 1\n}, d);", "a(b, {\n    c: 1,\n}, d);\n"),
        (
            "let x = a\n.b()\n.c(d => {\ne()\n});",
            "let x = a\n    .b()\n    .c(d => {\n        e();\n    });\n",
        ),
        ("let x = a or\nb;", "let x = a or\n    b;\n"),
        ("function f(a,\nb) {\nreturn a;\n}", "function f(a,\n    b) {\n    return a;\n}\n"),
        ("let s = \"a\n  b\";\nc();", "let s = \"a\n  b\";\nc();\n"),
    ]);
}

#[test]
fn a_file_ends_with_one_new_line() {
    check(&[
        ("a();", "a();\n"),
        ("a();\n", "a();\n"),
        ("a();\n\n\n\n", "a();\n"),
        ("a();\n  \n\t\n", "a();\n"),
        ("a();\r\n\r\n\r\n", "a();\n"),
        ("a();\n// b\n\n\n", "a();\n// b\n"),
        ("// a\n\n\n", "// a\n"),
        ("let s = `a\n\n`;\n\n", "let s = `a\n\n`;\n"),
        ("\n\n\n", ""),
    ]);
}

#[test]
fn comments_stay_with_what_they_are_about() {
    check(&[
        ("// a", "// a\n"),
        ("", ""),
        ("a();// b\nccc(); # d", "a();   // b\nccc(); # d\n"),
        ("a(); // b\n\nccc(); // d", "a(); // b\n\nccc(); // d\n"),
        ("if (a) {// b\n// c\n}", "if (a) { // b\n    // c\n}\n"),
        (
            "let m = {\na: 1 // b\n, c: 2 // d\n};",
            "let m = {\n    a: 1, // b\n    c: 2, // d\n};\n",
        ),
        ("let a = 1 // b\n;", "let a = 1; // b\n"),
        ("enum A { B// c\n, D }", "enum A {\n    B, // c\n    D,\n}\n"),
        ("a?.[// b\n0];", "a?.[ // b\n    0\n];\n"),
        ("a(/* b */ c, d /* e */);", "a(/* b */ c, d /* e */);\n"),
        (
            "class A {\n/**\n* b\n*/\nc() {}\n}",
            "class A {\n    /**\n     * b\n     */\n    c() {}\n}\n",
        ),
        ("if (a) {\nb();\n// c\n}\n// d", "if (a) {\n    b();\n    // c\n}\n// d\n"),
    ]);
}

#[test]
fn the_answer_of_a_block_stays_bare_on_one_line() {
    check(&[
        ("let a = try { b() } catch { null };", "let a = try { b() } catch { null };\n"),
        ("let a = if (b) { c() } else { d };", "let a = if (b) { c() } else { d };\n"),
        ("let a = if (b) {\nc() } else { d };", "let a = if (b) {\n    c();\n} else { d };\n"),
        ("try { b() } catch { c() }", "try { b(); } catch { c(); }\n"),
        ("let a = () => { b() };", "let a = () => { b(); };\n"),
        ("let a = if (b) { () => { c() } };", "let a = if (b) { () => { c(); } };\n"),
    ]);
}

#[test]
fn semicolons_that_end_nothing_go() {
    check(&[
        ("a()", "a();\n"),
        ("if (a) {};b()", "if (a) {}\nb();\n"),
        ("class A { b() {}; c }", "class A { b() {} c; }\n"),
        (
            "let f = x => switch (x) { case 1 { 2 } };",
            "let f = x => switch (x) { case 1 { 2 } };\n",
        ),
    ]);
}

#[test]
fn what_can_not_be_read_is_reported() {
    let report = format("main.gs", "let = 1;", Profile::Plain).unwrap_err();
    assert!(report.starts_with("syntax error: expected a name, found `=`\n --> main.gs:1:5"));
}

#[test]
fn tags_are_set_in_like_brackets() {
    check(&[
        ("a(<Row   gap = { 2 }  isOpen>x</Row>);", "a(<Row gap={2} isOpen>x</Row>);\n"),
        ("a(<Row {... look}  a='b'/>);", "a(<Row {...look} a=\"b\" />);\n"),
        ("a(<Row a={ {b:1} } c={ [1,2] }/>);", "a(<Row a={{ b: 1 }} c={[1, 2]} />);\n"),
        ("a(<ui . Row ></ui . Row >);", "a(<ui.Row></ui.Row>);\n"),
        ("a(<>x</ >);", "a(<>x</>);\n"),
        ("a(<A> b {c }<D/> <E>f</E >  </A>);", "a(<A> b {c}<D /> <E>f</E>  </A>);\n"),
        ("let x=a?<A/>:<B/>;", "let x = a ? <A /> : <B />;\n"),
        ("a(<A>{b.map(c=><D>{c}</D>)}</A>);", "a(<A>{b.map(c => <D>{c}</D>)}</A>);\n"),
        ("a(<A>{if(b){<C/>}else{null}}</A>);", "a(<A>{if (b) { <C /> } else { null }}</A>);\n"),
        ("a(<A>b</A>,c);", "a(<A>b</A>, c);\n"),
        ("a(<A>\n</A>);", "a(<A></A>);\n"),
        ("a(<A>1 < 2, don't // no \"remark\"</A>);", "a(<A>1 < 2, don't // no \"remark\"</A>);\n"),
        (
            "a(<A data-id=\"1\" xlink:href=\"2\" class=\"c\" />);",
            "a(<A data-id=\"1\" xlink:href=\"2\" class=\"c\" />);\n",
        ),
    ]);
    // Lines end where they did.
    check(&[
        (
            "function f() {\nreturn (\n<Row gap={2}>\nHello\n  <B>x</B>\n\n\n{y}\n </Row>\n);\n}",
            "function f() {\n    return (\n        <Row gap={2}>\n            Hello\n            <B>x</B>\n\n            {y}\n        </Row>\n    );\n}\n",
        ),
        (
            "let a = (\n<Row\ngap={2}\n  align=\"center\"\n>\na text\n   over two lines\n</Row>\n);",
            "let a = (\n    <Row\n        gap={2}\n        align=\"center\"\n    >\n        a text\n        over two lines\n    </Row>\n);\n",
        ),
        (
            "let a = (\n<Row>\n{b.map(c => (\n<D>\n{c}\n</D>\n))}\n</Row>\n);",
            "let a = (\n    <Row>\n        {b.map(c => (\n            <D>\n                {c}\n            </D>\n        ))}\n    </Row>\n);\n",
        ),
        (
            "let a = (\n<Row>\n{if (b) {\n<C />\n} else {\n<D />\n}}\n{// a remark\n}\n</Row>\n);",
            "let a = (\n    <Row>\n        {if (b) {\n            <C />;\n        } else {\n            <D />;\n        }}\n        { // a remark\n        }\n    </Row>\n);\n",
        ),
        (
            "let a = (\n<Row>\nHello <B>x</B> and {y},\nhow are you?\n</Row>\n);",
            "let a = (\n    <Row>\n        Hello <B>x</B> and {y},\n        how are you?\n    </Row>\n);\n",
        ),
        ("let a = (\n<Row\ngap={2}\n/>\n);", "let a = (\n    <Row\n        gap={2}\n    />\n);\n"),
        // A tag by itself needs no `,` after it.
        (
            "log(\n<A />,\n);\nlog(\n<A />,\nb\n);",
            "log(\n    <A />\n);\nlog(\n    <A />,\n    b,\n);\n",
        ),
    ]);
}

#[test]
fn imports_go_by_the_length_of_their_line() {
    check(&[
        (
            "import { sin, pi } from \"ghost:math\";\nimport \"ghost:os\";\nimport \"ghost:json\";",
            "import \"ghost:os\";\nimport \"ghost:json\";\nimport { pi, sin } from \"ghost:math\";\n",
        ),
        // Equal ones go by the alphabet, and an empty line keeps them apart.
        (
            "import \"ghost:path\";\nimport \"ghost:json\";\n\nimport \"ghost:os\";",
            "import \"ghost:json\";\nimport \"ghost:path\";\n\nimport \"ghost:os\";\n",
        ),
        ("import { bb as c, a, ddd } from \"b\";", "import { a, ddd, bb as c } from \"b\";\n"),
        (
            "import {\n    ccc,\n    bb, // two\n    a,\n} from \"b\";",
            "import {\n    ccc,\n    bb, // two\n    a,\n} from \"b\";\n",
        ),
        (
            "import {\nccc,\nbb,\na\n} from \"b\";",
            "import {\n    a,\n    bb,\n    ccc,\n} from \"b\";\n",
        ),
        // Nobody knows what a file does when it is imported, but it can wait.
        (
            "import \"./longer\";\nimport \"./a\";\nimport \"ghost:math\";",
            "import \"ghost:math\";\nimport \"./longer\";\nimport \"./a\";\n",
        ),
        // The later one counts, so they stay.
        (
            "import { b, a } from \"ghost:maths\";\nimport { a } from \"ghost:x\";",
            "import { a, b } from \"ghost:maths\";\nimport { a } from \"ghost:x\";\n",
        ),
        (
            "import * from \"ghost:math\";\nimport \"ghost:os\";",
            "import * from \"ghost:math\";\nimport \"ghost:os\";\n",
        ),
    ]);
}

#[test]
fn a_comment_goes_where_its_import_goes() {
    // What looks like one can be in a text.
    let odd = "let a = \"\n// b\";\n\nimport \"ghost:math\";\nimport \"ghost:os\";";
    assert!(formatted(odd).starts_with("let a = \"\n// b\";\n\nimport \"ghost:os\";\n"));
    check(&[(
        "// The game\nimport \"ghost:math\"; // numbers\n// for the score\n// table\nimport \"ghost:os\";\nimport \"ghost:json\"; // files",
        "// The game\n// for the score\n// table\nimport \"ghost:os\";\nimport \"ghost:json\"; // files\nimport \"ghost:math\"; // numbers\n",
    )]);
}

#[test]
fn files_are_only_sorted_if_all_they_do_is_declare() {
    let folder = std::env::temp_dir().join(format!("ghost-format-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("main.gs");
    let put = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
    put(
        "score.gs",
        "import \"ghost:math\";\nimport { a } from \"./a\";\nexport let best = [1, -2];",
    );
    let quiet = [
        "export class A { b = f(); static c = 1; }\nfunction f() { return f(); }",
        "export const a = { b: () => run(), \"c\": null };\nenum E { X }\ninterface I {}",
    ];
    let loud = [
        "console.log(1);",
        "export const a = f();\nfunction f() {}",
        "export class A { static b = f(); }\nfunction f() {}",
        "export let a = `${1}`;",
        "import \"./main\";",
        "import \"./missing\";",
        "let = ;",
    ];
    let (before, sorted) = (
        "import { best } from \"./score\";\nimport \"./a\";\n",
        "import \"./a\";\nimport { best } from \"./score\";\n",
    );
    let read = |text: &str| format_file(&path, text, Profile::Plain).unwrap();
    for text in quiet {
        put("a.gs", text);
        assert_eq!(read(before), sorted, "{text}");
        assert_eq!(read(sorted), sorted);
    }
    for text in loud {
        put("a.gs", text);
        assert_eq!(read(before), before, "{text}");
        // Whoever put them in order already is not contradicted.
        assert_eq!(read(sorted), sorted);
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn what_takes_several_lines_has_room() {
    check(&[
        ("import \"a\";\nb();", "import \"a\";\n\nb();\n"),
        ("import \"a\"; // b\n// c\nd();", "import \"a\"; // b\n\n// c\nd();\n"),
        (
            "let a;\nfunction b() {\nc();\nreturn a;\n}\nb();",
            "let a;\n\nfunction b() {\n    c();\n\n    return a;\n}\n\nb();\n",
        ),
        ("function a() {}\nfunction b() {}", "function a() {}\nfunction b() {}\n"),
        ("function a() { b(); return 1; }", "function a() { b(); return 1; }\n"),
        ("function a() {\n// b\nreturn 1;\n}", "function a() {\n    // b\n    return 1;\n}\n"),
        (
            "function a() {\nb(); // c\n// d\nreturn 1;\n}",
            "function a() {\n    b(); // c\n\n    // d\n    return 1;\n}\n",
        ),
        (
            "class A {\nb;\n// c\nd() {\ne();\n}\nget f() { return 1; }\ng() { return 2; }\n}",
            "class A {\n    b;\n\n    // c\n    d() {\n        e();\n    }\n\n    get f() { return 1; }\n    g() { return 2; }\n}\n",
        ),
        (
            "const a = 1;\nconst b = () => {\nc();\n};\nconst d = [\n1,\n];\nd.e();",
            "const a = 1;\n\nconst b = () => {\n    c();\n};\n\nconst d = [\n    1,\n];\nd.e();\n",
        ),
        (
            "export class A {\nb;\n}\nexport { A };",
            "export class A {\n    b;\n}\n\nexport { A };\n",
        ),
    ]);
}
