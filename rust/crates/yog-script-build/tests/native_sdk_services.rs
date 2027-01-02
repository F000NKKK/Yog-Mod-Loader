use yog_script_build::native::lower;

#[test]
fn native_block_queries_and_output_use_shared_request_types() {
    let source = r#"mod Wiring {
        Wiring() { Block.Place += OnPlace; }
        static void OnPlace(Block.PlaceArgs e) {
            let power = new World(e.Dimension).RedstonePower(e.Pos) ?? 0;
            new World(e.Dimension).SetRedstoneOutput(e.Pos, power);
        }
        static bool Loaded(string id) => Game.ModLoaded(id);
    }"#;
    let generated = lower("Wiring.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    println!("{}", generated.code);
    assert!(
        generated
            .code
            .contains("::yog_api::event::block::RedstonePower")
    );
    assert!(
        generated
            .code
            .contains("::yog_api::event::block::SetRedstoneOutput")
    );
    assert!(generated.code.contains("::yog_api::event::game::ModLoaded"));
}

#[test]
fn explicit_positions_and_optional_results_preserve_both_backends() {
    let source =
        include_str!("../../yog-script-toolchain/src/script/native_tests/SdkWiring.ys.txt");
    let native = lower("Wiring.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(native.requires_sdk());
    assert!(
        native
            .code
            .contains("::yog_api::BlockPos::new(v_x, v_y, v_z)")
    );
    assert!(native.code.contains(".map(i32::from)"));
    assert!(native.code.contains("mut v_pos: ::yog_api::BlockPos"));
    assert!(native.code.contains("-> ::yog_api::BlockPos"));
    assert!(native.code.contains("(v_pos).x"));

    assert!(native.code.contains("::yog_api::event::world::Time"));
    let checked = yog_script_analyze::check("Wiring.ys", source);
    let java = yog_script_java::compile("Wiring.ys", source, &checked, "yogscript.wiring")
        .unwrap_or_else(|e| panic!("{e:#?}"));
    for request in [
        "Block.RedstonePower",
        "Block.SetRedstoneOutput",
        "Game.ModLoaded",
        "World.Time",
    ] {
        assert!(
            java.source.contains(&format!("YogServices.{request}")),
            "{}",
            java.source
        );
    }
}

#[test]
fn unsupported_sdk_effects_or_value_layouts_remain_compile_errors() {
    for source in [
        "mod M { static string F() => Game.Dir(); }",
        "mod M { static string? F(string dim) { let state = new World(dim).State(new BlockPos(0,0,0)); let alias = state; return alias; } }",
        "mod M { static string? F(string dim) { let state = new World(dim).State(new BlockPos(0,0,0)); { let alias = state; { let state = alias; return state; } } } }",
        "mod M { [Provide(\"m:f\")] static string? F(string dim) => new World(dim).State(new BlockPos(0,0,0)); }",
        "mod M { static bool F(string dim) { let mut state = new World(dim).State(new BlockPos(0,0,0)); return state != null; } }",
        "mod M { static bool F(string dim) { let state = new World(dim).State(new BlockPos(0,0,0)); state = null; return state != null; } }",
        "mod M { static i32 F(string dim) => (new World(dim).State(new BlockPos(0,0,0)) ?? \"fallback\").Length; }",
        "mod M { private bool found = false; M() { Server.Tick += Tick; } private void Tick(Server.TickArgs e) { found = Game.ModLoaded(\"yog-pipes\"); } }",
    ] {
        assert!(lower("M.ys", source).is_err(), "{source}");
    }
    let no_sdk = lower("Pure.ys", "mod Pure { static i32 Twice(i32 n) => n * 2; }").unwrap();
    assert!(!no_sdk.requires_sdk());
}

#[test]
fn block_position_does_not_invent_a_provider_wire_layout() {
    for source in [
        "mod M { [Provide(\"m:f\")] static i32 F(BlockPos pos) => pos.X; }",
        "mod M { [Provide(\"m:f\")] static BlockPos F(i32 x) => new BlockPos(x, 0, 0); }",
    ] {
        assert!(lower("M.ys", source).is_err(), "{source}");
    }
}

#[test]
fn local_sdk_copy_positions_allow_reassignment_without_export_layout() {
    let source = "mod M { static i32 F() { let mut pos = new BlockPos(0,0,0); pos = new BlockPos(1,2,3); return pos.X; } }";
    let native = lower("M.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(native.code.contains("BlockPos"), "{}", native.code);
}

#[test]
fn static_services_in_handle_groups_do_not_add_a_phantom_subject() {
    // Entity.Mount is a static catalog entry, despite Entity also being a handle.
    let source = r#"mod M {
        static bool Mount(string rider, string vehicle) => Entity.Mount(rider, vehicle, false);
    }"#;
    let native = lower("M.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(native.code.contains("event::entity::Mount { rider:"));
    let checked = yog_script_analyze::check("M.ys", source);
    let java = yog_script_java::compile("M.ys", source, &checked, "yogscript.m")
        .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(
        java.source
            .contains("YogServices.Entity.Mount(rider, vehicle, false).call()"),
        "{}",
        java.source
    );
}

#[test]
fn nullable_sdk_text_can_be_read_after_checked_narrowing() {
    let source = r#"mod M {
        static bool IsPort(string dim, i32 x, i32 y, i32 z, string prefix) {
            let state = new World(dim).State(new BlockPos(x,y,z));
            return state != null && state.StartsWith(prefix);
        }
    }"#;
    let native = lower("M.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(native.requires_sdk());
    assert!(native.code.contains("::yog_api::event::block::State"));
    assert!(native.code.contains(".as_deref().expect("));
    assert_eq!(
        native
            .code
            .matches("::yog_api::event::block::State")
            .count(),
        1
    );
    let checked = yog_script_analyze::check("M.ys", source);
    let java = yog_script_java::compile("M.ys", source, &checked, "yogscript.m")
        .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(java.source.contains("YogServices.Block.State"));
}

#[test]
fn nullable_sdk_text_moves_its_owned_result_to_the_native_boundary() {
    let source = r#"mod M {
        public static string? Nbt(string uuid) => new Entity(uuid).Nbt();
        public static string? State(string dim) {
            let state = new World(dim).State(new BlockPos(0,0,0));
            let alias = state;
            if (alias == null) { return null; }
            return state;
        }
    }"#;
    let native = lower("M.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(native.requires_sdk());
    assert!(native.code.contains("Option<String>"));
    assert!(native.code.contains("::yog_api::event::entity::Nbt"));
    assert!(native.code.contains("return v_state;"));
    assert!(!native.code.contains("v_state.clone()"));
}

#[test]
fn native_sdk_record_local_projects_checked_fields_without_a_second_query() {
    let source = r#"mod Probe {
        static string? Uuid(string player) {
            let info: PlayerInfo? = new Player(player).Info();
            if (info == null) { return null; }
            return info.Uuid;
        }
        static string? Mode(string player) {
            let info = new Player(player).Info();
            if (info == null) { return null; }
            return info.Gamemode;
        }
        static i64 Slot(string player) {
            let info = new Player(player).Info();
            if (info == null) { return -1; }
            return info.SelectedSlot;
        }
        static bool Creative(string player) {
            let info = new Player(player).Info();
            return info != null && info.Gamemode == "creative" && info.MayFly;
        }
        static i32 Measure(string player) {
            let info = new Player(player).Info();
            if (info == null) { return -1; }
            let uuid = info.Uuid;
            return uuid.Length + info.Air + info.XpLevel + info.XpTotal + (info.Flying ? 1 : 0);
        }
    }"#;
    let native = lower("Probe.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(native.requires_sdk());
    assert_eq!(
        native
            .code
            .matches("::yog_api::event::player::Info")
            .count(),
        5
    );
    assert!(native.code.contains(".uuid"));
    assert!(native.code.contains(".gamemode).as_str()"));
    assert!(native.code.contains(".gamemode.as_str().to_owned()"));
    assert!(native.code.contains("i64::from"));
    assert!(!native.code.contains(".clone()"));
    let checked = yog_script_analyze::check("Probe.ys", source);
    let java = yog_script_java::compile("Probe.ys", source, &checked, "yogscript.probe")
        .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(java.source.contains("YogServices.Player.Info"));
}

#[test]
fn native_sdk_record_owner_cannot_alias_escape_or_use_unchecked_fields() {
    for source in [
        "mod M { static bool F(string p) { let mut r = new Player(p).Info(); return r != null; } }",
        "mod M { static bool F(string p) { let r = new Player(p).Info(); let alias = r; return alias != null; } }",
        "mod M { static PlayerInfo? F(string p) => new Player(p).Info(); }",
        "mod M { static i32 F(string p) { let r = new Player(p).Info(); return r.Air; } }",
        "mod M { static i32 F(string p) { let r = new Player(p).Info(); if(r == null) { return 0; } let copy = r; return copy.Air; } }",
        "mod M { static string? F(string p) { let r = new Player(p).Info(); if(r == null) { return null; } let alias = r.Uuid; return alias; } }",
    ] {
        assert!(lower("M.ys", source).is_err(), "{source}");
    }
}

#[test]
fn native_game_logging_uses_shared_sdk_not_local_adapter() {
    let source = r#"using Yog;
using System.Logging;
mod Logger {
    public static bool Enabled(string category) => GameLog.IsEnabled(LogLevel.Warning, category);
    public static void Report(string category, string message) {
        GameLog.Write(LogLevel.Information, category, message, null);
    }
}"#;
    let native = lower("Logger.ys", source).unwrap_or_else(|error| panic!("{error:#?}"));
    assert!(native.requires_sdk());
    assert!(native.code.contains("::yog_api::logging::game_log_write"));
    assert!(native.code.contains("::yog_api::logging::game_log_enabled"));
    let checked = yog_script_analyze::check("Logger.ys", source);
    let java = yog_script_java::compile("Logger.ys", source, &checked, "yogscript.logger")
        .unwrap_or_else(|error| panic!("{error:#?}"));
    assert!(java.source.contains("GameLog"), "{}", java.source);
}

#[test]
fn nullable_sdk_point_projects_from_decoded_owner() {
    let source = r#"mod Probe {
        static f64 Distance(string uuid) {
            let position = new Entity(uuid).Position();
            if (position == null) { return -1.0; }
            return position.X * position.X + position.Y * position.Y + position.Z * position.Z;
        }
    }"#;
    let native = lower("Probe.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        native
            .code
            .matches("::yog_api::event::entity::Position")
            .count(),
        1
    );
    assert_eq!(
        native
            .code
            .matches(".as_ref().expect(\"checked non-null SDK record\")")
            .count(),
        6
    );
    assert!(!native.code.contains(".clone()"));
    assert!(
        lower(
            "Probe.ys",
            r#"mod Probe {
        static Point Escape(string uuid) {
            let position = new Entity(uuid).Position();
            if (position == null) { return new Point(0.0,0.0,0.0); }
            return position;
        }
    }"#
        )
        .is_err()
    );
}

#[test]
fn native_nullable_text_calls_and_logging_share_lexical_ownership() {
    let source = r#"using Yog;
using System.Logging;
mod Logger {
    public static void Run(string dimension) {
        let error = new World(dimension).State(new BlockPos(0,0,0));
        Report(error);
        Report(null);
        Report("empty");
    }
    private static void Report(string? error) {
        if (error != null) {
            GameLog.Write(LogLevel.Warning, "test", "prefix: " + error, null);
            let message = "prefix: " + error;
            GameLog.Write(LogLevel.Warning, "test", message, null);
        }
    }
}"#;
    let native = lower("Logger.ys", source).unwrap_or_else(|error| panic!("{error:#?}"));
    assert!(native.code.contains("Option<&str>"), "{}", native.code);
    assert!(native.code.contains("format!(\"{}{}\""), "{}", native.code);
    assert!(
        native.code.contains("let v_message: String"),
        "{}",
        native.code
    );
    assert!(!native.code.contains(".clone()"), "{}", native.code);
}

#[test]
fn sdk_owned_world_region_reply_projects_nested_records_without_a_conversion_tree() {
    let source = r#"mod Region {
        static bool ContainsOnly(string dim, BlockPos from, BlockPos to, BlockPos allowed) {
            let blocks = new World(dim).ScanRegion(from, to);
            foreach (let placed in blocks) {
                let pos = placed.Pos;
                if (pos.X != allowed.X || pos.Y != allowed.Y || pos.Z != allowed.Z) {
                    return false;
                }
            }
            return true;
        }
    }"#;
    let native = lower("Region.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(native.requires_sdk());
    assert_eq!(
        native
            .code
            .matches("::yog_api::event::world::ScanRegion")
            .count(),
        1
    );
    assert!(!native.code.contains("clone()"));
    let checked = yog_script_analyze::check("Region.ys", source);
    let java = yog_script_java::compile("Region.ys", source, &checked, "yogscript.region")
        .unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        java.source.matches("YogServices.World.ScanRegion").count(),
        1
    );
}

