use yog_script_analyze::{check, system};
use yog_script_run::{Interp, Program, Value};

const SOURCE: &str = r#"
i32 And(i32 a, i32 b) => a & b;
i32 Or(i32 a, i32 b) => a | b;
i32 Xor(i32 a, i32 b) => a ^ b;
i32 Not(i32 a) => ~a;
i32 Left(i32 a, i32 n) => a << n;
i32 Right(i32 a, i32 n) => a >> n;
i64 WideAnd(i64 a, i64 b) => a & b;
i64 WideOr(i64 a, i64 b) => a | b;
i64 WideXor(i64 a, i64 b) => a ^ b;
i64 WideNot(i64 a) => ~a;
i64 WideLeft(i64 a, i32 n) => a << n;
i64 WideRight(i64 a, i32 n) => a >> n;
i64 Mixed(i32 a, i64 b) => a | b;
i64 Widen(i32 a, i32 n) => a << n;
public record Mask(i32 Points) {
    public i32 Normalized => 32 | (Points == 0 ? 15 : Points);
    public readonly bool Toward(i32 face) => (Points & (1 << face)) != 0;
}
i32 Shape(i32 points) { let mask = new Mask(points); return mask.Normalized; }
bool Toward(i32 points, i32 face) { let mask = new Mask(points); return mask.Toward(face); }
i32 Compound(i32 a, i32 n) {
    let mut value = a;
    value <<= n;
    value ^= 7;
    value &= 15;
    value |= 16;
    return value;
}
class Effects {
    private i32 _count = 0;
    private bool Touch(bool value) { _count += 1; return value; }
    public i32 Run() {
        let a = false & Touch(true);
        let b = true | Touch(false);
        let c = true ^ Touch(true);
        if (a || !b || c) { return -1; }
        return _count;
    }
}
i32 Eager() { let mut effects = new Effects(); return effects.Run(); }
"#;

fn call(run: &mut Interp<'_>, name: &str, values: &[i64]) -> Value {
    run.call(name, values.iter().copied().map(Value::Int).collect())
        .unwrap_or_else(|err| panic!("{name}: {err:?}"))
}

#[test]
fn signed_bit_operations_use_the_checked_width() {
    let checked = check("Bits.ys", SOURCE);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let program = Program::of(&[&system::DECLS, &checked.file.decls]).with_types([&checked.types]);
    let mut run = Interp::new(&program);
    let counts = [
        i32::MIN,
        -65,
        -64,
        -33,
        -32,
        -1,
        0,
        1,
        31,
        32,
        33,
        63,
        64,
        65,
        i32::MAX,
    ];
    let narrow = [i32::MIN, -1234567, -1, 0, 1, 0x5555_5555, i32::MAX];
    let wide = [
        i64::MIN,
        -0x1234_5678_9abc,
        -1,
        0,
        1,
        0x5555_5555_5555_5555,
        i64::MAX,
    ];
    for a in narrow {
        assert_eq!(
            call(&mut run, "Not", &[a.into()]),
            Value::Int(i64::from(!a))
        );
        for b in narrow {
            for (method, expected) in [("And", a & b), ("Or", a | b), ("Xor", a ^ b)] {
                assert_eq!(
                    call(&mut run, method, &[a.into(), b.into()]),
                    Value::Int(expected.into())
                );
            }
        }
        for n in counts {
            let left = a.wrapping_shl(n as u32);
            let right = a.wrapping_shr(n as u32);
            for (method, expected) in [
                ("Left", left),
                ("Right", right),
                ("Widen", left),
                ("Compound", ((left ^ 7) & 15) | 16),
            ] {
                assert_eq!(
                    call(&mut run, method, &[a.into(), n.into()]),
                    Value::Int(expected.into())
                );
            }
        }
    }
    for a in wide {
        assert_eq!(call(&mut run, "WideNot", &[a]), Value::Int(!a));
        for b in wide {
            for (method, expected) in [("WideAnd", a & b), ("WideOr", a | b), ("WideXor", a ^ b)] {
                assert_eq!(call(&mut run, method, &[a, b]), Value::Int(expected));
            }
        }
        for b in narrow {
            assert_eq!(
                call(&mut run, "Mixed", &[b.into(), a]),
                Value::Int(i64::from(b) | a)
            );
        }
        for n in counts {
            assert_eq!(
                call(&mut run, "WideLeft", &[a, n.into()]),
                Value::Int(a.wrapping_shl(n as u32))
            );
            assert_eq!(
                call(&mut run, "WideRight", &[a, n.into()]),
                Value::Int(a.wrapping_shr(n as u32))
            );
        }
    }
    assert_eq!(call(&mut run, "Eager", &[]), Value::Int(3));
}

