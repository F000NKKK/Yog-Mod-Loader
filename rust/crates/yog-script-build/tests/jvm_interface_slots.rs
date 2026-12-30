//! Distinct contracts with the same signature have separate dispatch slots.
mod support;

#[test]
fn three_interface_slots_dispatch_after_qualifying_two() {
    let source = r#"
        namespace Test;
        public interface IA { i32 Read(i32 arg); }
        public interface IB { i32 Read(i32 arg); }
        public interface IC { i32 Read(i32 arg); }
        public class Sample : IC, IA, IB {
            private i32 _calls = 0;
            i32 IA.Read(i32 arg) { _calls += 1; return arg + _calls; }
            i32 IB.Read(i32 arg) { _calls += 2; return arg + _calls; }
            public i32 Read(i32 arg) { _calls += 3; return arg + _calls; }
        }
        public static class Probe {
            public static i32 A(IA value) => value.Read(10);
            public static i32 B(IB value) => value.Read(10);
            public static i32 C(IC value) => value.Read(10);
            public static i32 D(Sample value) {
                let mut sample = move value;
                return sample.Read(10);
            }
        }
    "#;
    let expression = r#"((java.util.function.Supplier<String>) () -> {
        var value = new t.SlotsScript.Sample();
        return t.SlotsScript.Probe.A(value) + " " + t.SlotsScript.Probe.B(value)
            + " " + t.SlotsScript.Probe.C(value) + " " + t.SlotsScript.Probe.D(value);
    }).get()"#;
    let Some(result) = support::run(&[("Slots.ys", source)], expression) else {
        return;
    };
    assert_eq!(result, "11 13 16 19");
}

#[test]
fn one_generic_interface_uses_the_same_slot_across_source_files() {
    let contracts = r#"
        namespace Example.Contracts;
        public interface IReader<T> { T Read(T value); }
    "#;
    let implementation = r#"
        namespace Example.Implementation;
        using Example.Contracts;
        public class IntReader : IReader<i32> {
            public i32 Read(i32 value) => value + 1;
        }
        public class TextReader : IReader<string> {
            string IReader<string>.Read(string value) => value + "!";
        }
    "#;
    let use_site = r#"
        namespace Example.Usage;
        using Example.Contracts;
        using Example.Implementation;
        public static class Probe {
            private static i32 Number(IReader<i32> reader) => reader.Read(8);
            private static string Text(IReader<string> reader) => reader.Read("yes");
            public static string Run() => Number(new IntReader()) + " " + Text(new TextReader());
        }
    "#;
    let Some(result) = support::run(
        &[
            ("Contracts.ys", contracts),
            ("Implementation.ys", implementation),
            ("Usage.ys", use_site),
        ],
        "t.UsageScript.Probe.Run()",
    ) else {
        return;
    };
    assert_eq!(result, "9 yes!");
}

#[test]
fn closed_generic_scalar_slots_box_only_at_the_jvm_boundary() {
    // Include non-cached boxed values: comparing two calls must use numeric
    // equality, not Java reference identity. Include the widened unsigned
    // representations and logical/character values too.
    let mut source =
        String::from("namespace Test; public interface IEcho<T> { T Echo(T value); }\n");
    let types = [
        ("i8", "(i8)101"),
        ("i16", "(i16)1001"),
        ("i32", "1001"),
        ("i64", "(i64)1001"),
        ("u8", "(u8)201"),
        ("u16", "(u16)1001"),
        ("u32", "(u32)1001"),
        ("u64", "(u64)1001"),
        ("f32", "(f32)1001.5"),
        ("f64", "1001.5"),
        ("bool", "true"),
        ("char", "'Q'"),
    ];
    for (i, (ty, _)) in types.iter().enumerate() {
        source.push_str(&format!(
            "public class Echo{i} : IEcho<{ty}> {{ public {ty} Echo({ty} value) => value; }}\n"
        ));
    }
    source.push_str("public static class Probe {\n");
    for (i, (ty, value)) in types.iter().enumerate() {
        source.push_str(&format!(
            "private static bool View{i}(IEcho<{ty}> e) => e.Echo({value}) == e.Echo({value});\n\
             private static bool Concrete{i}(Echo{i} e) => e.Echo({value}) == e.Echo({value});\n"
        ));
    }
    source.push_str("public static bool Run() => ");
    source.push_str(
        &(0..types.len())
            .flat_map(|i| {
                [
                    format!("View{i}(new Echo{i}())"),
                    format!("Concrete{i}(new Echo{i}())"),
                ]
            })
            .collect::<Vec<_>>()
            .join(" && "),
    );
    source.push_str("; }");
    let Some(result) = support::run(
        &[("ScalarSlots.ys", &source)],
        "t.ScalarSlotsScript.Probe.Run()",
    ) else {
        return;
    };
    assert_eq!(result, "true");
}

#[test]
fn inherited_generic_diamond_dispatches_through_the_same_root_slot_on_jvm() {
    let source = r#"
        namespace Test;
        public interface IRoot<T> { T Step(T amount); }
        public interface ILeft<T> : IRoot<T> {}
        public interface IRight<T> : IRoot<T> {}
        public interface IDiamond<T> : ILeft<T>, IRight<T> {}
        public class Counter : IDiamond<i32> {
            private i32 _total = 0;
            public i32 Step(i32 amount) { _total += amount; return _total; }
        }
        public static class Probe {
            public static i32 Root(IRoot<i32> value) => value.Step(1);
            public static i32 Left(ILeft<i32> value) => value.Step(2);
            public static i32 Right(IRight<i32> value) => value.Step(4);
            public static i32 Diamond(IDiamond<i32> value) => value.Step(8);
        }
    "#;
    let expression = r#"((java.util.function.Supplier<String>) () -> {
        var value = new t.DiamondScript.Counter();
        return t.DiamondScript.Probe.Root(value) + " " + t.DiamondScript.Probe.Left(value)
            + " " + t.DiamondScript.Probe.Right(value) + " " + t.DiamondScript.Probe.Diamond(value);
    }).get()"#;
    let Some(result) = support::run(&[("Diamond.ys", source)], expression) else {
        return;
    };
    assert_eq!(result, "1 3 7 15");
}
