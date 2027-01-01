//! Real native Rust export handlers called with Java's exact typed frames.
use std::{path::Path, process::Command};

use yog_api::{Schema, YogBytes, YogReply, yog_export};

#[yog_export]
pub fn scalar_zero() -> u64 {
    u64::MAX
}
#[yog_export]
pub fn scalar_one(value: u64) -> u64 {
    value
}
#[yog_export]
pub fn scalar_unsigned(a: u8, b: u16, c: u32, d: u64) -> bool {
    (a, b, c, d) == (u8::MAX, u16::MAX, u32::MAX, u64::MAX)
}
#[yog_export]
pub fn scalar_signed(a: i8, b: i16, c: i32, d: i64) -> bool {
    (a, b, c, d) == (i8::MIN, i16::MIN, i32::MIN, i64::MIN)
}
#[yog_export]
pub fn scalar_misc(a: f32, b: f64, c: bool, d: String) -> bool {
    a.to_bits() == (-0.0f32).to_bits() && b == f64::INFINITY && c && d == "Привет"
}
#[yog_export]
pub fn scalar_unit(value: u8) {
    assert_eq!(value, 255);
}

#[derive(Debug, PartialEq, Schema)]
pub struct ExportPort {
    label: String,
    direction: u64,
}

#[derive(Debug, PartialEq, Schema)]
pub struct ExportMetadata {
    count: u32,
    ports: Vec<ExportPort>,
    labels: Vec<String>,
    code: Option<i16>,
}

#[yog_export]
pub fn typed_metadata(value: ExportMetadata) -> Option<ExportMetadata> {
    assert_eq!(value.count, u32::MAX);
    assert_eq!(
        value.ports,
        vec![
            ExportPort {
                label: "→A".into(),
                direction: u64::MAX
            },
            ExportPort {
                label: "↔Б".into(),
                direction: 2
            },
        ]
    );
    assert_eq!(value.labels, vec!["↔Б", "→A", "↔Б"]);
    assert_eq!(value.code, Some(i16::MIN));
    Some(value)
}

#[yog_export]
pub fn typed_empty(value: Option<ExportMetadata>) -> Option<ExportMetadata> {
    assert!(value.is_none());
    Some(ExportMetadata {
        count: 0,
        ports: vec![],
        labels: vec![],
        code: None,
    })
}

#[yog_export]
pub fn typed_none(value: ExportMetadata) -> Option<ExportMetadata> {
    assert_eq!(value.count, 0);
    assert!(value.ports.is_empty() && value.labels.is_empty() && value.code.is_none());
    None
}

#[yog_export]
pub fn typed_many(prefix: String, data: Option<ExportMetadata>, suffix: u64) -> bool {
    prefix == "before"
        && data.is_some_and(|value| {
            value.count == u32::MAX && value.ports.len() == 2 && value.code == Some(i16::MIN)
        })
        && suffix == u64::MAX
}

#[yog_export]
pub fn result_ok(value: u8) -> Result<u8, String> {
    Ok(value)
}

#[yog_export]
pub fn result_err(value: String) -> Result<u8, String> {
    Err(value)
}

#[yog_export]
pub fn result_unit(value: Result<(), String>) -> Result<(), String> {
    assert_eq!(value, Ok(()));
    value
}

#[yog_export]
pub fn result_echo(value: Result<u8, String>) -> Result<u8, String> {
    assert_eq!(value, Err("@ошибка🌍".into()));
    value
}

#[yog_export]
pub fn result_wide(value: Result<u64, f64>) -> Result<u64, f64> {
    assert_eq!(value, Ok(u64::MAX));
    value
}

#[yog_export]
pub fn result_narrow(value: Result<i16, f32>) -> Result<i16, f32> {
    assert_eq!(value.as_ref().unwrap_err().to_bits(), (-0.0f32).to_bits());
    value
}

#[yog_export]
pub fn result_optional(value: Result<Option<u8>, String>) -> Result<Option<u8>, String> {
    value
}

#[yog_export]
pub fn result_optional_both(
    value: Result<Option<u8>, Option<String>>,
) -> Result<Option<u8>, Option<String>> {
    value
}

#[derive(Debug, PartialEq, Schema)]
pub struct PipePosition {
    dim: String,
    x: i32,
    y: i32,
    z: i32,
}

fn check_pipe_position(capability: &str, pos: PipePosition, channel: u8) {
    assert_eq!(capability, "redstone");
    assert_eq!(pos.dim, "minecraft:overworld");
    assert_eq!(
        (pos.x, pos.y, pos.z, channel),
        (i32::MIN, 64, i32::MAX, 255)
    );
}

#[yog_export]
pub fn pipe_level(capability: String, pos: PipePosition, channel: u8) -> Result<u8, String> {
    check_pipe_position(&capability, pos, channel);
    Ok(channel)
}

#[yog_export]
pub fn pipe_emit(
    capability: String,
    pos: PipePosition,
    channel: u8,
    value: u8,
) -> Result<(), String> {
    check_pipe_position(&capability, pos, channel);
    assert_eq!(value, 0);
    Err("@нет сети🌍".into())
}