#[test]
fn sdk_decoded_lists_can_count_a_temporary_and_refuse_unproven_mutation() {
    let source = "mod M { static i32 F(string dim) => new World(dim).ScanRegion(new BlockPos(0,0,0), new BlockPos(1,1,1)).Count; }";
    let native = lower("M.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        native
            .code
            .matches("::yog_api::event::world::ScanRegion")
            .count(),
        1
    );
    assert!(native.code.contains(".len()"));
    for source in [
        "mod M { static i32 F(string dim) { let mut r = new World(dim).ScanRegion(new BlockPos(0,0,0), new BlockPos(1,1,1)); return r.Count; } }",
        "mod M { static i32 F(string dim) { let r = new World(dim).ScanRegion(new BlockPos(0,0,0), new BlockPos(1,1,1)); r.Clear(); return r.Count; } }",
        "mod M { static i32 F(string dim) { let r = new World(dim).ScanRegion(new BlockPos(0,0,0), new BlockPos(1,1,1)); let alias = r; return alias.Count; } }",
    ] {
        assert!(lower("M.ys", source).is_err(), "{source}");
    }
}

#[test]
fn sdk_decoded_text_lists_borrow_elements_in_the_common_foreach() {
    let source = r#"mod Probe {
        static i32 Count() => Player.Online().Count;
        static i32 Read(string wanted) {
            let players: List<string> = Player.Online();
            let mut found = 0;
            foreach (string player in players) {
                if (player == wanted) { found += 1; }
            }
            return found;
        }
    }"#;
    let native = lower("Probe.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        native
            .code
            .matches("::yog_api::event::player::Online")
            .count(),
        2
    );
    assert!(
        native
            .code
            .contains(".iter().map(::std::string::String::as_str)"),
        "{}",
        native.code
    );
    assert!(!native.code.contains(".clone()"));
    let checked = yog_script_analyze::check("Probe.ys", source);
    yog_script_java::compile("Probe.ys", source, &checked, "yogscript.probe")
        .unwrap_or_else(|e| panic!("{e:#?}"));
    for source in [
        "mod M { static i32 F() { let mut r = Player.Online(); return r.Count; } }",
        "mod M { static i32 F() { let r = Player.Online(); r.Clear(); return r.Count; } }",
        "mod M { static i32 F() { let r = Player.Online(); let a = r; return a.Count; } }",
    ] {
        assert!(lower("M.ys", source).is_err(), "{source}");
    }
}

