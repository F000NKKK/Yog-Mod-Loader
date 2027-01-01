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

#[test]
fn indexed_and_selected_struct_values_are_independent() {
    let source = r#"
public struct Position(i32 x) { public i32 X = x; }
mod Example {
    public static i32 Run(bool choose) {
        let values = new Position[] { new Position(3), new Position(4) };
        let mut indexed = values[0];
        indexed.X = 9;
        let first = new Position(5);
        let second = new Position(6);
        let mut selected = choose ? first : second;
        selected.X = 8;
        return values[0].X * 10000 + indexed.X * 1000 + first.X * 100 + second.X * 10 + selected.X;
    }
}
"#;
    let Some(result) = support::run(
        &[("Example.ys", source)],
        "t.ExampleScript.Example.Run(true) + t.ExampleScript.Example.Run(false)",
    ) else {
        return;
    };
    assert_eq!(result, "79136");
}

#[test]
fn nullable_value_transfer_copies_non_null_and_preserves_null() {
    let source = r#"
public struct Position(i32 x) { public i32 X = x; }
mod Example {
    public static i32 Run(bool present) {
        Position? original = present ? new Position(3) : null;
        Position? copied = original;
        let mut unwrapped = copied ?? new Position(4);
        unwrapped.X = 9;
        if (original == null) { return unwrapped.X; }
        return original!.X * 100 + copied!.X * 10 + unwrapped.X;
    }
}
"#;
    let Some(result) = support::run(
        &[("Example.ys", source)],
        "t.ExampleScript.Example.Run(true) * 100 + t.ExampleScript.Example.Run(false)",
    ) else {
        return;
    };
    assert_eq!(result, "33909");
}

#[test]
fn collection_and_nullable_index_transfer_reads_once() {
    let source = r#"
using System.Collections.Generic;
public struct Position(i32 x) { public i32 X = x; }
mod Example {
    public static i32 Run() {
        let mut points = new List<Position>();
        points.Add(new Position(3));
        let mut named = new Dictionary<i32, Position>();
        named.Add(1, new Position(4));
        let mut fromList = points[0];
        let mut fromMap = named[1];
        fromList.X = 8;
        fromMap.X = 9;
        let values = new Position?[] { new Position(5), null };
        let mut index = 0;
        Position? nullable = values[index++];
        let mut fromArray = nullable ?? new Position(0);
        fromArray.X = 7;
        Position? missing = values[index++];
        if (missing != null) { return -1; }
        return points[0].X * 10000 + named[1].X * 1000 + values[0]!.X * 100 + fromArray.X * 10 + index;
    }
}
"#;
    let Some(result) = support::run(&[("Example.ys", source)], "t.ExampleScript.Example.Run()")
    else {
        return;
    };
    assert_eq!(result, "34572");
}

#[test]
fn generic_struct_storage_copies_closed_value_arguments() {
    let source = r#"
public struct Position(i32 x) { public i32 X = x; }
public struct Frame<T>(T value) { public T Value = value; }
mod Example {
    public static i32 Run() {
        let first = new Frame<Position>(new Position(3));
        let mut second = first;
        second.Value.X = 9;
        return first.Value.X * 10 + second.Value.X;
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
fn erased_value_storage_preserves_nested_values_null_and_reference_identity() {
    let source = r#"
public struct Position(i32 x) { public i32 X = x; }
public readonly class Shared(i32 x) { public i32 X { get; } = x; }
public struct Frame<T>(T value) { public T Value { get; set; } = value; }
public struct Captured<T>(T value) {
    public readonly T Read() => value;
}
mod Example {
    public static i32 Run() {
        let first = new Frame<Frame<Position>>(new Frame<Position>(new Position(3)));
        let mut second = first;
        second.Value.Value.X = 9;
        let sharedFrame = new Frame<Shared>(new Shared(5));
        let sharedCopy = sharedFrame;
        if (sharedFrame.Value != sharedCopy.Value) { return -1; }
        let missing = new Frame<Position?>(null);
        let missingCopy = missing;
        if (missingCopy.Value != null) { return -2; }
        let counter = new Frame<i32>(7);
        let mut counterCopy = counter;
        counterCopy.Value = 8;
        let captured = new Captured<Position>(new Position(2));
        let capturedCopy = captured;
        return first.Value.Value.X * 10000 + second.Value.Value.X * 1000 +
            sharedCopy.Value.X * 100 + counter.Value * 10 + counterCopy.Value +
            capturedCopy.Read().X;
    }
}
"#;
    let Some(result) = support::run(&[("Example.ys", source)], "t.ExampleScript.Example.Run()")
    else {
        return;
    };
    assert_eq!(result, "39580");
}

#[test]
fn tuple_storage_nested_in_struct_is_detached() {
    let source = r#"
public struct Position(i32 x) { public i32 X = x; }
public struct Frame((Position, i32) pair) { public (Position, i32) Pair = pair; }
mod Example {
    public static i32 Run() {
        let first = new Frame((new Position(3), 5));
        let mut second = first;
        second.Pair.Item1.X = 9;
        return first.Pair.Item1.X * 100 + second.Pair.Item1.X * 10 + second.Pair.Item2;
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
fn erased_value_return_preserves_value_and_reference_semantics() {
    let source = r#"
public struct Position(i32 x) { public i32 X = x; }
public readonly class Shared(i32 x) { public i32 X { get; } = x; }
public struct Frame<T>(T value) {
    public T Value = value;
    public readonly T Read() => Value;
}
mod Example {
    public static i32 Run() {
        let first = new Frame<Position>(new Position(3));
        let mut fromMethod = first.Read();
        fromMethod.X = 9;
        let sharedFrame = new Frame<Shared>(new Shared(5));
        if (sharedFrame.Read() != sharedFrame.Value) { return -1; }
        return first.Value.X * 100 + fromMethod.X * 10 + sharedFrame.Read().X;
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
fn erased_generic_collection_and_nullable_reads_are_detached() {
    let source = r#"
using System.Collections.Generic;
public struct Position(i32 x) { public i32 X = x; }
public struct Optional<T> {
    public T? Value = null;
    public readonly T? Read() => Value;
}
mod Example {
    public static T ReadFirst<T>(in List<T> values) => values[0];
    public static T ReadNamed<T>(in Dictionary<i32, T> values) => values[1];
    public static i32 Run() {
        let mut points = new List<Position>();
        points.Add(new Position(3));
        let mut named = new Dictionary<i32, Position>();
        named.Add(1, new Position(4));
        let mut fromList = ReadFirst<Position>(in points);
        let mut fromMap = ReadNamed<Position>(in named);
        fromList.X = 8;
        fromMap.X = 9;
        let mut optional = new Optional<Position>();
        if (optional.Read() != null) { return -1; }
        optional.Value = new Position(5);
        let mut unwrapped = optional.Read() ?? new Position(0);
        unwrapped.X = 7;
        return points[0].X * 10000 + named[1].X * 1000 +
            optional.Value!.X * 100 + fromList.X * 10 + fromMap.X + unwrapped.X;
    }
}
"#;
    let Some(result) = support::run(&[("Example.ys", source)], "t.ExampleScript.Example.Run()")
    else {
        return;
    };
    assert_eq!(result, "34596");
}
