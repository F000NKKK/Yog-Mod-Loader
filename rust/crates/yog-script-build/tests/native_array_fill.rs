//! In-place Array.Fill and Clear on the same real native/JVM scalar arrays.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public sealed class ArrayFillProbe {
    private i32[] _words;
    private i32 _sentinel = -73;
    public ArrayFillProbe(i32 count) { _words = new i32[count]; }
    public void Fill(i32 value) { Array.Fill(ref _words, value); }
    public void Mark() { Array.Fill(ref this._words, _sentinel); }
    public void Clear() { Array.Clear(ref this._words); }
    public readonly i32 At(i32 at) => _words[at];
    public static void Bytes(ref u8[] array, u8 value) { Array.Fill(ref array, value); }
    public static void Longs(ref i64[] array, i64 value) { Array.Fill(ref array, value); }
    public static void Floats(ref f32[] array, f32 value) { Array.Fill(ref array, value); }
    public static void Doubles(ref f64[] array) { Array.Clear(ref array); }
    public static void FillDoubles(ref f64[] array, f64 value) { Array.Fill(ref array, value); }
    public static void Flags(ref bool[] array, bool value) { Array.Fill(ref array, value); }
    public static void ClearFloats(ref f32[] array) { Array.Clear(ref array); }
    public static i32[] Owned(i32 length, i32 value) {
        let mut array = new i32[length];
        Array.Fill(ref array, value);
        return array;
    }
}
"#;

