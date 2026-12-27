mod support;

#[test]
fn primitive_array_terminals_are_lowered_without_interface_views() {
    let source = r#"
using System.Linq;
public static class Queries {
    public static bool Equal(in i32[] left, in i32[] right) => left.SequenceEqual(in right);
    public static i32 Count(in i32[] values) => values.Count();
    public static i64 LongCount(in i32[] values) => values.LongCount();
    public static bool Any(in i32[] values) => values.Any();
    public static i32[] Copy(in i32[] values) => values.ToArray();
    public static i32 Filter(in i32[] values) => values.Count(x => x > 2);
}
"#;
    let java = support::java(source).unwrap();
    assert!(java.contains("java.util.Arrays.equals(java.util.Objects.requireNonNull(left), java.util.Objects.requireNonNull(right))"), "{java}");
    assert!(java.contains("(values).length"), "{java}");
    assert!(java.contains("return (values).clone();"), "{java}");
    assert!(
        java.contains("java.util.Arrays.stream(values).filter"),
        "{java}"
    );
    assert!(!java.contains("Enumerable.Count"), "{java}");
}

#[test]
fn non_array_sequences_keep_the_general_path() {
    let source = r#"
using System.Linq;
public static class Queries {
    public static bool Equal(in IEnumerable<i32> left, in IEnumerable<i32> right) => left.SequenceEqual(in right);
    public static i32 Count(in IEnumerable<i32> values) => values.Count();
}
"#;
    let java = support::java(source).unwrap();
    assert!(java.contains("Enumerable.SequenceEqual"), "{java}");
    assert!(java.contains("Enumerable.Count"), "{java}");
    assert!(!java.contains("java.util.Arrays.equals"), "{java}");
}

#[test]
fn a_user_extension_named_enumerable_is_not_an_intrinsic() {
    let source = r#"
public static class Enumerable {
    public static i32 Count<T>(this in T[] values) => 77;
}
public static class Queries {
    public static i32 Count(in i32[] values) => values.Count();
}
"#;
    let java = support::java(source).unwrap();
    assert!(java.contains("Enumerable.Count(values)"), "{java}");
    assert!(!java.contains("(values).length"), "{java}");
}

#[test]
fn primitive_pipelines_specialize_only_total_callbacks_and_supported_jvm_stream_types() {
    let source = r#"
using System.Linq;
public sealed class Query {
    public readonly i32[] Copy(in i32[] a, i32 minimum) => a.Where(x => x > minimum).Select(x => x * 3).ToArray();
    public readonly i64[] Widen(in i32[] a) => a.Select(x => 5000000000).ToArray();
    public readonly i32 Risk(in i32[] a, i32 divisor) => a.Select(x => x / divisor).Count();
    public readonly f32[] Float(in f32[] a) => a.Select(x => x * 2.0f32).ToArray();
    public readonly bool[] Bool(in i32[] a) => a.Select(x => x > 0).ToArray();
    public readonly i64 Mixed(in i64[] a, i32 minimum, i32 delta) => a.Where(x => x > minimum).Select(x => x + delta).Where(x => x >= 0).LongCount();
    public readonly i64[] MixedCopy(in i32[] a, i64 offset) => a.Select(x => x + offset).ToArray();
    public readonly i64 MixedRisk(in i64[] a, i32 divisor) => a.Select(x => x / divisor).LongCount();
}
"#;
    let java = support::java(source).unwrap();
    assert!(java.contains("java.util.Arrays.stream(a).filter"), "{java}");
    assert_eq!(java.matches(".mapToLong(").count(), 2, "{java}");
    assert!(
        java.contains("Enumerable.LongCount(dev.yog.script.linq.Enumerable.Select("),
        "{java}"
    );
    assert!(
        java.contains("Enumerable.Select") && java.contains("Enumerable.Count"),
        "{java}"
    );
    assert_eq!(
        java.matches("java.util.Arrays.stream(a)").count(),
        4,
        "{java}"
    );
}

