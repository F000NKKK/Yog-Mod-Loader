use std::borrow::Cow;
use yog_data::snbt::{SnbtCompound, SnbtErrorKind};

#[test]
fn edits_only_the_named_outer_field() {
    let source = r#" {Air:300s,Inventory:[{Slot:0b,components:{"minecraft:custom_name":'"a,b]"'},id:"minecraft:stone"}],Pos:[1.0d,2.0d,3.0d]} "#;
    let nbt = SnbtCompound::parse(source).unwrap();
    assert_eq!(nbt.raw("Air"), Some("300s"));
    assert_eq!(nbt.raw("Slot"), None);
    assert_eq!(nbt.raw("Pos"), Some("[1.0d,2.0d,3.0d]"));
    assert_eq!(
        nbt.with_raw("Inventory", "[]").unwrap(),
        r#" {Air:300s,Inventory:[],Pos:[1.0d,2.0d,3.0d]} "#
    );
    let original = nbt.raw("Inventory").unwrap();
    assert!(std::ptr::eq(
        original.as_ptr(),
        source[source.find("[{Slot").unwrap()..].as_ptr()
    ));
}

#[test]
fn exact_string_keys_and_duplicate_values() {
    let source = r#"{x:"initial",nested:{x:"inner"},'玩家🌍':'a,b]\\\'x',"a\\\"b":"\"quote\"","x":"last",s:"borrow"}"#;
    let nbt = SnbtCompound::parse(source).unwrap();
    assert_eq!(nbt.quoted_string("x"), Some(Cow::Borrowed("last")));
    assert_eq!(nbt.quoted_string("s"), Some(Cow::Borrowed("borrow")));
    assert_eq!(nbt.quoted_string("玩家🌍").as_deref(), Some("a,b]\\'x"));
    assert_eq!(nbt.quoted_string("a\\\"b").as_deref(), Some("\"quote\""));
    assert_eq!(nbt.quoted_string("nested"), None);
    assert!(
        nbt.with_string("x", "new")
            .contains(r#"x:"initial",nested:{x:"inner"}"#)
    );
    let changed = nbt.with_string("x", "new");
    assert_eq!(
        SnbtCompound::parse(&changed)
            .unwrap()
            .quoted_string("x")
            .as_deref(),
        Some("new")
    );
}

#[test]
fn creates_and_replaces_arbitrary_string_fields() {
    for source in ["{}", " { } ", "{A:1, }", "{A:[I;1,2,3],B:[B;1b,-2b]}"] {
        let nbt = SnbtCompound::parse(source).unwrap();
        for key in ["name", "", "a:b", "a,b", "a\"b", "🌍", "a\\b"] {
            for value in ["", "hi", "🌍", "a\"b", "a'b", "\\x", "{}:,[]"] {
                let changed = nbt.with_string(key, value);
                let parsed = SnbtCompound::parse(&changed).unwrap();
                assert_eq!(
                    parsed.quoted_string(key).as_deref(),
                    Some(value),
                    "{changed}"
                );
                let replaced = parsed.with_string(key, "replacement");
                assert_eq!(
                    SnbtCompound::parse(&replaced)
                        .unwrap()
                        .quoted_string(key)
                        .as_deref(),
                    Some("replacement")
                );
            }
        }
    }
}

#[test]
fn rejects_broken_structure_and_field_injection() {
    for text in [
        "",
        "[]",
        "{",
        "{a}",
        "{a:}",
        "{a:1 b:2}",
        "{a:[1}}",
        "{a:'bad\\x'}",
        "{a:'unterminated}",
        "{a:1}garbage",
        "{a:{x:}}",
        "{a:[I;1,,2]}",
        "{a:😀}",
        "{a:\"escaped\\",
    ] {
        assert!(SnbtCompound::parse(text).is_err(), "{text}");
    }
    let nbt = SnbtCompound::parse("{a:1,b:2}").unwrap();
    for injection in ["", "}", "1,b:99", "[1}]", "1 2", "{x:}"] {
        assert!(nbt.with_raw("a", injection).is_err(), "{injection}");
    }
    assert_eq!(
        nbt.with_raw("a", " [L;1L,-2L] ").unwrap(),
        "{a: [L;1L,-2L] ,b:2}"
    );
}

#[test]
fn limits_untrusted_nesting_and_reports_byte_offsets() {
    let bad = "{'🌍':1 x:2}";
    let error = SnbtCompound::parse(bad).err().unwrap();
    assert_eq!(error.kind, SnbtErrorKind::ExpectedSeparator);
    assert_eq!(error.offset, bad.find("x:").unwrap());
    let nested = format!("{{a:{}0{}}}", "[".repeat(513), "]".repeat(513));
    assert_eq!(
        SnbtCompound::parse(&nested).err().unwrap().kind,
        SnbtErrorKind::DepthLimit
    );
}
