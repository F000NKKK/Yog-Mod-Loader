//! Exercise the real authored System.Logging rule selector on the JVM,
//! against the same precedence cases as the source SDK native rules.
mod support;

#[test]
fn logging_rules_match_native_precedence() {
    let Some(result) = support::run(
        &[(
            "LoggingRuleProbe.ys",
            include_str!("fixtures/LoggingRuleProbe.ys"),
        )],
        r#"((java.util.function.Supplier<String>) () -> {
            String[][] cases = {
                {"other",null,"outside","Information"},
                {"other",null,"aPP.render","Warning"},
                {"other",null,"app.network.tcp","Error"},
                {"other","Game","app.network.tcp","Debug"},
                {"Game",null,"APP.Network","None"},
                {"Game",null,"AppXYZNetwork","None"},
                {"Game",null,"AppXYZNetwork.","Debug"},
                {"game",null,"AppXYZNetwork","Warning"},
                {"Game",null,"a","Debug"},
                {"Game",null,"AA","Error"},
                {"other",null,"äpp.graphics","Debug"},
                {"other",null,"APP","Warning"}
            };
            for (var c : cases) {
                var level = t.LoggingRuleProbeScript.LoggingRuleProbe.Select(c[0],c[1],c[2]);
                if (!level.toString().equals(c[3])) return c[2] + ":" + level.toString();
            }
            if (!t.LoggingRuleProbeScript.LoggingRuleProbe.UnicodeTie().toString().equals("Warning")) return "unicode tie";
            for (int i = 0; i <= 6; i++) {
                var level = dev.yog.script.logging.LogLevel.of(i);
                boolean enabled = t.LoggingRuleProbeScript.LoggingRuleProbe.Predicate("Full.Provider","Network.Inbound",level);
                if (enabled != (level == dev.yog.script.logging.LogLevel.Error)) return "predicate:" + level;
            }
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
