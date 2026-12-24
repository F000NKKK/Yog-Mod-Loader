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
    assert!(java.contains("Enumerable.Count"), "{java}");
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
