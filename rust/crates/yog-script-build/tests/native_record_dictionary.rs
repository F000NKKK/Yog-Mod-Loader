//! Native Dictionary record keys use generated Eq and canonical internal
//! hashing, with the same observable lookup behavior as JVM records.
mod support;
use std::process::Command;
use yog_script_build::native::{NativeSource, lower_project};

const COORDINATE: &str = include_str!("fixtures/native_record_lists/Coordinate.ys");
const SAMPLE: &str = include_str!("fixtures/native_record_lists/Sample.ys");
const FLOAT_SAMPLE: &str = include_str!("fixtures/native_record_lists/FloatSample.ys");
const DICTIONARY: &str = include_str!("fixtures/native_record_lists/RecordDictionary.ys");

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
            name: "RecordDictionary.ys",
            text: DICTIONARY,
        },
    ]
}

#[test]
fn native_generated_record_hash_and_dictionary() {
    let code = lower_project(&sources()).unwrap().code;
    assert!(code.contains("::std::collections::HashMap<YsFloatSample, i64>"));
    assert!(code.contains("impl ::std::hash::Hash for YsFloatSample"));
    assert!(code.contains("0x7fc00000u32"));
    assert!(!code.contains("Box<"));
    let work = std::env::temp_dir().join(format!(
        "yog-native-record-dictionary-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&work).unwrap();
    let path = work.join("probe.rs");
    std::fs::write(&path, format!(r#"{code}
fn hash(value: &YsFloatSample) -> u64 {{
    use std::hash::{{DefaultHasher, Hash, Hasher}};
    let mut state = DefaultHasher::new();
    value.hash(&mut state);
    state.finish()
}}
fn main() {{
    let sample=YsSample::new(YsCoordinate::new(1,2),3);
    let different=YsSample::new(YsCoordinate::new(2,1),3);
    let first=YsFloatSample::new(sample,f32::from_bits(0x7fc00001));
    let equal=YsFloatSample::new(YsSample::new(YsCoordinate::new(1,2),3),f32::from_bits(0xffc00002));
    let positive=YsFloatSample::new(sample,0.0);
    let negative=YsFloatSample::new(sample,-0.0);
    let distinct=YsFloatSample::new(different,f32::from_bits(0x7fc00001));
    assert_eq!(hash(&first),hash(&equal));
    let mut map=YsRecordDictionary::new();
    assert!(map.ys_TryPut(first,10));
    assert!(!map.ys_TryPut(equal,20));
    assert!(map.ys_Has(equal));
    assert_eq!(map.ys_Read(equal),10);
    map.ys_Put(equal,30);
    assert_eq!(map.ys_Read(first),30);
    assert!(map.ys_TryPut(positive,40));
    assert!(map.ys_TryPut(negative,50));
    assert!(map.ys_TryPut(distinct,60));
    assert_eq!(map.ys_Count(),4);
    assert_eq!(map.ys_Calls(),6);
    assert_eq!(map.ys_Get(positive,-1),40);
    assert_eq!(map.ys_Get(negative,-1),50);
    assert_eq!(map.ys_Get(distinct,-1),60);
    assert!(map.ys_Remove(equal) && !map.ys_Has(first));
    assert_eq!(map.ys_Get(first,-1),-1);
    assert_eq!(map.ys_Lookup(negative,-1),50);
    assert!(map.ys_Missing(equal));
    assert_eq!(map.ys_Calls(),8);
    let independent=YsRecordDictionary::new();
    assert!(!independent.ys_Has(negative));
    assert!(YsRecordDictionary::ys_Local(first,equal,distinct));
    assert!(std::panic::catch_unwind(||YsRecordDictionary::ys_Duplicate(first,equal)).is_err());
    map.ys_Clear();
    assert_eq!(map.ys_Count(),0);
    // Canonical hashing holds for arbitrary distinct NaN payloads/signs.
    for bits in 1..8192u32 {{
        let a=YsFloatSample::new(sample,f32::from_bits(0x7f800000 | bits));
        let b=YsFloatSample::new(sample,f32::from_bits(0xffc00000 | bits));
        assert_eq!(hash(&a),hash(&b));
        assert!(map.ys_TryPut(a,1) || map.ys_Has(b));
        assert!(map.ys_Has(b));
    }}
    assert_eq!(map.ys_Count(),1);
    assert_eq!(equal.ys_Value().to_bits(),0xffc00002);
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
        assert!(Command::new(&exe).output().unwrap().status.success());
    }
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn record_dictionary_matches_actual_jvm() {
    let Some(result) = support::run(
        &[
            ("Coordinate.ys", COORDINATE),
            ("Sample.ys", SAMPLE),
            ("FloatSample.ys", FLOAT_SAMPLE),
            ("RecordDictionary.ys", DICTIONARY),
        ],
        r#"((java.util.function.Supplier<String>) () -> {
        var sample=new t.SampleScript.Sample(new t.CoordinateScript.Coordinate(1,2),3);
        var different=new t.SampleScript.Sample(new t.CoordinateScript.Coordinate(2,1),3);
        var first=new t.FloatSampleScript.FloatSample(sample,Float.intBitsToFloat(0x7fc00001));
        var equal=new t.FloatSampleScript.FloatSample(new t.SampleScript.Sample(new t.CoordinateScript.Coordinate(1,2),3),Float.intBitsToFloat(0xffc00002));
        var positive=new t.FloatSampleScript.FloatSample(sample,0.0f);
        var negative=new t.FloatSampleScript.FloatSample(sample,-0.0f);
        var distinct=new t.FloatSampleScript.FloatSample(different,Float.intBitsToFloat(0x7fc00001));
        if (first.hashCode()!=equal.hashCode()) return "hash";
        var map=new t.RecordDictionaryScript.RecordDictionary();
        if (!map.TryPut(first,10L)||map.TryPut(equal,20L)||!map.Has(equal)||map.Read(equal)!=10L) return "lookup";
        map.Put(equal,30L);
        if (map.Read(first)!=30L||!map.TryPut(positive,40L)||!map.TryPut(negative,50L)||!map.TryPut(distinct,60L)) return "insert";
        if (map.Count()!=4||map.Calls()!=6||map.Get(positive,-1L)!=40L||map.Get(negative,-1L)!=50L||map.Get(distinct,-1L)!=60L) return "zero/effects";
        if (!map.Remove(equal)||map.Has(first)||map.Get(first,-1L)!=-1L) return "remove";
        if(map.Lookup(negative,-1L)!=50L||!map.Missing(equal)||map.Calls()!=8) return "nullable/effects";
        if (new t.RecordDictionaryScript.RecordDictionary().Has(negative)) return "aliased";
        if (!t.RecordDictionaryScript.RecordDictionary.Local(first,equal,distinct)) return "local";
        try { t.RecordDictionaryScript.RecordDictionary.Duplicate(first,equal); return "duplicate accepted"; } catch (IllegalArgumentException ex) {}
        map.Clear(); if(map.Count()!=0) return "clear";
        for(int bits=1;bits<8192;bits++) {
            var firstPayload=new t.FloatSampleScript.FloatSample(sample,Float.intBitsToFloat(0x7f800000|bits));
            var secondPayload=new t.FloatSampleScript.FloatSample(sample,Float.intBitsToFloat(0xffc00000|bits));
            if(firstPayload.hashCode()!=secondPayload.hashCode()||(!map.TryPut(firstPayload,1L)&&!map.Has(secondPayload))||!map.Has(secondPayload)) return "NaN";
        }
        return map.Count()==1 && Float.floatToRawIntBits(equal.Value())==0xffc00002 ? "PASS" : "mutation";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn record_dictionary_rejects_unproven_key_and_order_observation() {
    let records = sources();
    for text in [
        "public sealed class Bad { public i32 Run(in Dictionary<FloatSample,i32> map) => map.Count; }",
        "public sealed class Bad { public i32 Run(FloatSample key) { let d = new Dictionary<FloatSample,i32>(); foreach (let k in d.Keys) { return 1; } return 0; } }",
        "public sealed class Bad { public Dictionary<FloatSample,i32> Run() => new Dictionary<FloatSample,i32>(); }",
        "public sealed class Bad { public i32 Run() { let mut d = new Dictionary<FloatSample,FloatSample>(); return d.Count; } }",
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
    let records_only = lower_project(&[custom, nested]).unwrap().code;
    assert!(!records_only.contains("impl ::std::hash::Hash for YsCustom"));
    assert!(!records_only.contains("impl ::std::hash::Hash for YsNested"));
    for (name, key) in [("Bad.ys", "Custom"), ("Bad.ys", "Nested")] {
        let text = format!(
            "public sealed class Bad {{ public static i32 Run() {{ let d = new Dictionary<{key},i32>(); return d.Count; }} }}"
        );
        assert!(lower_project(&[custom, nested, NativeSource { name, text: &text }]).is_err());
    }
}