#[test]
fn primitive_terminals_use_checked_ordered_reductions_and_generic_fallback() {
    let source = r#"
using System.Linq;
public sealed class Query {
    public readonly bool All(in i32[] a) => a.Where(x => x > 0).All(x => x < 3);
    public readonly i32 First(in i32[] a) => a.First(x => x > 0);
    public readonly i32 Sum(in i32[] a) => a.Sum(x => x % 17);
    public readonly i64 Wide(in i32[] a) => a.Select(x => 5000000000).Sum();
    public readonly f64 Double(in f64[] a) => a.Sum();
    public readonly f32 Float(in f32[] a) => a.Sum();
    public readonly i32 Risk(in i32[] a, i32 divisor) => a.Sum(x => x / divisor);
}
"#;
    let java = support::java(source).unwrap();
    assert!(java.contains(".allMatch("), "{java}");
    assert!(java.contains(".findFirst().orElseThrow("), "{java}");
    assert!(
        java.contains(".reduce(0, java.lang.Math::addExact)"),
        "{java}"
    );
    assert!(
        java.contains(".reduce(0L, java.lang.Math::addExact)"),
        "{java}"
    );
    assert!(
        java.contains(".reduce(0.0d, java.lang.Double::sum)"),
        "{java}"
    );
    assert!(java.contains("Enumerable.Sum$2("), "{java}");
    assert_eq!(
        java.matches("java.util.Arrays.stream(a)").count(),
        5,
        "{java}"
    );
}

#[test]
fn primitive_windows_preserve_the_general_path_for_unproven_counts_and_callbacks() {
    let source = r#"
using System.Linq;
public sealed class Query {
    public readonly i32[] Copy(in i32[] a, i32 skip, i32 take) =>
        a.Skip(skip).Take(take).ToArray();
    public readonly i32 Sum(in i32[] a) =>
        a.TakeWhile(x => x != 0).SkipWhile(x => x > 0).Sum();
    public readonly i32 Risk(in i32[] a, i32 divisor) => a.Take(1 / divisor).Count();
    public readonly i32 Indexed(in i32[] a) => a.Skip(a[0]).Count();
    public readonly f32[] Float(in f32[] a) => a.Take(2).ToArray();
    public readonly bool[] Bool(in bool[] a, i32 skip, i32 take) =>
        a.Skip(skip).Take(take).ToArray();
    public readonly f64[] Double(in f64[] a, i32 skip, i32 take) =>
        a.Skip(skip).Take(take).ToArray();
    public readonly i64[] Long(in i64[] a, i32 skip, i32 take) =>
        a.Skip(skip).Take(take).ToArray();
}
"#;
    let java = support::java(source).unwrap();
    assert_eq!(
        java.matches("java.util.Arrays.copyOfRange(a,").count(),
        5,
        "{java}"
    );
    assert!(java.contains(".takeWhile(") && java.contains(".dropWhile("));
    assert!(java.contains("Enumerable.Take(") && java.contains("Enumerable.Skip("));
    assert_eq!(
        java.matches("java.util.Arrays.stream(a)").count(),
        1,
        "{java}"
    );
}

#[test]
fn window_cardinality_is_constant_time_for_every_supported_primitive_array() {
    let source = r#"
using System.Linq;
public sealed class Query {
    public readonly i32 Count(in i32[] a, i32 skip, i32 take) =>
        a.Skip(skip).Take(take).Count();
    public readonly i64 Wide(in f32[] a, i32 take) => a.Take(take).LongCount();
    public readonly bool Any(in bool[] a, i32 skip) => a.Skip(skip).Any();
}
"#;
    let java = support::java(source).unwrap();
    assert!(java.contains("java.lang.Math.min(java.lang.Math.max(0, (a).length - java.lang.Math.max(0, skip)), java.lang.Math.max(0, take))"), "{java}");
    assert!(java.contains("((long) java.lang.Math.min((a).length"));
    assert!(java.contains("java.lang.Math.max(0, (a).length - java.lang.Math.max(0, skip)) != 0"));
    assert!(!java.contains("java.util.Arrays.stream("));
    assert!(!java.contains("Enumerable.Take(") && !java.contains("Enumerable.Skip("));
}

