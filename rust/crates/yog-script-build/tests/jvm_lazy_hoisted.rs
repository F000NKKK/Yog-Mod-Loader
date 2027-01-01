mod support;

#[test]
fn branch_plans_keep_hoisted_work_lazy_and_ordered() {
    let source = r#"
public sealed class Probe {
    private i32 _calls = 0;
    public i32 Calls() => _calls;
    private i32 Step() { _calls += 1; return _calls; }
    public i32 Coalesce(i32? first) => first ?? (Step() switch { let n => n });
    public i32 Choose(bool first) => first ? (Step() switch { let n => n }) : (Step() switch { let n => n + 10 });
    public bool And(bool first) => first && (Step() switch { let n => n > 0 });
    public bool Or(bool first) => first || (Step() switch { let n => n > 0 });
    private i32 Combine(i32 a, i32 b, i32 c) => 10000*a + 100*b + c;
    public i32 Ordered(i32? first) => Combine(Step(), Coalesce(first), Step());
    public i32 Hoisted(i32? first) => Combine(Step(), first ?? (Step() switch { let n => n }), Step());
}
"#;
    let Some(result) = support::run(
        &[("Probe.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
            var p = new t.ProbeScript.Probe();
            if (p.Coalesce(9) != 9 || p.Calls() != 0) return "coalesce evaluated fallback";
            if (p.Coalesce(null) != 1 || p.Calls() != 1) return "coalesce omitted fallback";
            if (p.Choose(true) != 2 || p.Calls() != 2) return "conditional true";
            if (p.Choose(false) != 13 || p.Calls() != 3) return "conditional false";
            if (p.And(false) || !p.Or(true) || p.Calls() != 3) return "boolean skipped branch";
            if (!p.And(true) || !p.Or(false) || p.Calls() != 5) return "boolean selected branch";
            var q = new t.ProbeScript.Probe();
            if (q.Hoisted(9) != 10902 || q.Calls() != 2) return "present argument order";
            if (q.Hoisted(null) != 30405 || q.Calls() != 5) return "absent argument order";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
