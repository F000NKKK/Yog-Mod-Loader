//! A generated Yog Script view uses the existing native ItemsHost and
//! component builder, keeping the script's projected row values typed.

mod screen {
    include!("fixtures/script_rows.g.rs");
}

#[test]
fn generated_native_rows_view_compiles() {
    assert_eq!(screen::ID, "demo:rows");
    let _register = screen::register;
}