#[test]
fn suffix_windows_and_reversal_specialize_only_contiguous_prefixes() {
    let source = r#"
using System.Linq;
public sealed class Query {
    public readonly i32 Count(in i32[] a, i32 skip, i32 take) =>
        a.SkipLast(skip).Reverse().TakeLast(take).Count();
    public readonly f32[] Copy(in f32[] a, i32 take) => a.TakeLast(take).ToArray();
    public readonly i64 Sum(in i64[] a, i32 take) => a.TakeLast(take).Reverse().Sum();
    public readonly bool[] Reverse(in bool[] a) => a.Reverse().ToArray();
    public readonly i32 Risk(in i32[] a) => a.Where(x => x > 0).TakeLast(2).Count();
    public readonly i32 Indexed(in i32[] a) => a.SkipLast(a[0]).Count();
    public readonly bool Any(in bool[] a, i32 skip) => a.Reverse().SkipLast(skip).Any();
}
"#;
    let java = support::java(source).unwrap();
    assert!(java.contains("java.util.Arrays.copyOfRange(a,"), "{java}");
    assert!(
        java.contains("dev.yog.script.host.Array.reverseStream(a,"),
        "{java}"
    );
    assert!(java.contains("Enumerable.TakeLast(") && java.contains("Enumerable.SkipLast("));
    assert!(!java.contains("Enumerable.Reverse("), "{java}");
    assert_eq!(java.matches("reverseStream(").count(), 1);
}

#[test]
fn primitive_extrema_use_natural_order_and_average_uses_checked_exact_bound() {
    let source = r#"
using System.Linq;
public sealed class Query {
    public readonly i32 Min(in i32[] a) => a.Where(x => x > 0).Min();
    public readonly i64 Max(in i64[] a) => a.Max();
    public readonly f64 MinDouble(in f64[] a) => a.Min();
    public readonly f64 MaxDouble(in f64[] a) => a.Reverse().Max();
    public readonly f32 MinFloat(in f32[] a) => a.Min();
    public readonly bool MaxBool(in bool[] a) => a.Max();
    public readonly f64 Average(in i32[] a) => a.Average(x => x % 17);
    public readonly f64 AverageLong(in i64[] a) => a.Average();
    public readonly f64 AverageRisk(in i32[] a, i32 divisor) => a.Average(x => x / divisor);
}
"#;
    let java = support::java(source).unwrap();
    assert!(
        java.contains(".min().orElseThrow(") && java.contains(".max().orElseThrow("),
        "{java}"
    );
    assert!(java.contains("Double.compare($ysLinqLeft,$ysLinqRight) <= 0"));
    assert!(java.contains("Double.compare($ysLinqLeft,$ysLinqRight) >= 0"));
    assert!(java.contains("length <= 4194304") && java.contains(".asDoubleStream().average()"));
    assert!(java.contains("Enumerable.Min(") && java.contains("Enumerable.Max("));
    assert!(java.contains("Enumerable.Average("));
}

