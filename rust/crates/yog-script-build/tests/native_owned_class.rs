//! Inline class composition is exercised as generated Rust, with no host or JNI.
use yog_script_build::native::{NativeSource, lower_project};

const GRAPH: &str = r#"
public sealed class Graph {
    private i32 _count = 0;
    public i32 Count => _count;
    public void Replace(i32 count) { _count = count; }
}
"#;
const SCRATCH: &str = r#"
public sealed class Scratch {
    private i32[] _levels;
    public Scratch(i32 count) { _levels = new i32[count]; }
    public void Settle(in Graph graph, i32 level) {
        for (let mut i = 0; i < graph.Count; i += 1) { _levels[i] = level; }
    }
    public readonly i32[] Snapshot() {
        let mut result = new i32[_levels.Length];
        for (let mut i = 0; i < result.Length; i += 1) { result[i] = _levels[i]; }
        return result;
    }
}
"#;
const WORKSPACE: &str = r#"
public sealed class Workspace {
    private Graph _graph = new Graph();
    private Scratch _scratch = new Scratch(0);
    public bool Initialize(i32 count) {
        if (count < 0) { return false; }
        let mut graph = new Graph();
        graph.Replace(count);
        Adopt(move graph);
        return true;
    }
    private void Adopt(Graph graph) {
        _scratch = new Scratch(graph.Count);
        _graph = move graph;
    }
    public i32 Count => _graph.Count;
    public void Settle(i32 level) { _scratch.Settle(in _graph, level); }
    public readonly i32[] Snapshot() => _scratch.Snapshot();
}
"#;

#[test]
fn native_owned_graph_and_scratch_compose_by_move_and_borrow() {
    let code = lower_project(&[
        NativeSource {
            name: "Graph.ys",
            text: GRAPH,
        },
        NativeSource {
            name: "Scratch.ys",
            text: SCRATCH,
        },
        NativeSource {
            name: "Workspace.ys",
            text: WORKSPACE,
        },
    ])
    .unwrap()
    .code;
    assert!(code.contains("f__graph: YsGraph"));
    assert!(code.contains("f__scratch: YsScratch"));
    assert!(code.contains("self.f__graph = v_graph"));
    assert!(code.contains("self.f__scratch.ys_Settle(&self.f__graph, v_level)"));
    assert!(!code.contains("Box<"));
    let work = std::env::temp_dir().join(format!("yog-native-owned-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let mut workspace = YsWorkspace::new();
    assert!(workspace.ys_Initialize(3));
    workspace.ys_Settle(15);
    assert_eq!(workspace.ys_Count(), 3);
    let mut detached = workspace.ys_Snapshot();
    detached[1] = 0;
    assert!(!workspace.ys_Initialize(-1));
    assert_eq!(workspace.ys_Snapshot(), [15, 15, 15]);
    workspace.ys_Settle(4);
    assert_eq!(workspace.ys_Snapshot(), [4, 4, 4]);
    assert!(workspace.ys_Initialize(1));
    workspace.ys_Settle(7);
    assert_eq!(workspace.ys_Snapshot(), [7]);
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
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(std::process::Command::new(&exe).status().unwrap().success());
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn native_owned_class_does_not_allow_aliases_or_borrowed_transfers() {
    for source in [
        "public sealed class Bad { private Graph _graph = new Graph(); public void Alias() { let alias = _graph; } }",
        "public sealed class Bad { private Graph _graph = new Graph(); public void Replace(in Graph graph) { _graph = move graph; } }",
        "public sealed class Bad { private Graph _graph = new Graph(); public void Replace() { let mut graph = new Graph(); _graph = graph; } }",
        "public sealed class Bad { private Graph _graph = new Graph(); public readonly void Mutate() { _graph.Replace(2); } }",
        "public sealed class Bad { private readonly Graph _graph = new Graph(); public void Mutate() { _graph.Replace(2); } }",
        "public sealed class Bad { private Graph _graph = new Graph(); public readonly Graph Escape() => _graph; }",
        "public sealed class Bad { private Graph _graph = new Graph(); public void Consume(Graph graph) { _graph = move graph; } }",
        "public sealed class Bad { private Graph _graph = new Graph(); private void Adopt(Graph graph) { _graph = move graph; } public void BadMove(in Graph graph) { Adopt(move graph); } }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "Graph.ys",
                    text: GRAPH
                },
                NativeSource {
                    name: "Bad.ys",
                    text: source
                }
            ])
            .is_err(),
            "{source}"
        );
    }
}

#[test]
fn recursive_inline_class_layout_is_rejected_before_emission() {
    let one = NativeSource {
        name: "One.ys",
        text: "public sealed class One { private Two _two = new Two(); }",
    };
    let two = NativeSource {
        name: "Two.ys",
        text: "public sealed class Two { private One _one = new One(); }",
    };
    assert!(lower_project(&[one, two]).is_err());
}
