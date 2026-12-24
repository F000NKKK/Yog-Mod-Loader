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
