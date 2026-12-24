//! A checkpoint owns its primitive List. The same fixture runs on JVM.
use yog_script_build::native::lower;

const SOURCE: &str = include_str!("fixtures/native_collections/Checkpoint.ys");

#[test]
fn checkpoint_owns_its_list_and_detaches_snapshots() {
    let code = lower("Checkpoint.ys", SOURCE).unwrap().code;
    assert!(code.contains("f__words: Vec<i32>"));
    assert!(code.contains(".extend_from_slice("));
    assert!(code.contains(".to_vec()"));
    let work = std::env::temp_dir().join(format!(
        "yog-native-collection-fields-{}",
        std::process::id()
    ));
    std::fs::create_dir(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let mut first = YsCheckpoint::new();
    let second = YsCheckpoint::new();
    let mut input = vec![9,8];
    let third = YsCheckpoint::new_overload_1(&input);
    input[0] = 777;
    assert_eq!(third.ys_Detach(), [9,8]);
    assert!(first.ys_Complete());
    assert!(second.ys_Complete());
    let mut words = vec![3,4];
    first.ys_WriteArray(&words);
    words[0] = 9;
    first.ys_Write(8);
    first.ys_ReplaceWord(2,7);
    let mut detached = first.ys_Detach();
    detached[1] = 99;
    assert_eq!(first.ys_Detach(), [2,3,7,8]);
    assert!(second.ys_Detach().is_empty());
    assert!(first.ys_Match(2));
    assert_eq!(first.ys_Read(),3);
    assert_eq!(first.ys_Read(),7);
    assert_eq!(first.ys_Read(),8);
    assert!(first.ys_Complete());
    assert_eq!(first.ys_Read(),0);
    assert!(!first.ys_Complete());
    first.ys_Rewind();
    assert_eq!(first.ys_Read(),2);
}}
"#
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let build = std::process::Command::new(rustc)
        .args(["--edition=2024", "-D", "warnings", "-O"])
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
    assert!(std::process::Command::new(&exe).status().unwrap().success());
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn reject_aliasing_views_and_readonly_mutation() {
    for source in [
        "public sealed class Bad { private List<i32> _words = new List<i32>(); public readonly void Mutate() { _words.Add(1); } }",
        "public sealed class Bad { private readonly List<i32> _words = new List<i32>(); public void Mutate() { _words[0] = 1; } }",
        "public sealed class Bad { private List<i32> _words = new List<i32>(); public List<i32> Escape() => _words; }",
        "public sealed class Bad { private List<i32> _words = new List<i32>(); public void Alias() { let other = _words; } }",
        "public sealed class Bad { private List<i32> _words = new List<i32>(); public void SelfAppend() { _words.AddRange(in this._words); } }",
        "public sealed class Bad { private IReadOnlyList<i32> _words = new List<i32>(); }",
        "public sealed class Bad { private i32 _count; public Bad() { _count = 0; } public Bad(i32 x) {} }",
        "public sealed class Bad { private i32[] _words; public Bad(in i32[] words) { _words = move words; } }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}

#[test]
fn native_project_calls_checked_constructor_overloads() {
    use yog_script_build::native::{NativeSource, lower_project};
    let caller = "public sealed class Consumer { public static i32 Read(in i32[] words) { let mut empty = new Checkpoint(); let mut filled = new Checkpoint(in words); empty.Write(11); return empty.Read() + filled.Read(); } }";
    let code = lower_project(&[
        NativeSource {
            name: "Checkpoint.ys",
            text: SOURCE,
        },
        NativeSource {
            name: "Consumer.ys",
            text: caller,
        },
    ])
    .unwrap()
    .code;
    assert!(code.contains("YsCheckpoint::new()"));
    assert!(code.contains("YsCheckpoint::new_overload_1(&(v_words)[..])"));
    let work = std::env::temp_dir().join(format!("yog-ctor-overloads-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(
        &input,
        format!("{code}\nfn main() {{ assert_eq!(YsConsumer::ys_Read(&[6,7]),17); }}"),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let build = std::process::Command::new(rustc)
        .args(["--edition=2024", "-D", "warnings", "-O"])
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
    assert!(std::process::Command::new(&exe).status().unwrap().success());
    std::fs::remove_dir_all(work).unwrap();
}
