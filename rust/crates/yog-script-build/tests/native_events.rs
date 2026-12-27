//! The native constructor and JVM use the same event group and method group.
use yog_script_build::native::lower;

const LIFECYCLE: &str = r#"
mod Lifecycle {
    Lifecycle() {
        Server.Tick += OnTick;
        Server.Started += OnStarted;
        Server.Saving += OnSaving;
        Client.Key += OnKey;
    }
    public static void OnTick(Server.TickArgs args) { }
    public static void OnStarted(Server.StartedArgs args) { }
    public static void OnSaving(Server.SavingArgs args) { }
    public static void OnKey(Client.KeyArgs args) {
        let n = 20 / args.KeyCode;
        if (args.Action == 1) { let m = n + args.Modifiers; }
    }
}
"#;

#[test]
fn event_constructor_is_checked_against_the_real_catalog() {
    let output = lower("Lifecycle.ys", LIFECYCLE).unwrap_or_else(|e| panic!("{e:#?}"));
    let types = output
        .subscriptions()
        .iter()
        .map(|e| e.rust_type.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        types,
        [
            "::yog_api::event::server::game::Tick",
            "::yog_api::event::server::life::Started",
            "::yog_api::event::server::life::Saving",
            "::yog_api::event::client::input::Key"
        ]
    );
    assert!(output.code.contains("event_field_key_code"));
    assert!(!output.code.contains("::yog_api"));
    assert_eq!(output.subscriptions()[3].fields.len(), 4);
    assert!(output.providers().is_empty());
    let checked = yog_script_analyze::check("Lifecycle.ys", LIFECYCLE);
    let java = yog_script_java::compile("Lifecycle.ys", LIFECYCLE, &checked, "yogscript.lifecycle")
        .unwrap_or_else(|e| panic!("{e:#?}"));
    for event in [
        "Server.Game.Tick",
        "Server.Life.Started",
        "Server.Life.Saving",
        "Client.Input.Key",
    ] {
        assert!(
            java.source.contains(&format!("YogEvents.{event}.on(")),
            "{}",
            java.source
        );
    }
    assert!(!java.source.contains(".onPre("));
}

#[test]
fn unsupported_subscriptions_and_payload_escapes_fail_before_emission() {
    for source in [
        LIFECYCLE.replace("Server.Tick += OnTick;", "Server.Tick -= OnTick;"),
        LIFECYCLE.replace(
            "Server.Tick += OnTick;",
            "if (true) { Server.Tick += OnTick; }",
        ),
        LIFECYCLE.replace("public static void OnTick", "public void OnTick"),
        LIFECYCLE.replace("Server.Tick += OnTick;", "Server.Tick += OnSaving;"),
        "mod M { M() { Client.Binding += OnBinding; } public static void OnBinding(Client.BindingArgs args) { } }".into(),
        LIFECYCLE.replace(
            "let n = 20 / args.KeyCode;",
            "args.KeyCode = 4; let n = 20 / args.KeyCode;",
        ),
        LIFECYCLE.replace(
            "let n = 20 / args.KeyCode;",
            "let other = args; let n = 20 / args.KeyCode;",
        ),
        LIFECYCLE.replace(
            "public static void OnStarted(Server.StartedArgs args) { }",
            "public static void OnStarted(Server.StartedArgs args) { let folder = args.WorldDir.Substring(1); }",
        ),
    ] {
        assert!(lower("Refusal.ys", &source).is_err(), "{source}");
    }
}
