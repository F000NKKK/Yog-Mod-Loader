//! The same authored collection fixture used by the native linker runs on JVM.
mod support;

#[test]
fn list_and_indexed_view_match_native_fixture_on_jvm() {
    let source = include_str!("fixtures/native_collections/Query.ys");
    let Some(result) = support::run(
        &[("Query.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        var values = new dev.yog.script.collections.generic.List<Integer>();
        values.Add(12); values.Add(8);
        boolean ok = java.util.Arrays.equals(t.QueryScript.Query.Build(12), new int[]{13,8});
        ok &= t.QueryScript.Query.Read(dev.yog.script.host.Array.AsList(new int[]{12,8})) == 14;
        ok &= t.QueryScript.Query.ReadList() == 5;
        ok &= t.QueryScript.Query.ReadArray(new int[]{12,8}) == 14;
        ok &= t.QueryScript.Query.Find(values,8) == 1 && t.QueryScript.Query.Find(values,99) == -1;
        ok &= t.QueryScript.Query.Same(values,new int[]{12,8}) && !t.QueryScript.Query.Same(values,new int[]{12,9});
        ok &= t.QueryScript.Query.NonEmpty(values) && !t.QueryScript.Query.NonEmpty(new dev.yog.script.collections.generic.List<Integer>());
        ok &= java.util.Arrays.equals(t.QueryScript.Query.CopyAndAppend(new int[]{12,8}),new int[]{8,8,12});
        var floats = new dev.yog.script.collections.generic.List<Double>();
        floats.Add(Double.NaN); floats.Add(-0.0); floats.Add(0.0);
        ok &= t.QueryScript.Query.FindFloating(floats,Double.longBitsToDouble(0x7ff0000000000001L)) == 0;
        ok &= t.QueryScript.Query.FindFloating(floats,0.0) == 2;
        ok &= t.QueryScript.Query.FromArray(new int[]{1,-1,2,99,4}) == 3;
        ok &= t.QueryScript.Query.FromList(values) == 20;
        ok &= t.QueryScript.Query.CountedArray(new int[]{1,2,3}) == 9;
        ok &= t.QueryScript.Query.CountedList(new dev.yog.script.collections.generic.List<Integer>()) == 0;
        ok &= t.QueryScript.Query.AnyEnumerable(values) && !t.QueryScript.Query.AnyEnumerable(new dev.yog.script.collections.generic.List<Integer>());
        ok &= java.util.Arrays.equals(t.QueryScript.Query.CopyEnumerable(values),new int[]{12,8});
        return ok ? "PASS" : "FAIL";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn signed_i64_arithmetic_and_sequences_match_native_on_jvm() {
    let source = include_str!("fixtures/native_collections/LongNumbers.ys");
    let Some(result) = support::run(
        &[("LongNumbers.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        boolean ok = t.LongNumbersScript.LongNumbers.Literal() == 5_000_000_000L;
        ok &= t.LongNumbersScript.LongNumbers.Calculate(Long.MAX_VALUE, 1L) == Long.MIN_VALUE;
        ok &= t.LongNumbersScript.LongNumbers.Divide(Long.MIN_VALUE, -1L) == Long.MIN_VALUE;
        ok &= t.LongNumbersScript.LongNumbers.Negate(Long.MIN_VALUE) == Long.MIN_VALUE;
        ok &= java.util.Arrays.equals(t.LongNumbersScript.LongNumbers.Values(5_000_000_000L,-7_000_000_000L), new long[]{-7_000_000_000L,5_000_000_000L});
        ok &= java.util.Arrays.equals(t.LongNumbersScript.LongNumbers.Zeroes(3),new long[3]);
        ok &= t.LongNumbersScript.LongNumbers.Same(new long[]{Long.MAX_VALUE},new long[]{Long.MAX_VALUE});
        ok &= !t.LongNumbersScript.LongNumbers.Same(new long[]{Long.MAX_VALUE},new long[]{Long.MIN_VALUE});
        return ok ? "PASS" : "FAIL";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
