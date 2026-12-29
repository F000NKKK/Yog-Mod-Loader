//! The same checked Array.Copy API on native slices and real JVM arrays.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public sealed class ArrayCopyProbe {
    public static void CopyBytes(in u8[] source, i32 from, ref u8[] destination, i32 to, i32 count) {
        Array.Copy(in source, from, ref destination, to, count);
    }
    public static void CopyInts(in i32[] source, ref i32[] destination, i32 count) {
        Array.Copy(in source, ref destination, count);
    }
    public static void CopyFloats(in f32[] source, i32 from, ref f32[] destination, i32 to, i32 count) {
        Array.Copy(in source, from, ref destination, to, count);
    }
    public static void CopyLongs(in i64[] source, i32 from, ref i64[] destination, i32 to, i32 count) {
        Array.Copy(in source, from, ref destination, to, count);
    }
}
"#;

#[test]
fn native_copy_ranges_are_checked_before_writing_and_never_allocate() {
    let generated = lower("ArrayCopyProbe.ys", SOURCE).unwrap_or_else(|e| panic!("{e:#?}"));
    let code = generated.code;
    assert_eq!(code.matches("copy_from_slice").count(), 4, "{code}");
    assert!(!code.contains(".to_vec()"), "{code}");
    let root = std::env::temp_dir().join(format!("yog-array-copy-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let input = root.join("probe.rs");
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
    let source: [u8;32] = std::array::from_fn(|i| (i*37) as u8);
    let before=ALLOCATIONS.load(Ordering::Relaxed);
    for from in 0..=32 {{ for to in 0..=32 {{ for n in 0..=(32-from).min(32-to) {{
        let mut actual=[0xA5;32];
        let mut expected=actual;
        expected[to..to+n].copy_from_slice(&source[from..from+n]);
        YsArrayCopyProbe::ys_CopyBytes(&source,from as i32,&mut actual,to as i32,n as i32);
        assert_eq!(actual, expected);
    }} }} }}
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed),before);
    let mut ints=[0;5];
    YsArrayCopyProbe::ys_CopyInts(&[i32::MIN, 3, 5, i32::MAX],&mut ints,4);
    assert_eq!(ints,[i32::MIN,3,5,i32::MAX,0]);
    let mut longs=[0;5];
    let source=[0, i64::MIN, -1, 42];
    YsArrayCopyProbe::ys_CopyLongs(&source,1,&mut longs,2,2);
    assert_eq!(longs,[0,0,i64::MIN,-1,0]);
    let source=[-0.0, f32::from_bits(0x7fc00100), f32::INFINITY, f32::MIN_POSITIVE];
    let mut floats=[0.0;5];
    YsArrayCopyProbe::ys_CopyFloats(&source,0,&mut floats,1,4);
    assert_eq!(floats[1..].iter().map(|x|x.to_bits()).collect::<Vec<_>>(),source.iter().map(|x|x.to_bits()).collect::<Vec<_>>());
    for (from,to,count) in [(-1,0,1),(0,-1,1),(0,0,-1),(33,0,0),(0,33,0),(31,0,2),(0,31,2),(i32::MAX,i32::MAX,i32::MAX)] {{
        let mut actual=[42;32];
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(||YsArrayCopyProbe::ys_CopyBytes(&[1;32],from,&mut actual,to,count))).is_err());
        assert_eq!(actual,[42;32]);
    }}
}}
"#)).unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for optimization in ["0", "3"] {
        let exe = root.join(format!(
            "probe-{optimization}{}",
            std::env::consts::EXE_SUFFIX
        ));
        let output = Command::new(&rustc)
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
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output = Command::new(exe).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn jvm_copy_preserves_bytes_and_checks_both_ranges() {
    let Some(result) = support::run(
        &[("ArrayCopyProbe.ys", SOURCE)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            int[] source = new int[32];
            for(int i=0;i<32;i++) source[i]=(i*37)&255;
            for(int from=0;from<=32;from++) for(int to=0;to<=32;to++) for(int n=0;n<=java.lang.Math.min(32-from,32-to);n++) {
                int[] actual=new int[32]; java.util.Arrays.fill(actual,0xa5);
                int[] expected=actual.clone();
                System.arraycopy(source,from,expected,to,n);
                t.ArrayCopyProbeScript.ArrayCopyProbe.CopyBytes(source,from,new dev.yog.script.Ref<>(actual),to,n);
                if(!java.util.Arrays.equals(actual,expected)) throw new AssertionError();
            }
            int[] ints=new int[5];
            t.ArrayCopyProbeScript.ArrayCopyProbe.CopyInts(new int[]{Integer.MIN_VALUE,3,5,Integer.MAX_VALUE},new dev.yog.script.Ref<>(ints),4);
            if(!java.util.Arrays.equals(ints,new int[]{Integer.MIN_VALUE,3,5,Integer.MAX_VALUE,0})) throw new AssertionError();
            long[] unsigned=new long[5];
            t.ArrayCopyProbeScript.ArrayCopyProbe.CopyLongs(new long[]{0,Long.MIN_VALUE,-1,42},1,new dev.yog.script.Ref<>(unsigned),2,2);
            if(!java.util.Arrays.equals(unsigned,new long[]{0,0,Long.MIN_VALUE,-1,0})) throw new AssertionError();
            float[] floats=new float[5];
            float[] edge={-0f,Float.intBitsToFloat(0x7fc00100),Float.POSITIVE_INFINITY,Float.MIN_NORMAL};
            t.ArrayCopyProbeScript.ArrayCopyProbe.CopyFloats(edge,0,new dev.yog.script.Ref<>(floats),1,4);
            for(int i=0;i<4;i++) if(Float.floatToRawIntBits(edge[i])!=Float.floatToRawIntBits(floats[i+1])) throw new AssertionError();
            int[][] invalid={{-1,0,1},{0,-1,1},{0,0,-1},{33,0,0},{0,33,0},{31,0,2},{0,31,2},{Integer.MAX_VALUE,Integer.MAX_VALUE,Integer.MAX_VALUE}};
            for(int[] range:invalid) {
                int[] actual=new int[32]; java.util.Arrays.fill(actual,42);
                try { t.ArrayCopyProbeScript.ArrayCopyProbe.CopyBytes(source,range[0],new dev.yog.script.Ref<>(actual),range[1],range[2]); throw new AssertionError(); }
                catch(IndexOutOfBoundsException expected) { }
                for(int b:actual) if(b!=42) throw new AssertionError();
            }
            return "range-copy-ok";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result.trim(), "range-copy-ok");
}

#[test]
fn native_copy_rejects_aliasing_and_does_not_capture_authored_array_classes() {
    let alias = r#"
public sealed class ArrayCopyProbe {
    public static void Alias(ref u8[] values) {
        Array.Copy(in values, 0, ref values, 1, 2);
    }
}
"#;
    assert!(lower("ArrayCopyProbe.ys", alias).is_err());
    let shadow = r#"
public static class Array {
    public static void Copy(in u8[] source, i32 from, ref u8[] destination, i32 to, i32 length) {
        destination[to] = 17u8;
    }
}
public sealed class ArrayCopyProbe {
    public static void Invoke(in u8[] source, ref u8[] destination) {
        Array.Copy(in source, 0, ref destination, 0, 1);
    }
}
"#;
    if let Ok(code) = lower("ArrayCopyProbe.ys", shadow) {
        assert!(!code.code.contains("copy_from_slice"), "{}", code.code);
    }
}
