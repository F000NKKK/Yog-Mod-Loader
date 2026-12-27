//! Procedural macros: written in Yog Script, run by the interpreter while
//! a source is checked.

use yog_ids::script_problem;
use yog_script_build::{MacroLibrary, Project, check_source_using};

const LIBRARY: &str = "using System.Meta;\n\
    [ProcMacro]\nstring Twice(string input) => \"(\" + input + \") * 2\";\n\
    [DeriveMacro]\nstring Describe(Item item) {\n\
        let mut names = \"\";\n\
        foreach (let f in item.Fields) { names = names + f.Name + \" \"; }\n\
        return \"string \" + item.Name + \"Fields() => \\\"\" + names.Trim() + \"\\\";\";\n\
    }\n\
    [Macro]\nclass Logged : Attribute {\n\
        public static string Expand(string args, Item item) =>\n\
            item.Source + \" string \" + item.Name + \"Log() => \\\"\" + args + \"\\\";\";\n\
    }\n";

fn library() -> MacroLibrary {
    match MacroLibrary::load(&[("Macros.ys".to_string(), LIBRARY.to_string())]) {
        Ok(lib) => lib,
        Err(problems) => panic!("{problems:#?}"),
    }
}

fn codes(src: &str) -> Vec<String> {
    let lib = library();
    check_source_using(
        "A.ys",
        src,
        |_| Err(String::new()),
        Project {
            macros: Some(&lib),
            ..Project::default()
        },
    )
    .into_iter()
    .filter_map(|d| d.code.map(|c| c.to_string()))
    .collect()
}

#[test]
fn a_function_like_macro_writes_code() {
    assert!(codes("i32 F() => Twice!(1 + 2);\n").is_empty());
    // What it writes is checked as code.
    assert_eq!(
        codes("string F() => Twice!(1 + 2);\n"),
        [script_problem::TYPE_MISMATCH]
    );
}

#[test]
fn a_derive_adds_after_its_type() {
    let src = "[Derive(Describe)]\nrecord Pos(i32 X, i32 Y);\nstring F() => PosFields();\n";
    assert!(codes(src).is_empty(), "{:?}", codes(src));
    assert_eq!(
        codes("[Derive(Nope)]\nrecord Pos(i32 X);\n"),
        [script_problem::MACRO]
    );
}

#[test]
fn an_attribute_macro_rewrites_its_declaration() {
    let src =
        "[Logged(hello)]\nrecord Pos(i32 X);\nstring F() => PosLog();\ni32 G() => new Pos(1).X;\n";
    assert!(codes(src).is_empty(), "{:?}", codes(src));
}

#[test]
fn separate_macro_sources_keep_their_checked_bit_width() {
    use yog_script_analyze::macros::ProcMacros;
    let narrow = r#"using System.Meta;
[ProcMacro]
string NarrowBits(string input) { let x = 1i32 << 32; return "" + x; }
"#;
    let wide = r#"using System.Meta;
[ProcMacro]
string WidenedBit(string input) { let x = 1i64 << 32; return "" + x; }
"#;
    let lib = MacroLibrary::load(&[
        ("Narrow.ys".to_string(), narrow.to_string()),
        ("Wide.ys".to_string(), wide.to_string()),
    ])
    .unwrap_or_else(|problems| panic!("{problems:#?}"));
    assert_eq!(lib.call("NarrowBits", ""), Some(Ok("1".to_string())));
    assert_eq!(
        lib.call("WidenedBit", ""),
        Some(Ok("4294967296".to_string()))
    );
}

#[test]
fn procedural_macros_keep_width_inside_copied_functions() {
    use yog_script_analyze::macros::ProcMacros;
    let narrow = r#"using System.Meta;
[ProcMacro]
string NarrowCopy(string input) { i32 Shift(i32 x) => x << 32; return "" + Shift(1); }
"#;
    let wide = r#"using System.Meta;
[ProcMacro]
string WideCopy(string input) { Func<i64, i64> shift = x => x << 32; return "" + shift(1i64); }
"#;
    let lib = MacroLibrary::load(&[
        ("NarrowCopy.ys".to_string(), narrow.to_string()),
        ("WideCopy.ys".to_string(), wide.to_string()),
    ])
    .unwrap_or_else(|problems| panic!("{problems:#?}"));
    for _ in 0..16 {
        assert_eq!(lib.call("NarrowCopy", ""), Some(Ok("1".to_string())));
        assert_eq!(lib.call("WideCopy", ""), Some(Ok("4294967296".to_string())));
    }
}
