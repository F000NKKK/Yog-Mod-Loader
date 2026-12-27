//! An ID-keyed item tooltip uses the same optional Shown model as Rust.
mod support;

#[test]
fn actual_ys_provider_converts_to_the_existing_typed_tooltip_frame() {
    let source = r#"
ItemText? Describe(string snbt) {
    if (snbt == "") return null;
    if (snbt == "default") return new ItemText(null, new string[] {"first"});
    return new ItemText(snbt, new string[] {"§7detail", "ports"});
}
bool Register() => ItemObject.RegisterText("test:blueprint", Describe);
"#;
    let Some(result) = support::run(
        &[("Tooltip.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
            try {
                var method = dev.yog.script.yog.ItemObject.class.getDeclaredMethod("shown", dev.yog.script.yog.ItemText.class);
                method.setAccessible(true);
                if (method.invoke(null, t.TooltipScript.Describe("")) != null) return "default";
                var shown = (dev.yog.bus.YogTypes.Shown) method.invoke(null, t.TooltipScript.Describe("blueprint"));
                if (!shown.name().equals("blueprint") || !shown.lines().equals(java.util.List.of("§7detail","ports"))) return "fields";
                var named = dev.yog.bus.YogTypes.Shown.fromFrame(shown.toFrame());
                if (!named.equals(shown)) return "frame";
                var unnamed = (dev.yog.bus.YogTypes.Shown) method.invoke(null, t.TooltipScript.Describe("default"));
                if (unnamed.name() != null || !unnamed.lines().equals(java.util.List.of("first"))) return "keep name";
                if (!dev.yog.bus.YogTypes.Shown.fromFrame(unnamed.toFrame()).equals(unnamed)) return "optional frame";
                return "PASS";
            } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
