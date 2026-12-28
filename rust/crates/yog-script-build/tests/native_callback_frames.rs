//! Synchronous native callbacks return owned primitive reply arrays.
mod support;
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public sealed class FrameReplay {
    public readonly i32[] Run(Func<i32,i32[]> replay, i32 budget) {
        return replay(budget);
    }
    public readonly i32[] Edit(Func<i32,i32[]> replay, i32 budget) {
        let mut result = replay.Invoke(budget);
        if (result.Length > 0) { result[0] += 1; }
        return result;
    }
}
"#;

#[test]
fn frame_callback_native_owns_reply_without_copy() {
    let code = lower("FrameReplay.ys", SOURCE)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("FnMut(i32) -> Vec<i32>"), "{code}");
    assert!(
        !code.contains(".to_vec()") && !code.contains(".clone()"),
        "{code}"
    );
    let directory =
        std::env::temp_dir().join(format!("yog-callback-frames-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let replay = YsFrameReplay::new();
    for budget in 0..1024 {{
        let mut words = vec![budget, budget ^ 7];
        let address = words.as_ptr() as usize;
        let result = replay.ys_Run(|wanted| {{
            assert_eq!(wanted, budget);
            std::mem::take(&mut words)
        }}, budget);
        assert_eq!(result, [budget, budget ^ 7]);
        assert_eq!(result.as_ptr() as usize, address);
    }}
    let edited = replay.ys_Edit(|_| vec![5, 6], 7);
    assert_eq!(edited, [6, 6]);
    assert!(replay.ys_Edit(|_| vec![], 0).is_empty());
}}
"#
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let binary = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let result = std::process::Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(
            std::process::Command::new(&binary)
                .status()
                .unwrap()
                .success()
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn frame_callback_real_jvm_preserves_reply_identity() {
    let Some(result) = support::run(
        &[("FrameReplay.ys", SOURCE)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            var replay = new t.FrameReplayScript.FrameReplay();
            for (int budget=0; budget<1024; budget++) {
                final int b = budget;
                int[] words = {b, b^7};
                int[] result = replay.Run(wanted -> {
                    if(wanted!=b) throw new AssertionError("budget");
                    return words;
                }, b);
                if(result!=words) return "copy";
            }
            int[] edited = {5,6};
            if(replay.Edit(budget -> edited, 7)!=edited || edited[0]!=6)
                return "edit";
            if(replay.Edit(budget -> new int[0], 0).length!=0) return "empty";
            return "PASS";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn mutable_or_unproven_callback_collection_contracts_remain_rejected() {
    for source in [
        "public sealed class Bad { public readonly void Send(Action<i32[]> callback) {} }",
        "public sealed class Bad { public readonly void Send(Action<List<i32>> callback) {} }",
        "public sealed class Bad { public readonly i32[][] Send(Func<i32[][]> callback) => callback(); }",
        "public sealed class Bad { public readonly void Leak(Action<IReadOnlyList<i32>> callback) { let other = callback; } }",
        "mod Bad { [Provide(\"bad:frame\")] public static i32[] Send(Func<i32[]> callback) => callback(); }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}
