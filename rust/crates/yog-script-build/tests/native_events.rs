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

#[test]
fn instance_event_state_uses_checked_owned_fields_and_helpers() {
    let source = r#"
using System.Collections.Generic;
using Yog.Native;
mod Lifecycle {
    private i32 ticks = 0;
    private List<i32> samples = new List<i32>();
    Lifecycle() { Server.Started += OnStart; Server.Tick += OnTick; Client.Key += OnKey; Server.Saving += OnSave; }
    private void OnStart(Server.StartedArgs args) { ticks = 0; samples.Clear(); }
    private void OnTick(Server.TickArgs args) { this.ticks += 1; }
    private void OnKey(Client.KeyArgs args) { Add(args.KeyCode); }
    private void Add(i32 key) { samples.Add(key); }
    private void OnSave(Server.SavingArgs args) { if (samples.Count != 0) { let total = ticks + samples[0]; } }
    [Provide("lifecycle:double")] public static i32 Double(i32 v) => v * 2;
}
"#;
    let output = lower("Lifecycle.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(output.code.contains("struct __YogModState_Lifecycle"));
    assert!(output.code.contains("f_ticks: i32"));
    assert!(output.code.contains("f_samples: Vec<i32>"));
    assert!(output.code.contains("self.ys_Add("));
    assert_eq!(output.subscriptions().len(), 4);
    assert_eq!(
        output.providers()["lifecycle:double"].symbol,
        "__YogModState_Lifecycle::ys_Double"
    );
    assert!(
        output
            .subscriptions()
            .iter()
            .all(|e| e.state.as_deref() == Some("__YogModState_Lifecycle"))
    );
    let checked = yog_script_analyze::check("Lifecycle.ys", source);
    let java = yog_script_java::compile("Lifecycle.ys", source, &checked, "yogscript.lifecycle")
        .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(
        java.source.contains("-> OnTick(")
            && java
                .source
                .contains("void OnTick(dev.yog.bus.YogEvents.Server.Game.Tick args)"),
        "{}",
        java.source
    );
}

#[test]
fn unsafe_or_unreachable_instance_state_is_rejected() {
    for source in [
        "mod M { private i32 value; M() { Server.Tick += Tick; } private void Tick(Server.TickArgs e) { value = 1; } }",
        "mod M { private i32 value = 0; M() { Server.Tick += Tick; } private static void Tick(Server.TickArgs e) { } }",
        "mod M { private i32 value = 0; M() { Server.Tick += Tick; } private void Tick(Server.TickArgs e) { value += 1; } private async Task Later() { } }",
        "mod M { private i32 value = 0; M() { Server.Tick += Tick; } private void Tick(Server.TickArgs e) { let alias = this; } }",
    ] {
        assert!(lower("M.ys", source).is_err(), "{source}");
    }
}

#[test]
fn independent_stateless_event_handlers_with_equal_names_have_distinct_symbols() {
    use yog_script_build::native::{NativeSource, lower_project};
    let a = NativeSource {
        name: "First.ys",
        text: "mod First { First() { Server.Tick += Handle; } public static void Handle(Server.TickArgs args) { } }",
    };
    let b = NativeSource {
        name: "Second.ys",
        text: "mod Second { Second() { Server.Started += Handle; } public static void Handle(Server.StartedArgs args) { } }",
    };
    let output = lower_project(&[a, b]).unwrap_or_else(|e| panic!("{e:#?}"));
    let events = output.subscriptions();
    assert_eq!(events.len(), 2);
    assert_ne!(events[0].symbol, events[1].symbol);
    for event in events {
        assert!(output.code.contains(&format!("pub fn {}(", event.symbol)));
        assert!(event.state.is_none());
    }
}
