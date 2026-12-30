//! A single object implements many closed views of the same generic interface.
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

#[test]
fn all_primitive_closed_interfaces_share_one_native_object() {
    let cases = [
        ("i8", "101i8"),
        ("i16", "1001i16"),
        ("i32", "100_001i32"),
        ("i64", "9_000_000_001i64"),
        ("u8", "201u8"),
        ("u16", "60_001u16"),
        ("u32", "4_000_000_001u32"),
        ("u64", "18_000_000_000_000_001u64"),
        ("f32", "1001.5f32"),
        ("f64", "1001.5f64"),
        ("bool", "true"),
    ];
    let bases = cases
        .iter()
        .map(|(ty, _)| format!("IEcho<{ty}>"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut implementation = format!(
        "public sealed class Echo : {bases} {{ private i32 _calls = 0; public readonly i32 Count() => _calls;"
    );
    let mut reader = String::from("public sealed class Reader {");
    let mut driver = String::from("fn main() { let mut sample = YsEcho::new();");
    for (i, (ty, value)) in cases.iter().enumerate() {
        implementation.push_str(&format!(
            "{ty} IEcho<{ty}>.Echo({ty} value) {{ _calls += 1; return value; }}"
        ));
        reader.push_str(&format!(
            "public static {ty} Read{i}(ref IEcho<{ty}> view, {ty} value) => view.Echo(value);"
        ));
        driver.push_str(&format!("assert_eq!(YsReader::ys_Read{i}(&mut sample, {value}), {value}); assert_eq!(sample.ys_Count(), {});", i + 1));
    }
    implementation.push('}');
    reader.push('}');
    driver.push('}');
    let generated = lower_project(&[
        NativeSource {
            name: "IEcho.ys",
            text: "public interface IEcho<T> { T Echo(T value); }",
        },
        NativeSource {
            name: "Echo.ys",
            text: &implementation,
        },
        NativeSource {
            name: "Reader.ys",
            text: &reader,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"));
    compile_and_run("primitives", &generated.code, &driver);
}

#[test]
fn identical_closed_signatures_leave_only_one_short_alias() {
    let contract = NativeSource {
        name: "ICounter.ys",
        text: "public interface ICounter<T> { i32 Next(); }",
    };
    let reader = NativeSource {
        name: "Reader.ys",
        text: r#"
        public sealed class Reader {
            public static i32 A(ref ICounter<i32> value) => value.Next();
            public static i32 B(ref ICounter<i64> value) => value.Next();
            public static i32 C(ref ICounter<bool> value) => value.Next();
        }
    "#,
    };
    let implementation = NativeSource {
        name: "Counter.ys",
        text: r#"
        public sealed class Counter : ICounter<bool>, ICounter<i32>, ICounter<i64> {
            private i32 _count = 0;
            i32 ICounter<i32>.Next() { _count += 1; return _count; }
            i32 ICounter<i64>.Next() { _count += 2; return _count; }
            public i32 Next() { _count += 3; return _count; }
        }
    "#,
    };
    let generated =
        lower_project(&[contract, reader, implementation]).unwrap_or_else(|e| panic!("{e:#?}"));
    compile_and_run(
        "aliases",
        &generated.code,
        r#"
        fn main() {
            let mut value = YsCounter::new();
            assert_eq!(YsReader::ys_A(&mut value), 1);
            assert_eq!(YsReader::ys_B(&mut value), 3);
            assert_eq!(YsReader::ys_C(&mut value), 6);
            assert_eq!(value.ys_Next(), 9);
        }
    "#,
    );
}

#[test]
fn generic_contract_borrows_the_same_collection_without_a_copy() {
    let contract = NativeSource {
        name: "IRead.ys",
        text: "using System.Collections.Generic; public interface IRead<T> { i32 Count(in List<T> values); }",
    };
    let implementation = NativeSource {
        name: "Reader.ys",
        text: r#"
        using System.Collections.Generic;
        public sealed class Reader : IRead<i32> {
            public i32 Count(in List<i32> values) => values.Count + values[0];
        }
    "#,
    };
    let caller = NativeSource {
        name: "Caller.ys",
        text: r#"
        using System.Collections.Generic;
        public sealed class Caller {
            public static i32 Run(ref IRead<i32> reader, in List<i32> values) => reader.Count(in values);
        }
    "#,
    };
    let generated =
        lower_project(&[contract, implementation, caller]).unwrap_or_else(|e| panic!("{e:#?}"));
    compile_and_run(
        "collection",
        &generated.code,
        r#"
        fn main() {
            let mut reader = YsReader::new();
            let values = [10, 20, 30];
            assert_eq!(YsCaller::ys_Run(&mut reader, &values), 13);
            assert_eq!(values, [10, 20, 30]);
        }
    "#,
    );
}

#[test]
fn inherited_diamond_views_share_the_single_closed_root_slot() {
    let source = [
        NativeSource {
            name: "IRoot.ys",
            text: "public interface IRoot<T> { T Step(T amount); }",
        },
        NativeSource {
            name: "ILeft.ys",
            text: "public interface ILeft<T> : IRoot<T> { }",
        },
        NativeSource {
            name: "IRight.ys",
            text: "public interface IRight<T> : IRoot<T> { }",
        },
        NativeSource {
            name: "IDiamond.ys",
            text: "public interface IDiamond<T> : ILeft<T>, IRight<T> { }",
        },
        NativeSource {
            name: "Counter.ys",
            text: r#"
            public sealed class Counter : IDiamond<i32> {
                private i32 _total = 0;
                public i32 Step(i32 amount) { _total += amount; return _total; }
            }
        "#,
        },
        NativeSource {
            name: "Caller.ys",
            text: r#"
            public sealed class Caller {
                public static i32 Root(ref IRoot<i32> counter) => counter.Step(1);
                public static i32 Left(ref ILeft<i32> counter) => counter.Step(2);
                public static i32 Right(ref IRight<i32> counter) => counter.Step(4);
                public static i32 Diamond(ref IDiamond<i32> counter) => counter.Step(8);
            }
        "#,
        },
    ];
    let generated = lower_project(&source).unwrap_or_else(|e| panic!("{e:#?}"));
    compile_and_run(
        "diamond",
        &generated.code,
        r#"
        fn main() {
            let mut counter = YsCounter::new();
            assert_eq!(YsCaller::ys_Root(&mut counter), 1);
            assert_eq!(YsCaller::ys_Left(&mut counter), 3);
            assert_eq!(YsCaller::ys_Right(&mut counter), 7);
            assert_eq!(YsCaller::ys_Diamond(&mut counter), 15);
            assert_eq!(counter.ys_Step(16), 31);
        }
    "#,
    );
}

#[test]
fn different_closed_inherited_contracts_never_pick_a_slot_by_base_order() {
    let source = [
        NativeSource {
            name: "IRoot.ys",
            text: "public interface IRoot<T> { i32 Next(); T Echo(T value); }",
        },
        NativeSource {
            name: "ILeft.ys",
            text: "public interface ILeft : IRoot<i32> { }",
        },
        NativeSource {
            name: "IRight.ys",
            text: "public interface IRight : IRoot<i64> { }",
        },
        NativeSource {
            name: "IBoth.ys",
            text: "public interface IBoth : ILeft, IRight { }",
        },
        NativeSource {
            name: "IReverse.ys",
            text: "public interface IReverse : IRight, ILeft { }",
        },
        NativeSource {
            name: "Counter.ys",
            text: r#"
            public sealed class Counter : IBoth, IReverse {
                private i32 _total = 0;
                i32 IRoot<i32>.Next() { _total += 1; return _total; }
                i32 IRoot<i64>.Next() { _total += 2; return _total; }
                i32 IRoot<i32>.Echo(i32 value) { _total += 4; return value; }
                i64 IRoot<i64>.Echo(i64 value) { _total += 8; return value; }
            }
        "#,
        },
        NativeSource {
            name: "Caller.ys",
            text: r#"
            public sealed class Caller {
                public static i32 Left(ref ILeft counter) => counter.Next();
                public static i32 Right(ref IRight counter) => counter.Next();
                public static i64 Wide(ref IBoth counter, i64 value) => counter.Echo(value);
                public static i32 Narrow(ref IReverse counter, i32 value) => counter.Echo(value);
            }
        "#,
        },
    ];
    let generated = lower_project(&source).unwrap_or_else(|e| panic!("{e:#?}"));
    compile_and_run(
        "distinct-inherited",
        &generated.code,
        r#"
        fn main() {
            let mut counter = YsCounter::new();
            assert_eq!(YsCaller::ys_Left(&mut counter), 1);
            assert_eq!(YsCaller::ys_Right(&mut counter), 3);
            assert_eq!(YsCaller::ys_Wide(&mut counter, i64::MAX), i64::MAX);
            assert_eq!(YsCaller::ys_Narrow(&mut counter, i32::MAX), i32::MAX);
            assert_eq!(YsCaller::ys_Left(&mut counter), 16);
        }
    "#,
    );
    let mut ambiguous = source.to_vec();
    ambiguous.push(NativeSource {
        name: "Ambiguous.ys",
        text: r#"
        public sealed class Ambiguous {
            public static i32 A(ref IBoth counter) => counter.Next();
            public static i32 B(ref IReverse counter) => counter.Next();
        }
    "#,
    });
    let errors = lower_project(&ambiguous)
        .err()
        .expect("unqualified identical inherited signatures must be rejected");
    assert!(
        errors
            .iter()
            .filter(|e| e.message.contains("ambiguous inherited interface"))
            .count()
            >= 2,
        "{errors:#?}"
    );
}

fn compile_and_run(label: &str, code: &str, driver: &str) {
    let work = std::env::temp_dir().join(format!(
        "yog-native-generic-interface-{label}-{}",
        std::process::id()
    ));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(&input, format!("{code}\n{driver}")).unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for args in [&[][..], &["-O"][..]] {
        let build = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(args)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
}