#[test]
fn first_and_last_of_contiguous_arrays_use_direct_index_with_empty_guard() {
    let source = r#"
using System.Linq;
public sealed class Query {
    public readonly bool First(in bool[] a, i32 skip) => a.Skip(skip).First();
    public readonly f32 Last(in f32[] a, i32 take) => a.Take(take).Last();
    public readonly i64 Reversed(in i64[] a) => a.Reverse().Last();
    public readonly i32 Filter(in i32[] a) => a.Last(x => x > 0);
    public readonly i32 Risk(in i32[] a, i32 divisor) => a.Last(x => x / divisor > 0);
}
"#;
    let java = support::java(source).unwrap();
    assert_eq!(
        java.matches("java.util.OptionalInt.empty().orElseThrow")
            .count(),
        3,
        "{java}"
    );
    assert!(java.contains(".reduce(($ysLinqLeft,$ysLinqRight) -> $ysLinqRight)"));
    assert!(java.contains("Enumerable.Last("));
    assert_eq!(
        java.matches("java.util.Arrays.stream(a)").count(),
        1,
        "{java}"
    );
}

#[test]
fn single_checks_cardinality_without_boxing_only_for_proven_pipelines() {
    let source = r#"
using System.Linq;
public sealed class Query {
    public readonly bool Direct(in bool[] a) => a.Single();
    public readonly f32 Window(in f32[] a, i32 take) => a.TakeLast(take).Reverse().Single();
    public readonly i32 Filter(in i32[] a) => a.Single(x => x > 0);
    public readonly i32 Risk(in i32[] a, i32 divisor) => a.Single(x => x / divisor > 0);
}
"#;
    let java = support::java(source).unwrap();
    assert_eq!(
        java.matches("java.util.OptionalInt.empty().orElseThrow")
            .count(),
        4,
        "{java}"
    );
    assert_eq!(
        java.matches("java.util.Arrays.stream(a)").count(),
        1,
        "{java}"
    );
    assert!(java.contains(
        ".reduce(($ysLinqLeft,$ysLinqRight) -> { throw new java.lang.IllegalStateException("
    ));
    assert!(java.contains("Enumerable.Single("), "{java}");
}

#[test]
fn element_at_direct_and_fused_only_for_total_indices_and_callbacks() {
    let source = r#"
using System.Linq;
public sealed class Query {
    public readonly bool Direct(in bool[] a, i32 index) => a.ElementAt(index);
    public readonly f32 Window(in f32[] a, i32 take, i32 index) => a.TakeLast(take).Reverse().ElementAt(index);
    public readonly i32 Filter(in i32[] a, i32 index) => a.Where(x => x > 0).ElementAt(index);
    public readonly i32 Risk(in i32[] a, i32 divisor, i32 index) => a.Where(x => x / divisor > 0).ElementAt(index);
    public readonly i32 RiskIndex(in i32[] a, i32 divisor) => a.ElementAt(10 / divisor);
    public readonly i32? Default(in i32[] a, i32 index) => a.ElementAtOrDefault(index);
    public readonly i32? DefaultFilter(in i32[] a, i32 index) => a.Where(x => x > 0).ElementAtOrDefault(index);
    public readonly i32? RiskDefault(in i32[] a, i32 divisor, i32 index) => a.Where(x => x / divisor > 0).ElementAtOrDefault(index);
    public readonly i32? RiskDefaultIndex(in i32[] a, i32 divisor) => a.ElementAtOrDefault(10 / divisor);
}
"#;
    let java = support::java(source).unwrap();
    assert_eq!(
        java.matches("Array.checkedWindowIndex(").count(),
        3,
        "{java}"
    );
    assert!(
        java.contains(".skip(dev.yog.script.host.Array.checkedWindowIndex"),
        "{java}"
    );
    assert_eq!(java.matches("Enumerable.ElementAt(").count(), 2, "{java}");
    assert!(java.contains("Array.windowElementOrDefault("), "{java}");
    assert!(java.contains(".boxed().findFirst().orElse(null)"), "{java}");
    assert_eq!(
        java.matches("Enumerable.ElementAtOrDefault(").count(),
        2,
        "{java}"
    );
}

