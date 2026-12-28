mod support;

#[test]
fn unsigned_literals_and_ordering_preserve_the_full_width() {
    let source = r#"
u32 Max32() => 4294967295u32;
u64 Max64() => 18446744073709551615u64;
u64 High64() => 9223372036854775808u64;
u64 Decimal() => 00017u64;
bool Less(u64 a, u64 b) => a < b;
bool AtMost(u64 a, u64 b) => a <= b;
bool Greater(u64 a, u64 b) => a > b;
bool AtLeast(u64 a, u64 b) => a >= b;
bool Equal(u64 a, u64 b) => a == b;
bool Less32(u32 a, u32 b) => a < b;
"#;
    let out = support::java(source).unwrap();
    for want in [
        "4294967295L",
        "(-1L)",
        "(-9223372036854775808L)",
        "17L",
        "java.lang.Long.compareUnsigned(a, b) < 0",
        "java.lang.Long.compareUnsigned(a, b) <= 0",
        "java.lang.Long.compareUnsigned(a, b) > 0",
        "java.lang.Long.compareUnsigned(a, b) >= 0",
    ] {
        assert!(out.contains(want), "missing {want}:\n{out}");
    }
}

#[test]
fn out_of_range_unsigned_literals_fail_before_java_emission() {
    for source in [
        "u32 Bad() => 4294967296u32;",
        "u64 Bad() => 18446744073709551616u64;",
    ] {
        let checked = yog_script_analyze::check("Bad.ys", source);
        assert!(
            yog_script_java::compile("Bad.ys", source, &checked, "p").is_err(),
            "{source}"
        );
    }
}
