//! Native owned nullable class slots use one lazy owner per physical index.
mod support;
use yog_script_build::native::{NativeSource, lower_project};

const CELL: &str = r#"
public sealed class Cell {
    private i32 _count = 0;
    public Cell() {}
    public void Add(i32 amount) { _count += amount; }
    public i32 Count => _count;
    public readonly void Publish(i32 side, Action<i32,i32> emit) { emit(side, _count); }
}
"#;
const SLOTS: &str = r#"
public sealed class Slots {
    private Cell?[] _cells = new Cell?[6];
    public Slots() {}
    public void Add(i32 slot, i32 amount) {
        if (slot < 0 || slot >= _cells.Length) { return; }
        if (_cells[slot] == null) { _cells[slot] = new Cell(); }
        _cells[slot]?.Add(amount);
    }
    public void Clear(i32 slot) { _cells[slot] = null; }
    public readonly i32 Value(i32 slot) => _cells[slot]?.Count ?? 0;
    public readonly void Publish(i32 slot, Action<i32,i32> emit) { _cells[slot]?.Publish(slot, emit); }
}
"#;
fn sources() -> [NativeSource<'static>; 2] {
    [
        NativeSource {
            name: "Cell.ys",
            text: CELL,
        },
        NativeSource {
            name: "Slots.ys",
            text: SLOTS,
        },
    ]
}

#[test]
fn nullable_slots_have_lazy_owned_storage_and_exact_indexed_calls() {
    let code = lower_project(&sources())
        .unwrap_or_else(|e| panic!("{e:?}"))
        .code;
    assert!(code.contains("[Option<Box<YsCell>>; 6]"));
    assert!(code.contains("std::array::from_fn(|_| None)"));
    let root = std::env::temp_dir().join(format!("yog-owned-slots-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let input = root.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let mut slots = YsSlots::new();
    assert_eq!(std::mem::size_of::<YsSlots>(),6*std::mem::size_of::<usize>());
    for i in 0..6 {{ assert_eq!(slots.ys_Value(i),0); }}
    slots.ys_Add(-1,15); slots.ys_Add(6,15);
    slots.ys_Add(5,11); slots.ys_Add(5,4); slots.ys_Add(2,7);
    let mut events=vec![];
    slots.ys_Publish(0,|s,v|events.push((s,v)));
    slots.ys_Publish(5,|s,v|events.push((s,v)));
    assert_eq!(events,[(5,15)]);
    assert_eq!(slots.ys_Value(2),7);
    slots.ys_Clear(5); assert_eq!(slots.ys_Value(5),0);
    slots.ys_Add(5,2); assert_eq!(slots.ys_Value(5),2);
    assert_eq!(slots.ys_Value(2),7);
}}
"#
        ),
    )
    .unwrap();
    for optimization in ["0", "3"] {
        let exe = root.join(format!(
            "probe-{optimization}{}",
            std::env::consts::EXE_SUFFIX
        ));
        let result =
            std::process::Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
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
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(std::process::Command::new(exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn nullable_slots_match_real_jvm() {
    let Some(result) = support::run(
        &[("Cell.ys", CELL), ("Slots.ys", SLOTS)],
        r#"((java.util.function.Supplier<String>) () -> {
        var slots = new t.SlotsScript.Slots();
        for(int i=0;i<6;i++) if(slots.Value(i)!=0)return "initial";
        slots.Add(-1,15); slots.Add(6,15);
        slots.Add(5,11); slots.Add(5,4); slots.Add(2,7);
        var events=new java.util.ArrayList<String>();
        slots.Publish(0,(s,v)->events.add(s+":"+v));
        slots.Publish(5,(s,v)->events.add(s+":"+v));
        if(!events.equals(java.util.List.of("5:15")))return "callback";
        if(slots.Value(2)!=7)return "other";
        slots.Clear(5); if(slots.Value(5)!=0)return "clear";
        slots.Add(5,2);
        return slots.Value(5)==2 && slots.Value(2)==7 ? "PASS" : "reuse";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn nullable_slot_container_rejects_aliasing_and_readonly_mutation() {
    for body in [
        "public void Bad() { let alias = _cells[0]; }",
        "public void Bad() { _cells[0] = _cells[1]; }",
        "public readonly void Bad() { _cells[0]?.Add(1); }",
        "public void Bad() { let alias = _cells; }",
        "public void Bad() { _cells = new Cell?[6]; }",
    ] {
        let bad = format!(
            "public sealed class Slots {{ private Cell?[] _cells = new Cell?[6]; {body} }}"
        );
        assert!(
            lower_project(&[
                NativeSource {
                    name: "Cell.ys",
                    text: CELL
                },
                NativeSource {
                    name: "Slots.ys",
                    text: &bad
                }
            ])
            .is_err(),
            "{body}"
        );
    }
}
