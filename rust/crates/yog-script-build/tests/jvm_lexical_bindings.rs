mod support;

const SOURCE: &str = include_str!("fixtures/LexicalBindings.ys");

#[test]
fn same_spelling_keeps_exact_declaration_and_capture_identity() {
    let Some(result) = support::run(
        &[
            ("LexicalBindings.ys", SOURCE),
            (
                "ScopeOwnershipProbe.ys",
                include_str!("fixtures/ScopeOwnershipProbe.ys"),
            ),
        ],
        r#"((java.util.function.Supplier<String>) () -> {
            var value = new dev.yog.script.Ref<Integer>(40);
            if (t.LexicalBindingsScript.LexicalBindings.Captures(new int[]{1,-2,3}) != 42) return "captures";
            if (t.LexicalBindingsScript.LexicalBindings.RefShadow(value) != 41 || value.value != 41) return "ref shadow";
            if (t.LexicalBindingsScript.LexicalBindings.NestedCapture() != 34) return "nested capture";
            if (!t.LexicalBindingsScript.LexicalBindings.Siblings().equals("7text")) return "sibling capture";
            if (t.LexicalBindingsScript.LexicalBindings.Tuples() != 18) return "tuples";
            if (!t.LexicalBindingsScript.LexicalBindings.Quoted()) return "quoted parameter";
            if (t.LexicalBindingsScript.LexicalBindings.AsyncLambda() != 15) return "async lambda";
            if (t.LexicalBindingsScript.LexicalBindings.AcrossAwait(new int[]{1,-2,3}).Result() != 32) return "machine";
            var outer = new java.util.concurrent.atomic.AtomicInteger();
            var inner = new java.util.concurrent.atomic.AtomicInteger();
            var received = new java.util.ArrayList<dev.yog.script.IDisposable>();
            t.LexicalBindingsScript.LexicalBindings.DisposeShadow(true,outer::incrementAndGet,inner::incrementAndGet,received::add);
            if(outer.get()!=1||inner.get()!=0||received.size()!=1)return "shadow transfer";
            received.remove(0).Dispose();
            t.LexicalBindingsScript.LexicalBindings.DisposeShadow(false,outer::incrementAndGet,inner::incrementAndGet,received::add);
            if(outer.get()!=2||inner.get()!=2||!received.isEmpty())return "shadow disposal";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
