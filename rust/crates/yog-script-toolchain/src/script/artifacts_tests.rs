use super::*;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "yog-artifacts-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn exact_bytes_stale_cleanup_and_other_backend_are_independent() {
    let f = Fixture::new();
    let dir = f.0.join(yog_ids::project::SCRIPT_GENERATED);
    publish(
        &f.0,
        Backend::Rust,
        [("src/models/A.ys", "native"), ("src/B.ys", "old")],
    )
    .unwrap();
    publish(&f.0, Backend::Java, [("src/models/A.ys", "java")]).unwrap();
    let rust = dir.join("rust/src/models/A.g.rs");
    assert_eq!(fs::read_to_string(&rust).unwrap(), "native");
    let time = fs::metadata(&rust).unwrap().modified().unwrap();
    publish(&f.0, Backend::Rust, [("src/models/A.ys", "native")]).unwrap();
    assert_eq!(time, fs::metadata(&rust).unwrap().modified().unwrap());
    assert!(!dir.join("rust/src/B.g.rs").exists());
    assert_eq!(
        fs::read_to_string(dir.join("jvm/src/models/A.g.java")).unwrap(),
        "java"
    );
    publish(&f.0, Backend::Rust, std::iter::empty()).unwrap();
    assert!(!rust.exists());
}

#[test]
fn escaping_sources_are_rejected_without_writing() {
    let f = Fixture::new();
    for file in [
        "../bad.ys",
        "/abs.ys",
        "src/../bad.ys",
        "src\\bad.ys",
        "C:/bad.ys",
        "src/file.rs",
    ] {
        assert!(publish(&f.0, Backend::Java, [(file, "bad")]).is_err());
    }
    assert!(!f.0.join(yog_ids::project::OBJ).exists());
}

#[cfg(unix)]
#[test]
fn symlink_cannot_escape_generation_or_cleanup() {
    let f = Fixture::new();
    let dir = f.0.join(yog_ids::project::SCRIPT_GENERATED).join("jvm");
    fs::create_dir_all(&dir).unwrap();
    let outside = f.0.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("A.g.java"), "untouched").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("src")).unwrap();
    assert!(publish(&f.0, Backend::Java, [("src/A.ys", "bad")]).is_err());
    assert_eq!(
        fs::read_to_string(outside.join("A.g.java")).unwrap(),
        "untouched"
    );
}
