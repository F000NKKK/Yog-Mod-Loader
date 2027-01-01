mod support;

#[test]
fn generic_nullable_coalescing_evaluates_only_the_selected_operand() {
    let source = r#"
public sealed class Coalesce {
    private i32 _calls = 0;
    public i32 Calls() => _calls;
    public T? Fallback<T>(T? value) { _calls += 1; return value; }
    public T? Pick<T>(T? first, T? second) => Fallback(first) ?? Fallback(second);
    private i32 Step() { _calls += 1; return _calls; }
    private i32 Combine<T>(i32 before, T? middle, i32 after) => before * 100 + after;
    public i32 Order<T>(T? first, T? second) => Combine(Step(), Fallback(first) ?? Fallback(second), Step());
    public List<i32>? PickList(List<i32>? first, List<i32>? second) => Fallback(move first) ?? Fallback(move second);
}
"#;
    let Some(result) = support::run(
        &[("Coalesce.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
            var m = new t.CoalesceScript.Coalesce();
            var type = dev.yog.script.Type.Of(dev.yog.script.host.String.class);
            if (!"a".equals(m.Pick(type, "a", "b")) || m.Calls() != 1) return "present";
            if (!"b".equals(m.Pick(type, null, "b")) || m.Calls() != 3) return "absent";
            if (m.Pick(type, null, null) != null || m.Calls() != 5) return "null";
            if (m.PickList(null, null) != null || m.Calls() != 7) return "list null";
            var list = new dev.yog.script.collections.generic.List<Integer>();
            if (m.PickList(list, null) != list || m.Calls() != 8) return "list identity";
            var order = new t.CoalesceScript.Coalesce();
            if (order.Order(type, "a", "b") != 103 || order.Calls() != 3) return "present order";
            if (order.Order(type, null, null) != 407 || order.Calls() != 7) return "absent order";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
