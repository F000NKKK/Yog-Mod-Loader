use std::{path::Path, sync::OnceLock};

pub(crate) fn worker(name: &str) -> &'static str {
    static GENERATOR: OnceLock<String> = OnceLock::new();
    static COMPILER: OnceLock<String> = OnceLock::new();
    static ANALYZER: OnceLock<String> = OnceLock::new();
    let slot = match name {
        "yog-script-generator" => &GENERATOR,
        "yog-script-compiler" => &COMPILER,
        "yog-script-analyzer" => &ANALYZER,
        _ => panic!("unknown worker: {name}"),
    };
    slot.get_or_init(|| {
        let path = Path::new(env!("CARGO_BIN_EXE_yog"))
            .with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        assert!(
            path.is_file(),
            "build the independent worker package before integration tests: {}",
            path.display()
        );
        path.to_string_lossy().into_owned()
    })
    .as_str()
}

/// Read the identity of the actual independently built worker, so an SDK
/// fixture never pins releases that this checkout no longer produces.
#[allow(dead_code)] // Integration tests compile this shared module separately.
pub(crate) fn worker_version(name: &str) -> &'static str {
    static GENERATOR: OnceLock<String> = OnceLock::new();
    static COMPILER: OnceLock<String> = OnceLock::new();
    static ANALYZER: OnceLock<String> = OnceLock::new();
    let slot = match name {
        "yog-script-generator" => &GENERATOR,
        "yog-script-compiler" => &COMPILER,
        "yog-script-analyzer" => &ANALYZER,
        _ => panic!("unknown worker: {name}"),
    };
    slot.get_or_init(|| {
        let output = std::process::Command::new(worker(name))
            .arg("--version")
            .output()
            .expect("worker version");
        assert!(output.status.success(), "{name}: {output:?}");
        assert!(output.stderr.is_empty(), "{name}: {output:?}");
        let banner = std::str::from_utf8(&output.stdout).expect("worker version UTF-8");
        let version = banner
            .trim()
            .strip_prefix(&format!("{name} "))
            .expect("worker identity");
        assert!(
            version.parse::<yog_home::sdk::SdkVersion>().is_ok(),
            "{banner}"
        );
        version.to_owned()
    })
    .as_str()
}
