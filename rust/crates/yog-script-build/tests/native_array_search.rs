//! Exact binary search on native integral slices and primitive JVM arrays.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public sealed class ArraySearchProbe {
    private i32[] _words;
    public ArraySearchProbe() { _words = new i32[6]; }
    public void Initialize() {
        _words[0] = -3; _words[1] = -1; _words[2] = -1; _words[5] = 7;
    }
    public readonly i32 Field(i32 value) => Array.BinarySearch(in _words, value);
    public readonly i32 Explicit(i32 value) => Array.BinarySearch(in this._words, value);
    public static i32 Ints(in i32[] array, i32 value) => Array.BinarySearch(in array, value);
    public static i32 Longs(in i64[] array, i64 value) => Array.BinarySearch(in array, value);
    public static i32 Bytes(in u8[] array, u8 value) => Array.BinarySearch(in array, value);
}
"#;

#[test]
fn native_search_preserves_jvm_midpoint_and_complement_without_allocation() {
    let code = lower("ArraySearchProbe.ys", SOURCE).unwrap().code;
    assert_eq!(code.matches("high - low - 1").count(), 5, "{code}");
    assert!(!code.contains(".to_vec()"), "{code}");
    let work = std::env::temp_dir().join(format!("yog-array-search-{}", std::process::id()));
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
fn expected<T: Ord>(array: &[T], value: T) -> i32 {{
    let mut low=0i32;
    let mut high=array.len() as i32-1;
    while low<=high {{
        let mid=((low as i64+high as i64)/2) as i32;
        if array[mid as usize] == value {{ return mid; }}
        if array[mid as usize] < value {{ low=mid+1; }} else {{ high=mid-1; }}
    }}
    !low
}}
fn main() {{
    let mut owner=YsArraySearchProbe::new();
    owner.ys_Initialize();
    let mut seed=0x594f475342494e53u64;
    let before=ALLOCATIONS.load(Ordering::Relaxed);
    for value in -10..=10 {{
        let want=expected(&[-3,-1,-1,0,0,7],value);
        assert_eq!(owner.ys_Field(value),want);
        assert_eq!(owner.ys_Explicit(value),want);
    }}
    for length in 0..=256 {{
        let mut ints=[0i32;256];
        let mut longs=[0i64;256];
        let mut bytes=[0u8;256];
        for i in 0..length {{
            seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ints[i]=match i%5 {{ 0=>i32::MIN, 1=>i32::MAX, _=>(seed>>32) as i32%39 }};
            longs[i]=match i%5 {{ 0=>i64::MIN,1=>i64::MAX,_=>seed as i64%133 }};
            bytes[i]=(seed>>32) as u8;
        }}
        let ints=&mut ints[..length]; ints.sort_unstable();
        let longs=&mut longs[..length]; longs.sort_unstable();
        let bytes=&mut bytes[..length]; bytes.sort_unstable();
        for v in (0..256).map(|v| v-128).chain([i32::MIN,i32::MAX]) {{
            assert_eq!(YsArraySearchProbe::ys_Ints(ints,v),expected(ints,v));
        }}
        for v in (-128..128).chain([i64::MIN,i64::MAX]) {{
            assert_eq!(YsArraySearchProbe::ys_Longs(longs,v),expected(longs,v));
        }}
        for v in 0..=u8::MAX {{
            assert_eq!(YsArraySearchProbe::ys_Bytes(bytes,v),expected(bytes,v));
        }}
    }}
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed),before);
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
fn jvm_primitive_search_matches_previous_array_view_exactly() {
    let Some(result) = support::run(
        &[("ArraySearchProbe.ys", SOURCE)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            var random=new java.util.Random(0x594f475342494e53L);
            var owner=new t.ArraySearchProbeScript.ArraySearchProbe();
            owner.Initialize();
            for(int value=-10;value<=10;value++) {
                int want=java.util.Arrays.binarySearch(new int[]{-3,-1,-1,0,0,7},value);
                if(owner.Field(value)!=want || owner.Explicit(value)!=want) throw new AssertionError();
            }
            for(int length=0;length<=256;length++) {
                int[] ints=new int[length], bytes=new int[length]; long[] longs=new long[length];
                for(int i=0;i<length;i++) {
                    ints[i]=i%5==0?Integer.MIN_VALUE:i%5==1?Integer.MAX_VALUE:random.nextInt()%39;
                    longs[i]=i%5==0?Long.MIN_VALUE:i%5==1?Long.MAX_VALUE:random.nextLong()%133;
                    bytes[i]=random.nextInt(256);
                }
                java.util.Arrays.sort(ints); java.util.Arrays.sort(longs); java.util.Arrays.sort(bytes);
                var intsView=dev.yog.script.host.Array.AsList(ints);
                var longsView=dev.yog.script.host.Array.AsList(longs);
                var bytesView=dev.yog.script.host.Array.AsList(bytes);
                for(int probe=0;probe<258;probe++) {
                    int i=probe==256?Integer.MIN_VALUE:probe==257?Integer.MAX_VALUE:probe-128;
                    long l=probe==256?Long.MIN_VALUE:probe==257?Long.MAX_VALUE:probe-128;
                    int wantI=dev.yog.script.collections.generic.ArrayView.binarySearch(intsView,i,dev.yog.script.collections.generic.Order.natural());
                    int wantL=dev.yog.script.collections.generic.ArrayView.binarySearch(longsView,l,dev.yog.script.collections.generic.Order.natural());
                    if(t.ArraySearchProbeScript.ArraySearchProbe.Ints(ints,i)!=wantI
                        ||t.ArraySearchProbeScript.ArraySearchProbe.Longs(longs,l)!=wantL) throw new AssertionError("signed "+length+" "+probe);
                    if(probe<256) {
                        int wantB=dev.yog.script.collections.generic.ArrayView.binarySearch(bytesView,probe,dev.yog.script.collections.generic.Order.natural());
                        if(t.ArraySearchProbeScript.ArraySearchProbe.Bytes(bytes,probe)!=wantB)throw new AssertionError("byte "+length+" "+probe);
                    }
                }
            }
            return "array-search-ok";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result.trim(), "array-search-ok");
}

#[test]
fn native_search_does_not_accept_unproven_types_or_shadowed_sdk() {
    for source in [
        "public sealed class Bad { public static i32 Search(in f32[] a, f32 x) => Array.BinarySearch(in a, x); }",
        "public sealed class Bad { private i32[] _a = new i32[2]; public i32 Search() => Array.BinarySearch(in _a, Replace()); private i32 Replace() { _a = new i32[3]; return 7; } }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
    let shadow = "public static class Array { public static i32 BinarySearch(in i32[] a,i32 v) => 17; } public sealed class Probe { public static i32 Run(in i32[] a,i32 v) => Array.BinarySearch(in a,v); }";
    if let Ok(code) = lower("Probe.ys", shadow) {
        assert!(!code.code.contains("high - low - 1"), "{}", code.code);
    }
}
