//! Generated screen lifecycle runs through the ordinary native Kit host.
mod screen {
    include!("fixtures/script_lifecycle.g.rs");

    #[test]
    fn native_host_can_open_close_and_reopen_the_generated_view() {
        let mut host = yog_kit::testing::TestHost::<View>::new(ScriptViewModel::default());
        host.open().close().open().close();
        assert_eq!(ID, "demo:lifecycle");
    }
}