#[test]
fn native_callbacks_receive_exact_sdk_copy_values() {
    let source = r#"mod Probe {
        static void Visit(string name, Action<string, string, Point> visit) {
            let player = new Player(name).Info();
            if (player == null) { return; }
            let entity = new Entity(player.Uuid).Info();
            if (entity == null) { return; }
            visit(name, entity.Dimension, entity.Pos);
        }
        static void Position(BlockPos at, Action<BlockPos> visit) {
            visit(at);
        }
    }"#;
    let native = lower("Probe.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(native.code.contains("::yog_api::Point"), "{}", native.code);
    assert!(
        native.code.contains("::yog_api::BlockPos"),
        "{}",
        native.code
    );
    assert!(native.code.contains("v_visit("), "{}", native.code);
    let checked = yog_script_analyze::check("Probe.ys", source);
    yog_script_java::compile("Probe.ys", source, &checked, "yogscript.probe")
        .unwrap_or_else(|e| panic!("{e:#?}"));
}

#[test]
fn native_sdk_handles_keep_one_checked_lexical_subject() {
    let source = r#"mod Probe {
        static i64 WorldRead(string dim) {
            let mut key = dim;
            let world: World = new World(key);
            key = "other";
            return (world.Time() ?? -5_000_000_000) + (world.Time() ?? -5_000_000_000) + (i64)key.Length;
        }
        static bool EntityRead(string uuid) {
            let entity = new Entity(uuid + "");
            return entity.Nbt() != null && entity.Nbt() != null;
        }
        static bool PlayerRead(string name) {
            let player = new Player(name);
            return player.Info() != null && player.Info() != null;
        }
    }"#;
    let native = lower("Probe.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(native.requires_sdk());
    assert!(
        native
            .code
            .contains("let v_world: String = (v_key).to_owned()"),
        "{}",
        native.code
    );
    for (receiver, request) in [
        ("world", "world::Time"),
        ("entity", "entity::Nbt"),
        ("player", "player::Info"),
    ] {
        assert_eq!(
            native
                .code
                .matches(&format!("v_{receiver}.as_str().to_owned()"))
                .count(),
            2
        );
        assert_eq!(
            native
                .code
                .matches(&format!("::yog_api::event::{request}"))
                .count(),
            2
        );
    }
    let checked = yog_script_analyze::check("Probe.ys", source);
    yog_script_java::compile("Probe.ys", source, &checked, "yogscript.probe")
        .unwrap_or_else(|e| panic!("{e:#?}"));
}

