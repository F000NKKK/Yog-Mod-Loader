//! Native lowering treats a checked implicit receiver like its explicit form,
//! without treating a local or parameter as a field.
use yog_script_build::native::{lower, source_anchors};

#[test]
fn explicit_and_implicit_class_receivers_lower_identically() {
    let explicit = r#"
public sealed class Receiver {
    private i32 x;
    private i32[] values;
    public Receiver(i32 initial) {
        this.x = initial;
        this.values = new i32[2];
    }
    public i32 Count => this.x;
    private readonly i32 Mix(i32 n) => n + this.Count;
    public readonly i32 Read(i32 n) => this.Mix(n) + this.values[0];
    public void Reset(i32 value) {
        let mut next = new i32[2];
        next[0] = value;
        this.values = move next;
        this.x += value;
        this.values[1] = this.x;
    }
    public static i32 Add(i32 n) => n + 1;
    public static i32 Static(i32 n) => Receiver.Add(n);
    public readonly i32 Shadow(i32 x) => x + this.x;
    public readonly i32 PropertyShadow(i32 Count) => Count + this.Count;
    public readonly i32 LocalShadow() {
        let mut x = 10;
        x += 2;
        return x + this.x;
    }
}
"#;
    let implicit = explicit
        .replace("this.x = initial", "x = initial")
        .replace("this.values = new", "values = new")
        .replace("=> this.x;", "=> x;")
        .replace("n + this.Count", "n + Count")
        .replace("this.Mix(n) + this.values[0]", "Mix(n) + values[0]")
        .replace("this.values = move", "values = move")
        .replace("this.x += value", "x += value")
        .replace("this.values[1] = this.x", "values[1] = x")
        .replace("Receiver.Add(n)", "Add(n)");
    let a = lower("Receiver.ys", explicit).unwrap();
    let b = lower("Receiver.ys", &implicit).unwrap();
    // Equivalent source has identical instructions but different byte spans.
    let a_anchors = source_anchors(explicit, &a.code).unwrap();
    let b_anchors = source_anchors(&implicit, &b.code).unwrap();
    assert_ne!(a_anchors, b_anchors);
    assert_eq!(
        a_anchors
            .iter()
            .map(|anchor| anchor.generated_line)
            .collect::<Vec<_>>(),
        b_anchors
            .iter()
            .map(|anchor| anchor.generated_line)
            .collect::<Vec<_>>()
    );
    let instructions = |code: &str| {
        code.lines()
            .map(|line| {
                line.strip_prefix("/*yog-source:")
                    .map_or(line, |anchor| anchor.split_once("*/ ").unwrap().1)
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(instructions(&a.code), instructions(&b.code));
    assert!(b.code.contains("self.f_x"));
    assert!(b.code.contains("self.ys_Count()"));
    assert!(b.code.contains("self.ys_Mix(v_n)"));
    assert!(b.code.contains("Self::ys_Add(v_n)"));
    assert!(b.code.contains("v_x"));
    assert!(b.code.contains("v_Count"));
    let work = std::env::temp_dir().join(format!("yog-native-receiver-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{}
fn main() {{
    let mut receiver = YsReceiver::new(3);
    assert_eq!(receiver.ys_Read(2), 5);
    receiver.ys_Reset(4);
    assert_eq!(receiver.ys_Read(2), 13);
    assert_eq!(receiver.ys_Count(), 7);
    assert_eq!(receiver.ys_Shadow(5), 12);
    assert_eq!(receiver.ys_PropertyShadow(8), 15);
    assert_eq!(receiver.ys_LocalShadow(), 19);
    assert_eq!(YsReceiver::ys_Static(10), 11);
}}
"#,
            b.code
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
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(std::process::Command::new(&exe).status().unwrap().success());
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn implicit_receiver_does_not_weaken_ownership_or_constructor_checks() {
    for source in [
        // The parameter shadows the field, so this cannot initialize it.
        "public sealed class A { private i32 x; public A(i32 x) { x = 1; } }",
        // An implicit receiver cannot read an uninitialized field.
        "public sealed class A { private i32 x; private i32 y = 1; public A() { x = y; } }",
        // A borrowed parameter shadows the field and must remain borrowed.
        "public sealed class A { private i32[] values = new i32[1]; public void Bad(in i32[] values) { values[0] = 2; } }",
        "public sealed class A { private i32[] values = new i32[1]; public void Bad(in i32[] borrowed) { values = move borrowed; } }",
        "public sealed class A { private i32 x = 1; public readonly void Bad() { x = 2; } }",
        "public sealed class A { private i32[] values = new i32[1]; public readonly void Bad() { values[0] = 2; } }",
        "public sealed class A { private i32[] values = new i32[1]; public readonly void Bad() { this.values[0] = 2; } }",
        "public sealed class A { private i32 x = 1; public static i32 Bad() => x; }",
        // Returning owned field storage still must be rejected.
        "public sealed class A { private i32[] values = new i32[1]; public readonly i32[] Bad() => values; }",
    ] {
        assert!(lower("Refusal.ys", source).is_err(), "{source}");
    }
}
