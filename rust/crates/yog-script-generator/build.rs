//! Link the approved resource-only Windows icon, without requiring an RC tool.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").expect("target architecture");
    let extension = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        "obj"
    } else {
        "o"
    };
    let root = std::path::PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("manifest directory"),
    );
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let input = root
        .join("icons")
        .join(format!("yog-script-generator.{arch}.coff"));
    let output = out.join(format!("yog-script-generator.{extension}"));
    println!("cargo::rerun-if-changed={}", input.display());
    std::fs::copy(&input, &output).expect("copy platform icon resource");
    println!(
        "cargo::rustc-link-arg-bin=yog-script-generator={}",
        output.display()
    );
}
