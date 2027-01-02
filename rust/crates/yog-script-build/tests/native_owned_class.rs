//! Inline class composition is exercised as generated Rust, with no host or JNI.
mod support;
use yog_script_build::native::{NativeSource, lower_project};

const GRAPH: &str = r#"
public sealed class Graph {
    private i32 _count = 0;
    public i32 Count => _count;
    public void Replace(i32 count) { _count = count; }
    public readonly void PublishValue(Action<i32> emit) { emit(_count); }
    public readonly i32 Evaluate(Func<i32,i32> transform) => transform(_count);
    public readonly void Relay(i32 remaining, Action<i32> emit) {
        if (remaining > 0) { emit(remaining); Relay(remaining - 1, emit); }
    }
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

const GRAPH_LIST: &str = r#"
public sealed class GraphList {
    private List<Graph> _graphs = new List<Graph>();
    public i32 Count => _graphs.Count;
    public void Add(i32 count) {
        let mut graph = new Graph();
        graph.Replace(count);
        _graphs.Add(move graph);
    }
    public void AddDefault() { _graphs.Add(new Graph()); }
    public void Insert(i32 index, i32 count) { let mut graph = new Graph(); graph.Replace(count); _graphs.Insert(index, move graph); }
    public static i32 Local() { let mut local = new List<Graph>(); local.Add(new Graph()); local[0].Replace(19); return local[0].Count; }
    public void Replace(i32 index, i32 count) { _graphs[index].Replace(count); }
    public readonly i32 At(i32 index) => _graphs[index].Count;
    public void Reverse() { _graphs.Reverse(); }
    public readonly void Publish(Action<i32> emit) {
        for(let mut index=0; index<_graphs.Count; index+=1) {
            _graphs[index].PublishValue(emit);
        }
    }
    public readonly i32 SumAdjusted(Func<i32,i32> transform) {
        let mut sum = 0;
        for(let mut index=0; index<_graphs.Count; index+=1) {
            sum += _graphs[index].Evaluate(transform);
        }
        return sum;
    }
    public void Remove(i32 index) { _graphs.RemoveAt(index); }
    public void Clear() { _graphs.Clear(); }
}
"#;

#[test]
fn native_owned_class_list_moves_items_and_borrows_indexed_receivers() {
    let code = lower_project(&[
        NativeSource {
            name: "Graph.ys",
            text: GRAPH,
        },
        NativeSource {
            name: "GraphList.ys",
            text: GRAPH_LIST,
        },
    ])
    .unwrap()
    .code;
    assert!(code.contains("f__graphs: Vec<YsGraph>"), "{code}");
    assert!(code.contains(".push(v_graph)"), "{code}");
    assert!(code.contains(".ys_Replace(v_count)"), "{code}");
    assert!(
        code.contains(".__yog_callback_PublishValue(&mut *v_emit)"),
        "{code}"
    );
    assert!(
        code.contains("fn __yog_callback_Relay<YogCallback1: FnMut(i32) -> ()>"),
        "{code}"
    );
    assert!(!code.contains("Box<"), "{code}");
    assert!(!code.contains(".clone()"), "{code}");
    let directory =
        std::env::temp_dir().join(format!("yog-owned-class-list-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let mut list = YsGraphList::new();
    assert_eq!(list.ys_Count(), 0);
    for value in 0..1024 {{ list.ys_Add(value); }}
    list.ys_AddDefault();
    list.ys_Replace(1024, 2048);
    assert_eq!(list.ys_At(1024), 2048);
    assert_eq!(list.ys_At(1), 1);
    list.ys_Reverse();
    assert_eq!(list.ys_At(0), 2048);
    list.ys_Remove(0);
    assert_eq!(list.ys_At(0), 1023);
    list.ys_Insert(1, 9000);
    let mut published = Vec::new();
    list.ys_Publish(|value| published.push(value));
    assert_eq!(&published[..3], &[1023, 9000, 1022]);
    assert_eq!(published.len(), 1025);
    assert_eq!(list.ys_SumAdjusted(|value| value + 1), published.iter().sum::<i32>() + published.len() as i32);
    let mut relay = Vec::new();
    YsGraph::new().ys_Relay(5, |value| relay.push(value));
    assert_eq!(relay, [5,4,3,2,1]);
    assert_eq!(list.ys_At(1), 9000);
    assert_eq!(list.ys_At(2), 1022);
    list.ys_Clear();
    assert_eq!(list.ys_Count(), 0);
    assert_eq!(YsGraphList::ys_Local(), 19);
    list.ys_Add(7);
    assert_eq!(list.ys_At(0), 7);
}}
"#
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for optimize in [false, true] {
        let executable =
            directory.join(format!("probe-{optimize}{}", std::env::consts::EXE_SUFFIX));
        let mut command = std::process::Command::new(&rustc);
        command.args(["--edition=2024", "-D", "warnings"]);
        if optimize {
            command.arg("-O");
        }
        let output = command
            .arg(&input)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            std::process::Command::new(executable)
                .status()
                .unwrap()
                .success()
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn native_owned_class_list_rejects_aliases_copies_and_readonly_mutation() {
    for body in [
        "public void Bad() { let mut graph = new Graph(); _graphs.Add(graph); }",
        "public void Bad() { let graph = _graphs[0]; }",
        "public void Bad() { _graphs.Add(_graphs[0]); }",
        "public void Bad() { let copy = _graphs.ToArray(); }",
        "public readonly void Bad() { _graphs[0].Replace(1); }",
        "public bool Bad() => _graphs.Contains(new Graph());",
        "public void Bad() { _graphs.AddRange(in _graphs); }",
        "public void Bad(in List<Graph> items) { items[0].Replace(1); }",
        "public void Bad(in List<Graph> items) { let alias = items[0]; alias.Replace(1); }",
        "public Graph Bad(in List<Graph> items) => items[0];",
        "public void Bad(in List<Graph> items) { _graphs.Add(items[0]); }",
        "public void Bad(in List<Graph> items) { items.Clear(); }",
        "public Graph Bad() => _graphs[0];",
        "public void Bad() { let alias = move _graphs[0]; }",
    ] {
        let source = format!(
            "public sealed class GraphList {{ private List<Graph> _graphs = new List<Graph>(); {body} }}"
        );
        assert!(
            lower_project(&[
                NativeSource {
                    name: "Graph.ys",
                    text: GRAPH
                },
                NativeSource {
                    name: "GraphList.ys",
                    text: &source
                },
            ])
            .is_err(),
            "{body}"
        );
    }
}

#[test]
fn owned_class_list_matches_real_jvm() {
    let Some(result) = support::run(
        &[("Graph.ys", GRAPH), ("GraphList.ys", GRAPH_LIST)],
        r#"((java.util.function.Supplier<String>) () -> {
            var list = new t.GraphListScript.GraphList();
            if(list.Count()!=0) return "initial";
            for(int i=0;i<1024;i++) list.Add(i);
            list.AddDefault();
            list.Replace(1024,2048);
            if(list.At(1024)!=2048 || list.At(1)!=1) return "indexed";
            list.Reverse();
            if(list.At(0)!=2048) return "reverse";
            list.Remove(0);
            if(list.At(0)!=1023) return "remove";
            list.Insert(1,9000);
            var published=new java.util.ArrayList<Integer>();
            list.Publish(published::add);
            if(published.size()!=1025 || !published.subList(0,3).equals(java.util.List.of(1023,9000,1022)))
                return "callback";
            if(list.SumAdjusted(value -> value+1)!=published.stream().mapToInt(Integer::intValue).sum()+published.size()) return "function forwarding";
            var relayed = new java.util.ArrayList<Integer>();
            new t.GraphScript.Graph().Relay(5,relayed::add);
            if(!relayed.equals(java.util.List.of(5,4,3,2,1))) return "recursive forwarding";
            if(list.At(1)!=9000 || list.At(2)!=1022) return "insert";
            list.Clear();
            if(list.Count()!=0 || t.GraphListScript.GraphList.Local()!=19) return "clear/local";
            list.Add(7);
            return list.At(0)==7 ? "PASS" : "reuse";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn sync_class_callbacks_cannot_escape_or_be_reinterpreted() {
    for source in [
        "public sealed class Graph { private Action<i32> _saved; public Graph(Action<i32> emit) { _saved = emit; } }",
        "public sealed class Graph { public Action<i32> Bad(Action<i32> emit) => emit; }",
        "public sealed class Graph { public void Bad(Action<i32> emit) { let alias = emit; } }",
        "public sealed class Graph { public void Both(Action<i32> a, Action<i32> b) { a(1); b(2); } public void Bad(Action<i32> emit) { Both(emit,emit); } }",
        "public sealed class Graph { public void Sink(Action<i32> emit,i32 value) { emit(value); } public void Bad(Action<i32> emit) { Sink(emit,7); } }",
    ] {
        assert!(
            lower_project(&[NativeSource {
                name: "Graph.ys",
                text: source
            }])
            .is_err(),
            "{source}"
        );
    }
}