#[test]
fn native_fill_and_clear_keep_existing_storage_and_scalar_bits() {
    let code = lower("ArrayFillProbe.ys", SOURCE)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert_eq!(code.matches("array.fill(value)").count(), 11, "{code}");
    assert!(!code.contains(".to_vec()"), "{code}");
    let work = std::env::temp_dir().join(format!("yog-array-fill-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(&input, format!(r#"{code}
use std::alloc::{{GlobalAlloc, Layout, System}};
use std::sync::atomic::{{AtomicUsize, Ordering}};
struct CountingAllocator;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for CountingAllocator {{
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {{
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe {{System.alloc(layout)}}
    }}
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {{unsafe {{System.dealloc(pointer,layout)}}}}
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {{
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe {{System.realloc(pointer,layout,size)}}
    }}
}}
#[global_allocator]
static ALLOCATOR: CountingAllocator=CountingAllocator;
fn main() {{
    for len in 0..=256 {{
        let mut owner=YsArrayFillProbe::new(len);
        let address=owner.f__words.as_ptr();
        let before=ALLOCATIONS.load(Ordering::Relaxed);
        for value in [i32::MIN,-73,0,43,i32::MAX] {{
            owner.ys_Fill(value);
            for i in 0..len {{assert_eq!(owner.ys_At(i),value);}}
            owner.ys_Mark();
            for i in 0..len {{assert_eq!(owner.ys_At(i),-73);}}
            owner.ys_Clear();
            for i in 0..len {{assert_eq!(owner.ys_At(i),0);}}
        }}
        assert_eq!(ALLOCATIONS.load(Ordering::Relaxed),before);
        assert_eq!(owner.f__words.as_ptr(),address);
    }}
    let mut bytes=[0u8;37];
    let address=bytes.as_ptr();
    let before=ALLOCATIONS.load(Ordering::Relaxed);
    for value in 0..=u8::MAX {{
        YsArrayFillProbe::ys_Bytes(&mut bytes,value);
        assert_eq!(bytes,[value;37]);
    }}
    assert_eq!(bytes.as_ptr(),address);
    let mut longs=[0i64;9];
    for value in [i64::MIN,-1,0,i64::MAX] {{
        YsArrayFillProbe::ys_Longs(&mut longs,value); assert_eq!(longs,[value;9]);
    }}
    let mut floats=[1f32;17];
    for value in [f32::from_bits(0x7fc00100),-0.0,0.0,f32::INFINITY,f32::NEG_INFINITY,f32::MIN_POSITIVE] {{
        YsArrayFillProbe::ys_Floats(&mut floats,value);
        assert!(floats.iter().all(|v|v.to_bits()==value.to_bits()));
        YsArrayFillProbe::ys_ClearFloats(&mut floats);
        assert!(floats.iter().all(|v|v.to_bits()==0));
    }}
    let mut doubles=[-0.0f64,f64::NAN,f64::NEG_INFINITY];
    for value in [f64::from_bits(0x7ff8000000000100),-0.0,0.0,f64::INFINITY,f64::NEG_INFINITY,f64::MIN_POSITIVE] {{
        YsArrayFillProbe::ys_FillDoubles(&mut doubles,value);
        assert!(doubles.iter().all(|v|v.to_bits()==value.to_bits()));
        YsArrayFillProbe::ys_Doubles(&mut doubles);
        assert!(doubles.iter().all(|v|v.to_bits()==0));
    }}
    let mut flags=[false;13];
    for value in [true,false] {{YsArrayFillProbe::ys_Flags(&mut flags,value); assert_eq!(flags,[value;13]);}}
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed),before);
    assert_eq!(YsArrayFillProbe::ys_Owned(3,19),[19,19,19]);
}}
"#)).unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for optimization in ["0", "3"] {
        let exe = work.join(format!(
            "probe-{optimization}{}",
            std::env::consts::EXE_SUFFIX
        ));
        let build = Command::new(&rustc)
            .args([
                "--edition=2024",
                "-D",
                "warnings",
                "-C",
                &format!("opt-level={optimization}"),
            ])
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&build.stderr)
        );
        let output = Command::new(&exe).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn jvm_fill_and_clear_match_native_scalar_values() {
    let Some(result) = support::run(
        &[("ArrayFillProbe.ys", SOURCE)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for(int len=0;len<=256;len++) {
                var owner=new t.ArrayFillProbeScript.ArrayFillProbe(len);
                for(int value:new int[]{Integer.MIN_VALUE,-73,0,43,Integer.MAX_VALUE}) {
                    owner.Fill(value); for(int i=0;i<len;i++) if(owner.At(i)!=value) throw new AssertionError();
                    owner.Mark(); for(int i=0;i<len;i++) if(owner.At(i)!=-73) throw new AssertionError();
                    owner.Clear(); for(int i=0;i<len;i++) if(owner.At(i)!=0) throw new AssertionError();
                }
            }
            int[] bytes=new int[37]; var byteRef=new dev.yog.script.Ref<>(bytes);
            for(int value=0;value<=255;value++) {
                t.ArrayFillProbeScript.ArrayFillProbe.Bytes(byteRef,value);
                if(byteRef.value!=bytes) throw new AssertionError();
                for(int b:bytes) if(b!=value) throw new AssertionError();
            }
            long[] longs=new long[9]; var longRef=new dev.yog.script.Ref<>(longs);
            for(long value:new long[]{Long.MIN_VALUE,-1,0,Long.MAX_VALUE}) {
                t.ArrayFillProbeScript.ArrayFillProbe.Longs(longRef,value);
                if(longRef.value!=longs) throw new AssertionError();
                for(long v:longs) if(v!=value) throw new AssertionError();
            }
            float[] floats=new float[17]; var floatRef=new dev.yog.script.Ref<>(floats);
            for(float value:new float[]{Float.intBitsToFloat(0x7fc00100),-0.0f,0f,Float.POSITIVE_INFINITY,Float.NEGATIVE_INFINITY,Float.MIN_NORMAL}) {
                t.ArrayFillProbeScript.ArrayFillProbe.Floats(floatRef,value);
                if(floatRef.value!=floats) throw new AssertionError();
                for(float f:floats) if(Float.floatToRawIntBits(f)!=Float.floatToRawIntBits(value)) throw new AssertionError();
                t.ArrayFillProbeScript.ArrayFillProbe.ClearFloats(floatRef);
                for(float f:floats) if(Float.floatToRawIntBits(f)!=0) throw new AssertionError();
            }
            double[] doubles={-0.0,Double.NaN,Double.NEGATIVE_INFINITY};
            var doubleRef = new dev.yog.script.Ref<>(doubles);
            for(double value:new double[]{Double.longBitsToDouble(0x7ff8000000000100L),-0.0,0.0,Double.POSITIVE_INFINITY,Double.NEGATIVE_INFINITY,Double.MIN_NORMAL}) {
                t.ArrayFillProbeScript.ArrayFillProbe.FillDoubles(doubleRef,value);
                if(doubleRef.value!=doubles) throw new AssertionError();
                for(double d:doubles) if(Double.doubleToRawLongBits(d)!=Double.doubleToRawLongBits(value)) throw new AssertionError();
                t.ArrayFillProbeScript.ArrayFillProbe.Doubles(doubleRef);
                for(double d:doubles) if(Double.doubleToRawLongBits(d)!=0) throw new AssertionError();
            }
            boolean[] flags=new boolean[13];
            for(boolean value:new boolean[]{true,false}) {
                t.ArrayFillProbeScript.ArrayFillProbe.Flags(new dev.yog.script.Ref<>(flags),value);
                for(boolean f:flags) if(f!=value) throw new AssertionError();
            }
            if(!java.util.Arrays.equals(t.ArrayFillProbeScript.ArrayFillProbe.Owned(3,19),new int[]{19,19,19})) throw new AssertionError();
            return "array-fill-ok";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result.trim(), "array-fill-ok");
}

#[test]
fn native_fill_does_not_grant_general_field_refs_or_mutate_readonly_storage() {
    for source in [
        "public sealed class Bad { private i32[] _x = new i32[2]; public readonly void Mutate() { Array.Clear(ref _x); } }",
        "public sealed class Bad { private readonly i32[] _x = new i32[2]; public void Mutate() { Array.Fill(ref _x, 1); } }",
        "public sealed class Bad { public static void Mutate(in i32[] x) { Array.Clear(ref x); } }",
        "public sealed class Bad { private i32[] _x = new i32[2]; public void Mutate() { Array.Fill(ref _x, Replace()); } private i32 Replace() { let x = new i32[3]; _x = move x; return 7; } }",
        "public sealed class Bad { private i32[] _x = new i32[2]; public void Mutate() { Other(ref _x); } private void Other(ref i32[] x) { x[0] = 9; } }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
    let shadow = "public static class Array { public static void Clear(ref i32[] x) { x[0] = 17; } } public sealed class Probe { public static void Run(ref i32[] x) { Array.Clear(ref x); } }";
    if let Ok(code) = lower("Probe.ys", shadow) {
        assert!(!code.code.contains("array.fill(value)"), "{}", code.code);
    }
}