#[test]
fn native_sdk_handle_refuses_unchecked_owner_transfer_and_storage() {
    for source in [
        "mod M { static i64 F(string dim) { let mut w = new World(dim); return w.Time() ?? 0; } }",
        "mod M { static i64 F(string dim) { let w = new World(dim); let alias = w; return alias.Time() ?? 0; } }",
        "mod M { static World F(string dim) { let w = new World(dim); return w; } }",
        "mod M { static i64 F(string dim) { let w: Entity = new World(dim); return 0; } }",
        "mod M { static bool F(string name) { let player = new Player(name); return player == new Player(name); } }",
    ] {
        assert!(lower("M.ys", source).is_err(), "{source}");
    }
}

#[test]
fn raw_sdk_requests_preserve_unsigned_array_layout() {
    let source = r#"mod M {
        public static bool Send(string player, string channel, in u8[] payload) =>
            new Player(player).SendToPlayer(channel, in payload);
    }"#;
    let native = lower("M.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(native.requires_sdk());
    assert!(native.code.contains("event::net::SendToPlayer"));
    assert!(native.code.contains("payload: (&(v_payload)[..]).to_vec()"));
    let checked = yog_script_analyze::check("M.ys", source);
    let java = yog_script_java::compile("M.ys", source, &checked, "yogscript.m")
        .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(
        java.source
            .contains("YogServices.Net.SendToPlayer.callScriptBytes(player, channel, payload)"),
        "{}",
        java.source
    );
    for wrong in ["i32[]", "List<u8>"] {
        let bad = source.replace("u8[]", wrong);
        assert!(lower("M.ys", &bad).is_err(), "{bad}");
    }
}

