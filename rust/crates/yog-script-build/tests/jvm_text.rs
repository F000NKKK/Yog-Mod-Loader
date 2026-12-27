//! Text resolution follows native Minecraft formatting and preserves components.
mod support;

#[test]
fn actual_ys_plain_resolution_never_requires_the_game() {
    let source = r#"
string Run() => Text.Plain("literal %s").With(4).Resolve();
"#;
    let Some(result) = support::run(&[("Probe.ys", source)], "t.ProbeScript.Run()") else {
        return;
    };
    assert_eq!(result, "literal %s");
}

#[test]
fn minecraft_placeholders_and_nested_text_resolve_with_one_live_language() {
    let source = r#"
Text Nested() => Text.Of("outer").With(Text.Of("inner").With(42), "tail");
Text Full(string key, string a, string b) => Text.Of(key).With(a, b);
"#;
    let Some(result) = support::run(
        &[("Probe.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
            try {
                var method = dev.yog.script.yog.Text.class.getDeclaredMethod("resolve", java.util.function.Function.class);
                method.setAccessible(true);
                var language = new java.util.HashMap<String,String>();
                java.util.function.Function<String,String> translate = language::get;
                language.put("outer", "%2$s / %1$s");
                language.put("inner", "%d items");
                var nested = t.ProbeScript.Nested();
                if(!method.invoke(nested,translate).equals("tail / 42 items")) return "nested";
                language.put("inner", "%d предмета");
                if(!method.invoke(nested,translate).equals("tail / 42 предмета")) return "language was cached";
                String[][] cases = {
                    {"%s of %s mods", "a of b mods"},
                    {"%2$s, %1$s", "b, a"},
                    {"%2$s/%s/%d", "b/a/b"},
                    {"100%% by %s", "100% by a"},
                    {"%d items", "a items"},
                    {"missing %s %s and %s %3$s", "missing a b and %s %3$s"},
                    {"50% off %x", "50% off %x"},
                    {"trailing %", "trailing %"},
                    {"Привет, %s!", "Привет, a!"},
                    {"%0002$s %0$s %18446744073709551616$s", "b %0$s %18446744073709551616$s"},
                    {"%02$d%%%1$s", "b%a"}
                };
                for (String[] c : cases) {
                    language.put("pattern", c[0]);
                    var text = t.ProbeScript.Full("pattern","a","b");
                    var actual = method.invoke(text,translate);
                    if(!actual.equals(c[1])) return c[0] + " -> " + actual;
                }
                var fallback = t.ProbeScript.Full("missing %s","a","b");
                return method.invoke(fallback,translate).equals("missing a") ? "PASS" : "missing key";
            } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
