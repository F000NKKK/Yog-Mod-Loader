mod support;

#[test]
fn erased_generic_task_arrays_bridge_without_changing_reifiable_arrays() {
    let source = r#"
using System.Collections.Generic;
using System.Threading.Tasks;
public static class Probe {
    public static Task<i32[]> Scalar(Task<i32> input) => Task.WhenAll(input);
    public static Task<string[]> Text(Task<string> input) => Task.WhenAll(input);
    public static Task<Shared<i64>[]> SharedValues(Task<Shared<i64>> input) => Task.WhenAll(input);
    public static Task<List<Shared<i64>>[]> Nested(Task<List<Shared<i64>>> input) => Task.WhenAll(input);
}
"#;
    let generated = support::java(source).unwrap();
    let calls: Vec<_> = generated
        .lines()
        .filter(|line| line.contains("Generics.arrayTask("))
        .collect();
    assert_eq!(calls.len(), 4, "{generated}");
    for line in &calls[..2] {
        assert!(
            !line.contains("(Object) dev.yog.script.Generics.arrayTask"),
            "{line}"
        );
    }
    for line in &calls[2..] {
        assert!(
            line.contains("(Object) dev.yog.script.Generics.arrayTask"),
            "{line}"
        );
    }
    assert!(calls[0].contains("int[].class"), "{generated}");
    assert!(calls[1].contains("String[].class"), "{generated}");
    assert!(
        calls[2].contains("dev.yog.script.Shared[].class"),
        "{generated}"
    );
    assert!(
        calls[3].contains("dev.yog.script.collections.generic.List[].class"),
        "{generated}"
    );
}