#[derive(Debug, PartialEq, Schema)]
pub struct ScalarService {
    a: i8,
    b: i16,
    c: i32,
    d: i64,
    e: u8,
    f: u16,
    g: u32,
    h: u64,
    i: f32,
    j: f64,
    k: bool,
}

#[yog_export]
pub fn scalar_service(value: ScalarService) -> ScalarService {
    assert_eq!(value.a, i8::MIN);
    assert_eq!(value.b, i16::MAX);
    assert_eq!(value.c, i32::MIN);
    assert_eq!(value.d, i64::MAX);
    assert_eq!(value.e, u8::MAX);
    assert_eq!(value.f, u16::MAX);
    assert_eq!(value.g, u32::MAX);
    assert_eq!(value.h, u64::MAX);
    assert_eq!(value.i.to_bits(), (-0.0f32).to_bits());
    assert_eq!(value.j, f64::INFINITY);
    assert!(value.k);
    value
}

#[derive(Debug, Schema)]
pub struct ScalarArrays {
    a: Vec<i8>,
    b: Vec<i16>,
    c: Vec<i32>,
    d: Vec<i64>,
    e: Vec<u8>,
    f: Vec<u16>,
    g: Vec<u32>,
    h: Vec<u64>,
    i: Vec<f32>,
    j: Vec<f64>,
    k: Vec<bool>,
}

#[yog_export]
pub fn scalar_arrays(value: ScalarArrays) -> ScalarArrays {
    let n = value.a.len();
    assert!([0, 1, 127, 128, 129, 300].contains(&n));
    assert_eq!(
        [
            value.b.len(),
            value.c.len(),
            value.d.len(),
            value.e.len(),
            value.f.len(),
            value.g.len(),
            value.h.len(),
            value.i.len(),
            value.j.len(),
            value.k.len()
        ],
        [n; 10]
    );
    for x in 0..n {
        let even = x % 2 == 0;
        assert_eq!(value.a[x], if even { i8::MIN } else { i8::MAX });
        assert_eq!(value.b[x], if even { i16::MIN } else { i16::MAX });
        assert_eq!(value.c[x], if even { i32::MIN } else { i32::MAX });
        assert_eq!(value.d[x], if even { i64::MIN } else { i64::MAX });
        assert_eq!(value.e[x], if even { u8::MAX } else { 0 });
        assert_eq!(value.f[x], if even { u16::MAX } else { 0 });
        assert_eq!(value.g[x], if even { u32::MAX } else { 0 });
        assert_eq!(value.h[x], if even { u64::MAX } else { 0 });
        assert_eq!(
            value.i[x].to_bits(),
            if even {
                (-0.0_f32).to_bits()
            } else {
                0x7fc00001
            }
        );
        assert_eq!(
            value.j[x].to_bits(),
            if even {
                (-0.0_f64).to_bits()
            } else if n == 127 {
                1.5_f64.to_bits()
            } else {
                0x7ff8000000000001
            }
        );
        assert_eq!(value.k[x], even);
    }
    value
}

type NestedMap = std::collections::BTreeMap<String, Option<Vec<Option<u64>>>>;

#[yog_export]
pub fn collection_map(value: NestedMap) -> NestedMap {
    if !value.is_empty() {
        assert_eq!(value.len(), 7);
        assert_eq!(value["comment"], Some(vec![None, Some(u64::MAX)]));
        assert_eq!(value["_"], None);
        assert_eq!(value["$"], Some(vec![]));
        assert_eq!(value["世界🌍"], Some(vec![Some(0)]));
        assert_eq!(value["\0"], Some(vec![Some(1)]));
        assert_eq!(value["\u{e000}"], Some(vec![Some(2)]));
        assert_eq!(value["🌍"], Some(vec![Some(3)]));
    }
    value
}

#[yog_export]
pub fn collection_result(
    value: Result<Option<NestedMap>, String>,
) -> Result<Option<NestedMap>, String> {
    value.map(|item| item.map(collection_map))
}

#[yog_export]
pub fn collection_list(value: Vec<u64>) -> Vec<u64> {
    for (i, item) in value.iter().enumerate() {
        assert_eq!(*item, if i % 2 == 0 { u64::MAX } else { 0 });
    }
    value
}

#[derive(Debug, PartialEq, Schema)]
pub struct CollectionEntry {
    #[data(rename = "entry-id")]
    label: String,
    amount: u64,
    flags: Vec<bool>,
    #[data(rename = "comment")]
    note: Option<String>,
}

type RecordMap = std::collections::BTreeMap<String, Vec<CollectionEntry>>;

fn assert_entry(value: &CollectionEntry, label: &str, note: Option<&str>) {
    assert_eq!(value.label, label);
    assert_eq!(value.amount, u64::MAX);
    assert_eq!(value.flags, [true, false]);
    assert_eq!(value.note.as_deref(), note);
}

