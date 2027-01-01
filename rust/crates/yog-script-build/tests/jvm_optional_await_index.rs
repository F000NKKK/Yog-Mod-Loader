mod support;

#[test]
fn optional_index_awaits_only_when_receiver_exists() {
    let source = r#"
using System.Threading.Tasks;
public static class Probe {
    public static i32 Calls = 0;
    private static async Task<i32> Index() {
        Calls += 1;
        await Task.Delay(1);
        return 1;
    }
    public static async Task<i32> Read(i32[]? values) => values?[await Index()] ?? -1;
    public static async Task<i32> Ordinary(i32[] values) => values[await Index()];
    public static async Task<i32[]?> Slice(i32[]? values) => values?[await Index()..^1];
    public static string Run() {
        if (Read(null).Result != -1 || Calls != 0) return "null evaluated index";
        if (Read(new i32[] { 10, 20 }).Result != 20 || Calls != 1) return "non-null index";
        if (Ordinary(new i32[] { 30, 40 }).Result != 40 || Calls != 2) return "ordinary index";
        if (Slice(null).Result != null || Calls != 2) return "null evaluated range";
        let slice = Slice(new i32[] { 10, 20, 30 }).Result;
        if (slice == null || slice.Length != 2 || slice[0] != 20 || slice[1] != 30 || Calls != 3) return "awaited range";
        return "PASS";
    }
}
"#;
    let Some(result) = support::run(&[("Probe.ys", source)], "t.ProbeScript.Probe.Run()") else {
        return;
    };
    assert_eq!(result, "PASS");
}
