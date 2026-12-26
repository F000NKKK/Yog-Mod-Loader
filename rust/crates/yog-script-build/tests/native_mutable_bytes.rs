mod support;

use std::process::Command;
use yog_script_build::native::lower;

const SOURCE: &str = include_str!("fixtures/native_classes/ByteBuffer.ys");

#[test]
fn byte_slice_writes_preserve_the_host_allocation() {
    let output = lower("ByteBuffer.ys", SOURCE).unwrap().code;
    assert!(output.contains("&mut [u8]"));
    assert!(output.contains("&mut [i32]"));
    assert!(output.contains("&mut *v_pixels"));
    assert_eq!(
        output.matches("for &v_value in (v_values).iter()").count(),
        2
    );
    let dir = std::env::temp_dir().join(format!("yog-native-bytes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    std::fs::write(
        &source,
        format!(
            "{output}\n{}",
            include_str!("fixtures/native_classes/byte-buffer-driver.rs.txt")
        ),
    )
    .unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let built = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}\n{output}",
            String::from_utf8_lossy(&built.stderr)
        );
        let run = Command::new(&exe).output().unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn mutable_bytes_match_real_jvm_for_all_byte_values() {
    let Some(result) = support::run(
        &[("ByteBuffer.ys", SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
        var model = new t.ByteBufferScript.ByteBuffer();
        if (t.ByteBufferScript.ByteBuffer.Maximum() != 255 || !java.util.Arrays.equals(model.Build(new int[]{0,128,255,7}), new int[]{0,128,255,7,0,128,255,7})) return "owned ref";
        for (int value = 0; value < 256; value++) {
            var pixels = new int[12];
            pixels[0] = 77; pixels[11] = 91;
            var cell = new dev.yog.script.Ref<int[]>(pixels);
            model.PaintPair(cell, 2, new int[]{value, 255-value, 128, 255});
            if (cell.value != pixels || pixels[0] != 77 || pixels[11] != 91) return "identity";
            if (!java.util.Arrays.equals(pixels, new int[]{77,0,value,255-value,128,255,value,255-value,128,255,0,91})) return "contents";
            if (t.ByteBufferScript.ByteBuffer.Read(pixels, 2) != value) return "read";
            if (!java.util.Arrays.equals(t.ByteBufferScript.ByteBuffer.Make(value), new int[]{0,value,0,0})) return "new";
        }
        // The slow path must retain the exact successful prefix on invalid bounds.
        for (int length = 0; length <= 8; length++) {
            for (int colorLength = 0; colorLength <= 4; colorLength++) {
                for (int offset : new int[]{-2,-1,0,1,2,3,4,5,6,7,8,Integer.MAX_VALUE}) {
                    var color = java.util.Arrays.copyOf(new int[]{3,128,255,41}, colorLength);
                    var pixels = new int[length];
                    java.util.Arrays.fill(pixels, 127);
                    var expected = pixels.clone();
                    boolean fails = false;
                    for (int k = 0; k < 4; k++) {
                        int index = offset + k;
                        if (k >= color.length || index < 0 || index >= expected.length) { fails = true; break; }
                        expected[index] = color[k];
                    }
                    boolean threw = false;
                    try { model.Paint(new dev.yog.script.Ref<int[]>(pixels), offset, color); }
                    catch (RuntimeException error) { threw = true; }
                    if (threw != fails || !java.util.Arrays.equals(pixels, expected)) return "partial write";
                }
            }
        }
        var every = java.util.stream.IntStream.range(0, 256).toArray();
        for (int stop = 0; stop < 256; stop++) {
            for (int skip : new int[]{0,7,128,255}) {
                int expected = stop - (skip < stop ? 1 : 0);
                if (t.ByteBufferScript.ByteBuffer.CountUntil(every, skip, stop) != expected) return "byte foreach control";
            }
            if (t.ByteBufferScript.ByteBuffer.Last(java.util.Arrays.copyOf(every, stop+1)) != stop) return "byte foreach type";
        }
        if (t.ByteBufferScript.ByteBuffer.CountUntil(new int[0], 0, 255) != 0
            || t.ByteBufferScript.ByteBuffer.Last(new int[0]) != 0) return "empty";
        var values = new int[]{Integer.MAX_VALUE, -1};
        var cell = new dev.yog.script.Ref<int[]>(values);
        t.ByteBufferScript.ByteBuffer.Increment(cell);
        if(cell.value != values || values[0] != Integer.MIN_VALUE || values[1] != 0) return "increment";
        model.EffectfulSet(cell, 0, 3);
        if (model.Effects() != 12) return "set order";
        model.EffectfulAdd(cell, 0, 4);
        if (model.Effects() != 1212 || values[0] != 7) return "add order";
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn mutable_arrays_reject_rebinding_escape_and_wire_contract_changes() {
    for source in [
        "public sealed class Bad { public void Run(ref u8[] pixels) { pixels = new u8[3]; } }",
        "public sealed class Bad { public u8[] Run(ref u8[] pixels) => pixels; }",
        "public sealed class Bad { private u8[] _pixels = new u8[0]; public void Run(ref u8[] pixels) { _pixels = move pixels; } }",
        "public sealed class Bad { public void Run(in u8[] pixels, u8 value) { pixels[0] = value; } }",
        "public sealed class Bad { public void Run(ref u8 value) { value = 2u8; } }",
        "public sealed class Bad { public void Touch(ref u8[] pixels, in u8[] other) { pixels[0] = other[0]; } public void Run(ref u8[] pixels) { Touch(ref pixels, in pixels); } }",
        "public sealed class Bad { public void Run(ref u8[] pixels) { foreach (let value in pixels) { } } }",
        "public sealed class Bad { public void Run(in u8[] pixels) { foreach (let mut value in pixels) { value = 0u8; } } }",
        "public sealed class Bad { public void Run(in u8[] pixels) { foreach (i32 value in pixels) { } } }",
        "public sealed class Bad { public void Run(in List<u8> pixels) { foreach (let mut value in pixels) { value = 0u8; } } }",
        "public sealed class Bad { public Bad(ref u8[] pixels) { pixels[0] = 1u8; } }",
        "using Yog.Native; mod Bad { [Provide(\"test:bytes\")] static u8[] Run(u8[] pixels) => pixels; }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}
