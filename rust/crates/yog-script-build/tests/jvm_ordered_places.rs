mod support;

#[test]
fn hoisted_arguments_respect_receivers_and_optional_access() {
    let source = r#"
public class Box(i32 value) {
    public i32 Value = value;
    public readonly i32 Plus(i32 n) => Value * 100 + n;
    public void Add(i32 n) { Value += n; }
}
public static class Probe {
    public static i32 Calls = 0;
    private static i32 Step() { Calls += 1; return Calls; }
    private static Box Make() => new Box(Step());
    public static i32 Receive() => Make().Plus(Step() switch { let n => n });
    public static i32? Direct(Box? box) => box?.Plus(0);
    public static i32 Safe(Box? box) => box?.Plus(Step() switch { let n => n }) ?? -1;
    public static void SafeVoid(Box? box) { box?.Add(Step() switch { let n => n }); }
    public static i32 Binary() => Step() * 100 + (Step() switch { let n => n });
    public static i32 SafeIndex(i32[]? values) => values?[Step() switch { let n => n - n }] ?? -1;
}
"#;
    let Some(result) = support::run(
        &[("Probe.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
            var b = new t.ProbeScript.Box(7);
            if (t.ProbeScript.Probe.Direct(null) != null || t.ProbeScript.Probe.Direct(b) != 700) return "nullable type";
            if (t.ProbeScript.Probe.Receive() != 102) return "receiver order";
            if (t.ProbeScript.Probe.Safe(null) != -1 || t.ProbeScript.Probe.Calls != 2) return "null safe argument";
            t.ProbeScript.Probe.SafeVoid(null);
            if (t.ProbeScript.Probe.Calls != 2) return "null safe void argument";
            if (t.ProbeScript.Probe.Safe(b) != 703) return "safe result";
            t.ProbeScript.Probe.SafeVoid(b);
            if (b.Value != 11) return "safe void";
            if (t.ProbeScript.Probe.Binary() != 506 || t.ProbeScript.Probe.Calls != 6) return "binary order";
            if (t.ProbeScript.Probe.SafeIndex(null) != -1 || t.ProbeScript.Probe.Calls != 6) return "null safe index";
            if (t.ProbeScript.Probe.SafeIndex(new int[]{33}) != 33 || t.ProbeScript.Probe.Calls != 7) return "safe index";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