#[yog_export]
pub fn collection_record_list(value: Vec<CollectionEntry>) -> Vec<CollectionEntry> {
    assert_eq!(value.len(), 2);
    assert_entry(&value[0], "世界🌍", None);
    assert_entry(&value[1], "a\0b", Some(""));
    value
}

#[yog_export]
pub fn collection_record_map(value: RecordMap) -> RecordMap {
    if !value.is_empty() {
        assert_eq!(value.len(), 2);
        assert_entry(&value["_"][0], "世界🌍", None);
        assert_entry(&value["comment"][0], "a\0b", Some(""));
    }
    value
}

#[yog_export]
pub fn collection_record_result(
    value: Result<Option<RecordMap>, String>,
) -> Result<Option<RecordMap>, String> {
    value.map(|item| item.map(collection_record_map))
}

fn serve(name: &str, payload: &[u8]) -> Vec<u8> {
    let registry = yog_api::__yog_export_registry().lock();
    let entry = registry
        .iter()
        .find(|entry| entry.name == name)
        .expect("native export");
    let mut reply = Vec::new();
    let status = unsafe {
        (entry.handler)(
            std::ptr::null_mut(),
            YogBytes::new(payload),
            &YogReply::to_vec(&mut reply),
        )
    };
    assert_eq!(status, yog_abi::status::OK, "{name}");
    reply
}

fn hex_decode(s: &str) -> Vec<u8> {
    assert_eq!(s.len() % 2, 0);
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

#[test]
fn java_typed_frames_round_trip_through_actual_native_exports() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../java-api");
    let jar = root.join("build/libs/yog-java-api.jar");
    let jdk = std::env::var_os("YOG_TEST_JDK")
        .or_else(|| std::env::var_os("JAVA_HOME"))
        .map(std::path::PathBuf::from);
    let Some(jdk) = jdk.filter(|jdk| {
        jdk.join("bin")
            .join(format!("javac{}", std::env::consts::EXE_SUFFIX))
            .is_file()
            && jar.is_file()
    }) else {
        assert!(
            std::env::var_os("YOG_REQUIRE_JVM_TESTS").is_none(),
            "JDK and actual java-api jar required"
        );
        eprintln!("SKIPPED: no JDK or java-api jar");
        return;
    };
    let work = std::env::temp_dir().join(format!("yog-export-scalars-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let java = jdk
        .join("bin")
        .join(format!("java{}", std::env::consts::EXE_SUFFIX));
    let javac = jdk
        .join("bin")
        .join(format!("javac{}", std::env::consts::EXE_SUFFIX));
    let compiled = Command::new(javac)
        .arg("-cp")
        .arg(&jar)
        .arg("-d")
        .arg(&work)
        .arg(root.join("tests/ExportScalarProbe.java"))
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let classpath = std::env::join_paths([work.as_path(), jar.as_path()]).unwrap();
    let run = |args: &[String]| {
        Command::new(&java)
            .arg("-cp")
            .arg(&classpath)
            .arg("dev.yog.api.ExportScalarProbe")
            .args(args)
            .output()
            .unwrap()
    };
    let requests = run(&[]);
    assert!(
        requests.status.success(),
        "{}",
        String::from_utf8_lossy(&requests.stderr)
    );
    let frames = String::from_utf8(requests.stdout).unwrap();
    let names = [
        "scalar_zero",
        "scalar_one",
        "scalar_unsigned",
        "scalar_signed",
        "scalar_misc",
        "scalar_unit",
        "typed_metadata",
        "typed_empty",
        "typed_none",
        "typed_many",
        "result_ok",
        "result_err",
        "result_unit",
        "result_echo",
        "result_wide",
        "result_narrow",
        "pipe_level",
        "pipe_emit",
        "result_optional",
        "result_optional",
        "result_optional",
        "result_optional",
        "result_optional_both",
        "scalar_service",
        "scalar_arrays",
        "scalar_arrays",
        "scalar_arrays",
        "scalar_arrays",
        "scalar_arrays",
        "scalar_arrays",
        "collection_map",
        "collection_map",
        "collection_result",
        "collection_result",
        "collection_result",
        "collection_result",
        "collection_list",
        "collection_list",
        "collection_list",
        "collection_list",
        "collection_list",
        "collection_list",
        "collection_record_list",
        "collection_record_map",
        "collection_record_map",
        "collection_record_result",
        "collection_record_result",
        "collection_record_result",
        "collection_record_result",
    ];
    let requests: Vec<_> = frames.lines().collect();
    assert_eq!(requests.len(), names.len());
    let replies: Vec<_> = names
        .into_iter()
        .zip(requests)
        .map(|(name, frame)| {
            let reply = hex_encode(&serve(name, &hex_decode(frame)));
            if name == "scalar_arrays" || name.starts_with("collection_") {
                assert_eq!(reply, frame, "canonical collection frame: {name}");
            }
            reply
        })
        .collect();
    let checked = run(&replies);
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&checked.stdout).trim(), "PASS");
    std::fs::remove_dir_all(&work).unwrap();
}
