//! Exact closed record values in native dictionaries, including checked nullable consumption.
mod support;
use std::process::Command;
use yog_script_build::native::{NativeSource, lower_project};

const COORDINATE: &str = include_str!("fixtures/native_record_lists/Coordinate.ys");
const SAMPLE: &str = include_str!("fixtures/native_record_lists/Sample.ys");
const FLOAT_SAMPLE: &str = include_str!("fixtures/native_record_lists/FloatSample.ys");
const VALUES: &str = include_str!("fixtures/native_record_lists/RecordValues.ys");

fn sources() -> [NativeSource<'static>; 4] {
    [
        NativeSource {
            name: "Coordinate.ys",
            text: COORDINATE,
        },
        NativeSource {
            name: "Sample.ys",
            text: SAMPLE,
        },
        NativeSource {
            name: "FloatSample.ys",
            text: FLOAT_SAMPLE,
        },
        NativeSource {
            name: "RecordValues.ys",
            text: VALUES,
        },
    ]
}

#[test]
fn native_record_values_and_narrowing() {
    let code = lower_project(&sources()).unwrap().code;
    assert!(code.contains("::std::collections::HashMap<YsFloatSample, YsFloatSample>"));
    assert!(code.contains("::std::collections::HashMap<i32, YsFloatSample>"));
    assert!(!code.contains("Box<"));
    assert!(code.contains(".expect(\"checked non-null record\")"));
    let work =
        std::env::temp_dir().join(format!("yog-native-record-values-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let path = work.join("probe.rs");
    std::fs::write(&path, format!(r#"{code}
use std::alloc::{{GlobalAlloc, Layout, System}};
use std::sync::atomic::{{AtomicUsize, Ordering}};
struct CountAlloc;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
// Delegate unchanged to the system allocator; count only allocation calls.
unsafe impl GlobalAlloc for CountAlloc {{
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {{
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe {{ System.alloc(layout) }}
    }}
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {{
        unsafe {{ System.dealloc(ptr, layout) }}
    }}
    unsafe fn realloc(&self, ptr: *mut u8, old: Layout, size: usize) -> *mut u8 {{
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe {{ System.realloc(ptr, old, size) }}
    }}
}}
#[global_allocator]
static ALLOCATOR: CountAlloc = CountAlloc;
fn main() {{
    let sample=YsSample::new(YsCoordinate::new(1,2),3);
    let first=YsFloatSample::new(sample,f32::from_bits(0x7fc00001));
    let equal=YsFloatSample::new(YsSample::new(YsCoordinate::new(1,2),3),f32::from_bits(0xffc00002));
    let positive=YsFloatSample::new(sample,0.0);
    let negative=YsFloatSample::new(sample,-0.0);
    let distinct=YsFloatSample::new(YsSample::new(YsCoordinate::new(2,1),17),1.0);
    let mut map=YsRecordValues::new();
    assert!(map.ys_TryPut(first,positive));
    assert!(!map.ys_TryPut(equal,negative));
    assert_eq!(map.ys_Effects(),4);
    assert_eq!(map.ys_Read(equal).ys_Value().to_bits(),0);
    assert!(map.ys_HasValue(positive));
    assert!(!map.ys_HasValue(negative));
    map.ys_Replace(equal,first);
    assert!(map.ys_HasEvaluatedValue(equal));
    assert_eq!(map.ys_Effects(),7);
    assert_eq!(map.ys_Eager(equal,distinct).ys_Value().to_bits(),0x7fc00001);
    assert_eq!(map.ys_Effects(),9);
    assert_eq!(map.ys_Lazy(equal,distinct).ys_Value().to_bits(),0x7fc00001);
    assert_eq!(map.ys_Effects(),10);
    assert_eq!(map.ys_Lazy(distinct,negative).ys_Value().to_bits(),0x80000000);
    assert_eq!(map.ys_Effects(),12);
    assert!(!map.ys_Missing(equal));
    assert!(map.ys_Missing(distinct));
    assert_eq!(map.ys_Narrow(first,-99),3);
    assert_eq!(map.ys_Narrow(distinct,-99),-99);
    assert_eq!(map.ys_Effects(),16);
    assert_eq!(map.ys_Saved(equal,distinct).ys_Value().to_bits(),0x7fc00001);
    assert_eq!(map.ys_Count(),0);
    assert_eq!(map.ys_Effects(),17);
    map.ys_PutNumber(13,negative);
    assert_eq!(map.ys_ReadNumber(13).ys_Value().to_bits(),0x80000000);
    let found=map.ys_TryReadNumber(13);
    assert_eq!(found.unwrap().ys_Value().to_bits(),0x80000000);
    assert!(map.ys_TryReadNumber(14).is_none());
    assert!(YsRecordValues::ys_Empty().is_none());
    map.ys_PutNumber(13,first);
    assert_eq!(YsRecordValues::ys_Resolve(found,distinct).ys_Value().to_bits(),0x80000000);
    assert_eq!(YsRecordValues::ys_Resolve(None,distinct).ys_SampleValue().ys_Power(),17);
    assert!(YsRecordValues::ys_Local(first,first,equal,distinct));
    map.ys_Add(positive,distinct);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| map.ys_Add(positive, first))).is_err());
    assert_eq!(map.ys_Effects(),21);
    assert_eq!(map.ys_Read(positive).ys_SampleValue().ys_Power(),17);
    assert!(map.ys_Remove(positive) && !map.ys_Remove(positive));
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| map.ys_Read(positive))).is_err());
    let mut other=YsRecordValues::new();
    for bits in 1..8192u32 {{
        let a=YsFloatSample::new(sample,f32::from_bits(0x7f800000 | bits));
        let b=YsFloatSample::new(sample,f32::from_bits(0xffc00000 | bits));
        other.ys_Replace(first,a);
        assert!(other.ys_HasValue(b));
        assert_eq!(other.ys_Read(equal).ys_Value().to_bits(),0x7f800000|bits);
    }}
    // Already allocated map: lookups, record equality, the captured Option,
    // and replacing an existing entry never allocate a record box.
    let before=ALLOCATIONS.load(Ordering::Relaxed);
    for _ in 0..10000 {{
        let key=std::hint::black_box(equal);
        std::hint::black_box(other.ys_Read(key));
        assert!(other.ys_HasValue(std::hint::black_box(first)));
        assert_eq!(other.ys_Narrow(key,-1),3);
        std::hint::black_box(other.ys_Lazy(key,distinct));
        other.ys_Replace(key,std::hint::black_box(first));
    }}
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed),before);
    other.ys_Clear();
    assert_eq!(other.ys_Count(),0);
}}
"#)).unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let built = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&path)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&built.stderr)
        );
        let run = Command::new(&exe).output().unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn record_value_fixture_matches_jvm() {
    let Some(result) = support::run(
        &[
            ("Coordinate.ys", COORDINATE),
            ("Sample.ys", SAMPLE),
            ("FloatSample.ys", FLOAT_SAMPLE),
            ("RecordValues.ys", VALUES),
        ],
        r#"((java.util.function.Supplier<String>)() -> {
        var sample=new t.SampleScript.Sample(new t.CoordinateScript.Coordinate(1,2),3);
        var first=new t.FloatSampleScript.FloatSample(sample,Float.intBitsToFloat(0x7fc00001));
        var equal=new t.FloatSampleScript.FloatSample(new t.SampleScript.Sample(new t.CoordinateScript.Coordinate(1,2),3),Float.intBitsToFloat(0xffc00002));
        var positive=new t.FloatSampleScript.FloatSample(sample,0.0f);
        var negative=new t.FloatSampleScript.FloatSample(sample,-0.0f);
        var distinct=new t.FloatSampleScript.FloatSample(new t.SampleScript.Sample(new t.CoordinateScript.Coordinate(2,1),17),1.0f);
        var map=new t.RecordValuesScript.RecordValues();
        if(!map.TryPut(first,positive)||map.TryPut(equal,negative)||map.Effects()!=4||Float.floatToRawIntBits(map.Read(equal).Value())!=0||!map.HasValue(positive)||map.HasValue(negative)) return "insert";
        map.Replace(equal,first);
        if(!map.HasEvaluatedValue(equal)||map.Effects()!=7||Float.floatToRawIntBits(map.Eager(equal,distinct).Value())!=0x7fc00001||map.Effects()!=9) return "eager";
        if(Float.floatToRawIntBits(map.Lazy(equal,distinct).Value())!=0x7fc00001||map.Effects()!=10||Float.floatToRawIntBits(map.Lazy(distinct,negative).Value())!=0x80000000||map.Effects()!=12) return "lazy";
        if(map.Missing(equal)||!map.Missing(distinct)||map.Narrow(first,-99)!=3||map.Narrow(distinct,-99)!=-99||map.Effects()!=16) return "narrow";
        if(Float.floatToRawIntBits(map.Saved(equal,distinct).Value())!=0x7fc00001||map.Count()!=0||map.Effects()!=17) return "saved";
        map.PutNumber(13,negative);
        if(Float.floatToRawIntBits(map.ReadNumber(13).Value())!=0x80000000||!t.RecordValuesScript.RecordValues.Local(first,first,equal,distinct)) return "number";
        var found=map.TryReadNumber(13);
        if(found==null||Float.floatToRawIntBits(found.Value())!=0x80000000||map.TryReadNumber(14)!=null||t.RecordValuesScript.RecordValues.Empty()!=null) return "nullable lookup";
        map.PutNumber(13,first);
        if(Float.floatToRawIntBits(t.RecordValuesScript.RecordValues.Resolve(found,distinct).Value())!=0x80000000||t.RecordValuesScript.RecordValues.Resolve(null,distinct).SampleValue().Power()!=17) return "nullable return";
        map.Add(positive,distinct);
        try { map.Add(positive,first); return "duplicate accepted"; } catch(IllegalArgumentException expected) {}
        if(map.Effects()!=21||map.Read(positive).SampleValue().Power()!=17||!map.Remove(positive)||map.Remove(positive)) return "remove";
        try { map.Read(positive); return "missing index"; } catch(RuntimeException expected) {}
        var other=new t.RecordValuesScript.RecordValues();
        for(int bits=1;bits<8192;bits++) {
            var aValue=new t.FloatSampleScript.FloatSample(sample,Float.intBitsToFloat(0x7f800000|bits));
            var b=new t.FloatSampleScript.FloatSample(sample,Float.intBitsToFloat(0xffc00000|bits));
            other.Replace(first,aValue);
            if(!other.HasValue(b)||Float.floatToRawIntBits(other.Read(equal).Value())!=(0x7f800000|bits)) return "NaN values";
        }
        other.Clear(); return other.Count()==0 ? "PASS" : "clear";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn native_record_values_keep_unproven_layouts_and_reference_escapes_rejected() {
    let records = sources();
    for text in [
        "public sealed class Bad { public i32 Run() { let d = new Dictionary<i32,FloatSample>(); let mut found = d.TryGetValue(0); return found == null ? 0 : 1; } }",
        "public sealed class Bad { public i32 Run() { let d = new Dictionary<i32,FloatSample>(); let found = d.TryGetValue(0); return found.SampleValue.Power; } }",
        "public sealed class Bad { public i32 Run() { let d = new Dictionary<i32,List<FloatSample>>(); return d.Count; } }",
        "public sealed class Bad { public i32 Run() { let d = new Dictionary<i32,FloatSample>(); let alias = d; return alias.Count; } }",
        "public sealed class Bad { public i32 Run() { let d = new Dictionary<i32,FloatSample>(); foreach (let value in d.Values) { return value.SampleValue.Power; } return 0; } }",
        "public sealed class Bad { public i32 Run(in Dictionary<i32,FloatSample> d) => d.Count; }",
    ] {
        assert!(
            lower_project(&[
                records[0],
                records[1],
                records[2],
                NativeSource {
                    name: "Bad.ys",
                    text
                }
            ])
            .is_err(),
            "{text}"
        );
    }
    let custom = NativeSource {
        name: "Custom.ys",
        text: "public record Custom(i32 Value) { public readonly i32 hashCode() => 5; }",
    };
    let nested = NativeSource {
        name: "Nested.ys",
        text: "public record Nested(Custom Key);",
    };
    let class = NativeSource {
        name: "Reference.ys",
        text: "public sealed class Reference { public Reference() {} }",
    };
    for (kind, body) in [
        ("Reference", "return d.Count;"),
        ("Custom", "return d.ContainsValue(new Custom(5)) ? 1 : 0;"),
        (
            "Nested",
            "return d.ContainsValue(new Nested(new Custom(5))) ? 1 : 0;",
        ),
    ] {
        let text = format!(
            "public sealed class Bad {{ public static i32 Run() {{ let d = new Dictionary<i32,{kind}>(); {body} }} }}"
        );
        assert!(
            lower_project(&[
                custom,
                nested,
                class,
                NativeSource {
                    name: "Bad.ys",
                    text: &text
                }
            ])
            .is_err(),
            "{kind}"
        );
    }
}

#[test]
fn native_collections_share_the_proven_record_equality_contract() {
    let custom = NativeSource {
        name: "Custom.ys",
        text: "public record Custom(i32 Value) { public readonly i32 hashCode() => 5; }",
    };
    let nested = NativeSource {
        name: "Nested.ys",
        text: "public record Nested(Custom Key);",
    };
    for element in ["Custom", "Nested"] {
        for method in ["Contains", "IndexOf", "Remove"] {
            let result = if method == "IndexOf" { "i32" } else { "bool" };
            let text = format!(
                "public sealed class Bad {{ public static {result} Run({element} needle) {{ let mut list = new List<{element}>(); list.Add(needle); return list.{method}(needle); }} }}"
            );
            assert!(
                lower_project(&[
                    custom,
                    nested,
                    NativeSource {
                        name: "Bad.ys",
                        text: &text
                    }
                ])
                .is_err(),
                "{text}"
            );
        }
        for body in [
            "left.Reverse().Contains(needle)",
            "left.SequenceEqual(right)",
        ] {
            let text = format!(
                "using System.Linq; public sealed class Bad {{ public static bool Run(in {element}[] left, in {element}[] right, {element} needle) => {body}; }}"
            );
            assert!(
                lower_project(&[
                    custom,
                    nested,
                    NativeSource {
                        name: "Bad.ys",
                        text: &text
                    }
                ])
                .is_err(),
                "{text}"
            );
        }
        // Storage and cardinality need no comparison of the authored hook.
        let text = format!(
            "public sealed class Good {{ public static i32 Run({element} needle) {{ let mut list = new List<{element}>(); list.Add(needle); return list.Count; }} }}"
        );
        assert!(
            lower_project(&[
                custom,
                nested,
                NativeSource {
                    name: "Good.ys",
                    text: &text
                }
            ])
            .is_ok(),
            "{text}"
        );
    }
}

#[test]
fn dictionary_storage_does_not_require_value_hash_or_equality() {
    let custom = "public record Custom(i32 Value) { public readonly i32 HashCode() => 5; }";
    let nested = "public record Nested(Custom Key);";
    let storage = r#"public sealed class Storage {
        public static i32 Run() {
            let mut first = new Dictionary<i32,Custom>();
            let mut second = new Dictionary<i32,Nested>();
            first.Add(1, new Custom(17));
            second.Add(2, new Nested(new Custom(25)));
            return first[1].Value + second[2].Key.Value;
        }
    }"#;
    let code = lower_project(&[
        NativeSource {
            name: "Custom.ys",
            text: custom,
        },
        NativeSource {
            name: "Nested.ys",
            text: nested,
        },
        NativeSource {
            name: "Storage.ys",
            text: storage,
        },
    ])
    .unwrap()
    .code;
    assert!(!code.contains("impl ::std::hash::Hash for YsCustom"));
    assert!(!code.contains("impl ::std::hash::Hash for YsNested"));
    let work =
        std::env::temp_dir().join(format!("yog-native-nonhash-values-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let path = work.join("probe.rs");
    std::fs::write(
        &path,
        format!("{code}\nfn main() {{ assert_eq!(YsStorage::ys_Run(), 42); }}"),
    )
    .unwrap();
    for optimization in ["0", "3"] {
        let binary = work.join(format!("probe-{optimization}"));
        let compile = Command::new("rustc")
            .arg("--edition=2024")
            .args(["-C", &format!("opt-level={optimization}")])
            .arg(&path)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            compile.status.success(),
            "{}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let run = Command::new(binary).output().unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    std::fs::remove_dir_all(work).unwrap();
    let Some(result) = support::run(
        &[
            ("Custom.ys", custom),
            ("Nested.ys", nested),
            ("Storage.ys", storage),
        ],
        "t.StorageScript.Storage.Run() == 42 ? \"PASS\" : \"FAIL\"",
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
