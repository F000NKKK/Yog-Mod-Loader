//! Compiled projected primitive array queries retain the generic library's result.
mod support;

#[test]
fn array_linq_terminals_match_general_sequences_on_the_jvm() {
    let source = r#"
using System.Linq;
public static class Queries {
    public static bool Equal(in i32[] left, in i32[] right) => left.SequenceEqual(in right);
    public static bool EqualFloating(in f64[] left, in f64[] right) => left.SequenceEqual(in right);
    public static bool GenericEqual(in IEnumerable<i32> left, in IEnumerable<i32> right) => left.SequenceEqual(in right);
    public static bool GenericFloating(in IEnumerable<f64> left, in IEnumerable<f64> right) => left.SequenceEqual(in right);
    public static i32 Count(in i32[] values) => values.Count();
    public static i64 LongCount(in i32[] values) => values.LongCount();
    public static bool Any(in i32[] values) => values.Any();
    public static i32[] Copy(in i32[] values) => values.ToArray();
    public static i32 Filter(in i32[] values) => values.Count(x => x > 2);
}
"#;
    let Some(result) = support::run(
        &[("Queries.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        var one = new int[] {1, 2, 3, 4};
        var b = new int[] {1, 2, 3, 4};
        var c = new int[] {1, 2, 4, 4};
        var empty = new int[0];
        var q = new double[] {Double.NaN, -0.0, Double.POSITIVE_INFINITY};
        var r = new double[] {Double.longBitsToDouble(0x7ff0000000000001L), -0.0, Double.POSITIVE_INFINITY};
        var s = new double[] {Double.NaN, +0.0, Double.POSITIVE_INFINITY};
        boolean ok = true;
        for (int[] x : new int[][] {one, b, c, empty}) {
            for (int[] y : new int[][] {one, b, c, empty}) {
                ok &= t.QueriesScript.Queries.Equal(x, y) == t.QueriesScript.Queries.GenericEqual(dev.yog.script.host.Array.AsList(x), dev.yog.script.host.Array.AsList(y));
            }
            int[] copy = t.QueriesScript.Queries.Copy(x);
            ok &= copy != x && java.util.Arrays.equals(copy, x);
            if (copy.length > 0) { copy[0] ^= 1; ok &= copy[0] != x[0]; }
            ok &= t.QueriesScript.Queries.Count(x) == x.length;
            ok &= t.QueriesScript.Queries.LongCount(x) == x.length;
            ok &= t.QueriesScript.Queries.Any(x) == (x.length != 0);
        }
        for (double[] x : new double[][] {q,r,s,new double[0]}) {
            for (double[] y : new double[][] {q,r,s,new double[0]}) {
                ok &= t.QueriesScript.Queries.EqualFloating(x, y) == t.QueriesScript.Queries.GenericFloating(dev.yog.script.host.Array.AsList(x), dev.yog.script.host.Array.AsList(y));
            }
        }
        ok &= t.QueriesScript.Queries.Filter(one) == 2;
        try { t.QueriesScript.Queries.Equal(null, null); ok = false; } catch (NullPointerException expected) { }
        return ok ? "PASS" : "FAIL";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