#[test]
fn nullable_element_terminals_only_lower_checked_callbacks_and_windows() {
    let source = r#"
using System.Linq;
public sealed class Query {
    public readonly bool? Direct(in bool[] a) => a.FirstOrDefault();
    public readonly f32? Window(in f32[] a, i32 take) => a.TakeLast(take).Reverse().LastOrDefault();
    public readonly i32? Single(in i32[] a) => a.SingleOrDefault();
    public readonly i32? FirstFilter(in i32[] a) => a.FirstOrDefault(x => x > 0);
    public readonly i32? LastFilter(in i32[] a) => a.LastOrDefault(x => x > 0);
    public readonly i32? SingleFilter(in i32[] a) => a.SingleOrDefault(x => x > 0);
    public readonly i32? RiskFirst(in i32[] a, i32 divisor) => a.FirstOrDefault(x => x / divisor > 0);
    public readonly i32? RiskLast(in i32[] a, i32 divisor) => a.LastOrDefault(x => x / divisor > 0);
    public readonly i32? RiskSingle(in i32[] a, i32 divisor) => a.SingleOrDefault(x => x / divisor > 0);
    public readonly bool? BoolFilter(in bool[] a) => a.FirstOrDefault(x => x);
}
"#;
    let java = support::java(source).unwrap();
    assert_eq!(
        java.matches("Array.windowElementOrDefault(").count(),
        3,
        "{java}"
    );
    assert!(java.contains("Array.singleWindowIndexOrMissing("), "{java}");
    assert_eq!(java.matches("Array.optionalValue(").count(), 3, "{java}");
    assert_eq!(
        java.matches("Enumerable.FirstOrDefault(").count(),
        2,
        "{java}"
    );
    assert_eq!(
        java.matches("Enumerable.LastOrDefault(").count(),
        1,
        "{java}"
    );
    assert_eq!(
        java.matches("Enumerable.SingleOrDefault(").count(),
        1,
        "{java}"
    );
}

#[test]
fn contains_uses_checked_windows_and_streams_only_for_total_queries() {
    let source = r#"
using System.Linq;
public sealed class Query {
    public readonly bool Direct(in bool[] a, bool needle) => a.Contains(needle);
    public readonly bool Window(in f32[] a, i32 take, f32 needle) => a.TakeLast(take).Reverse().Contains(needle);
    public readonly bool Filter(in i32[] a, i32 needle) => a.Where(x => x > 0).Contains(needle);
    public readonly bool FloatFilter(in f32[] a, f32 needle) => a.Where(x => true).Contains(needle);
    public readonly bool Risk(in i32[] a, i32 divisor, i32 needle) => a.Where(x => x / divisor > 0).Contains(needle);
    public readonly bool RiskNeedle(in i32[] a, i32 divisor) => a.Contains(10 / divisor);
}
"#;
    let java = support::java(source).unwrap();
    assert_eq!(java.matches("Array.windowContains(").count(), 2, "{java}");
    assert_eq!(java.matches("Array.streamContains(").count(), 1, "{java}");
    assert_eq!(java.matches("Enumerable.Contains(").count(), 3, "{java}");
}

#[test]
fn byte_extrema_use_unsigned_primitive_ranges_without_copying_or_reversing() {
    let source = r#"
using System.Linq;
public sealed class Query {
    public readonly u8 Direct(in u8[] a) => a.Min();
    public readonly u8 Window(in u8[] a, i32 skip, i32 take) =>
        a.Skip(skip).Reverse().Take(take).Max();
    public readonly u8 List(in List<u8> a) => a.Min();
    public readonly u8 Filter(in u8[] a) => a.Where(x => true).Max();
}
"#;
    let java = support::java(source).unwrap();
    assert_eq!(
        java.matches("java.util.Arrays.stream(").count(),
        2,
        "{java}"
    );
    assert!(!java.contains("Array.reverseStream("), "{java}");
    assert!(!java.contains("copyOfRange("), "{java}");
    assert_eq!(java.matches("Enumerable.Min(").count(), 1, "{java}");
    assert_eq!(java.matches("Enumerable.Max(").count(), 1, "{java}");
}