#[test]
fn legacy_program_accepts_width_independent_rules_only() {
    let checked = check("Bits.ys", SOURCE);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let program = Program::of(&[&system::DECLS, &checked.file.decls]);
    let mut run = Interp::new(&program);
    for points in 0..64 {
        assert_eq!(
            call(&mut run, "Shape", &[points]),
            Value::Int(32 | if points == 0 { 15 } else { points })
        );
        for face in 0..6 {
            assert_eq!(
                call(&mut run, "Toward", &[points, face]),
                Value::Bool((points & (1 << face)) != 0)
            );
        }
    }
    assert_eq!(call(&mut run, "Eager", &[]), Value::Int(3));
    for name in ["Left", "WideLeft"] {
        let err = run
            .call(name, vec![Value::Int(1), Value::Int(32)])
            .unwrap_err();
        assert!(err.message.contains("checked integer width"));
    }
}

#[test]
fn copied_executable_trees_preserve_checked_width() {
    let source = r#"
i32 Apply(Func<i32, i32> f, i32 x) => f(x);
i64 WideApply(Func<i64, i64> f, i64 x) => f(x);
i32 NarrowLambda(i32 n) => Apply(x => x << n, 1);
i64 WideLambda(i32 n) => WideApply(x => x << n, 1i64);
i32 Local(i32 n) {
    i32 Shift(i32 x) { let mut v = x; v <<= n; return v; }
    return Shift(1);
}
i64 WideLocal(i32 n) {
    i64 Shift(i64 x) => x << n;
    return Shift(1i64);
}
i32 Nested(i32 n) => Apply(x => Apply(y => y << n, x), 1);
i32 LocalInLambda(i32 n) => Apply(x => { i32 Shift(i32 v) => v << n; return Shift(x); }, 1);
Func<i32, i32> Make(i32 n) => x => x << n;
i32 Escaped(i32 n) { let f = Make(n); return f(1); }
i32 LambdaInLocal(i32 n) {
    i32 Shift(i32 x) => Apply(y => y << n, x);
    return Shift(1);
}
"#;
    let checked = check("CopiedBits.ys", source);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let program = Program::of(&[&system::DECLS, &checked.file.decls]).with_types([&checked.types]);
    let mut run = Interp::new(&program);
    for n in [-65i32, -33, -1, 0, 31, 32, 63, 64, 65] {
        for method in [
            "NarrowLambda",
            "Local",
            "Nested",
            "LocalInLambda",
            "LambdaInLocal",
            "Escaped",
        ] {
            assert_eq!(
                call(&mut run, method, &[n.into()]),
                Value::Int(1i32.wrapping_shl(n as u32).into())
            );
        }
        for method in ["WideLambda", "WideLocal"] {
            assert_eq!(
                call(&mut run, method, &[n.into()]),
                Value::Int(1i64.wrapping_shl(n as u32))
            );
        }
    }
}

#[test]
fn copied_types_do_not_collide_across_sources_or_legacy_runs() {
    let a = check(
        "A.ys",
        "i32 A(i32 x) { Func<i32, i32> f = y => y << 32; return f(x); }",
    );
    let b = check(
        "B.ys",
        "i64 B(i64 x) { Func<i64, i64> f = y => y << 32; return f(x); }",
    );
    assert!(a.problems.is_empty(), "{:#?}", a.problems);
    assert!(b.problems.is_empty(), "{:#?}", b.problems);
    let sources = [
        &*system::DECLS,
        a.file.decls.as_slice(),
        b.file.decls.as_slice(),
    ];
    let program = Program::of(&sources).with_types([&a.types, &b.types]);
    let mut run = Interp::new(&program);
    for _ in 0..128 {
        assert_eq!(call(&mut run, "A", &[1]), Value::Int(1));
        assert_eq!(call(&mut run, "B", &[1]), Value::Int(1i64 << 32));
    }
    let legacy = Program::of(&sources);
    let mut run = Interp::new(&legacy);
    for name in ["A", "B"] {
        let err = run.call(name, vec![Value::Int(1)]).unwrap_err();
        assert!(err.message.contains("checked integer width"));
    }
}