#[test]
fn raw_broadcast_is_one_sdk_call_on_both_backends() {
    let source = r#"mod M {
        public static bool Broadcast(string channel, in u8[] payload) =>
            Net.BroadcastToPlayers(channel, in payload);
    }"#;
    let native = lower("M.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(native.requires_sdk());
    assert_eq!(
        native
            .code
            .matches("event::net::BroadcastToPlayers")
            .count(),
        1
    );
    assert!(native.code.contains("payload: (&(v_payload)[..]).to_vec()"));
    let checked = yog_script_analyze::check("M.ys", source);
    let java = yog_script_java::compile("M.ys", source, &checked, "yogscript.m")
        .unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        java.source
            .matches("YogServices.Net.BroadcastToPlayers.callScriptBytes(channel, payload)")
            .count(),
        1,
        "{}",
        java.source
    );
}

#[test]
fn raw_readonly_arrays_forward_through_authored_stateless_calls() {
    let source = r#"mod M {
        public static bool Send(string player, string channel, in u8[] payload) =>
            new Player(player).SendToPlayer(channel, in payload);
        public static bool Forward(string player, string channel, in u8[] payload) =>
            Send(player, channel, in payload);
    }"#;
    let native = lower("M.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(native.requires_sdk());
    assert!(native.code.contains("ys_Send"), "{}", native.code);
    let checked = yog_script_analyze::check("M.ys", source);
    let java = yog_script_java::compile("M.ys", source, &checked, "yogscript.m")
        .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(
        java.source.contains("Send(player, channel, payload)"),
        "{}",
        java.source
    );
}

#[test]
fn stateless_readonly_lists_use_the_same_checked_sequence_loan() {
    let source = r#"using System.Collections.Generic;
    mod M {
        public static i32 Sum(in List<i32> values) {
            let mut result = 0;
            foreach (let value in values) { result += value; }
            return result;
        }
        public static i32 Forward(in List<i32> values) => Sum(in values);
    }"#;
    let native = lower("M.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(native.code.contains("v_values: &[i32]"), "{}", native.code);
}
