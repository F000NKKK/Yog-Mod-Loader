//! A value struct owns its nested value fields but shares reference fields.
mod support;

#[test]
fn nested_value_copy_preserves_reference_identity() {
    let source = r#"
public struct Position(i32 x) { public i32 X = x; }
public readonly class Shared(i32 x) { public i32 X { get; } = x; }
public struct Container(Position position, Shared sharedState) {
    public Position Pos = position;
    public Shared State = sharedState;
}
mod Example {
    public static i32 Run() {
        let first = new Container(new Position(3), new Shared(5));
        let mut second = first;
        second.Pos.X = 9;
        if (first.State != second.State) { return -1; }
        return first.Pos.X * 100 + second.Pos.X * 10 + first.State.X;
    }
}
"#;
    let Some(result) = support::run(&[("Example.ys", source)], "t.ExampleScript.Example.Run()")
    else {
        return;
    };
    assert_eq!(result, "395");
}

#[test]
fn nested_auto_property_and_nullable_storage_are_independent() {
    let source = r#"
public struct Position(i32 x) { public i32 X = x; }
public struct Frame(Position p) {
    public Position Pos { get; set; } = p;
    public Position? Optional = null;
}
public struct Outer(Frame f) { public Frame Value = f; }
mod Example {
    public static i32 Run() {
        let first = new Outer(new Frame(new Position(3)));
        let mut second = first;
        second.Value.Pos.X = 9;
        if (second.Value.Optional != null) { return -1; }
        return first.Value.Pos.X * 10 + second.Value.Pos.X;
    }
}
"#;
    let Some(result) = support::run(&[("Example.ys", source)], "t.ExampleScript.Example.Run()")
    else {
        return;
    };
    assert_eq!(result, "39");
}

#[test]
fn captured_constructor_value_is_not_shared() {
    let source = r#"
public struct Position(i32 x) { public i32 X = x; }
public struct Captured(Position position) {
    public readonly i32 Read() => position.X;
    public void Change(i32 x) { position.X = x; }
}
mod Example {
    public static i32 Run() {
        let first = new Captured(new Position(3));
        let mut second = first;
        second.Change(9);
        return first.Read() * 10 + second.Read();
    }
}
"#;
    let Some(result) = support::run(&[("Example.ys", source)], "t.ExampleScript.Example.Run()")
    else {
        return;
    };
    assert_eq!(result, "39");
}
