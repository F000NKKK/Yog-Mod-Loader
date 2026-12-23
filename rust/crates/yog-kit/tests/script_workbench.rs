//! The native view for a Yog Script-authored screen compiles against the same
//! yog-kit host as a Rust-authored screen. The CLI's script fixture test also
//! validates its generated JVM provider's typed snapshot bytes.

mod screen {
    include!("fixtures/script_workbench.g.rs");
}

#[test]
fn native_view_is_registered_by_the_usual_screen_api() {
    assert_eq!(screen::ID, "demo:workbench");
    // Its signature is available from the parent module (as in script_lib).
    let _register = screen::register;
}
