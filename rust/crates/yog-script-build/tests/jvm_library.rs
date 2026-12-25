//! The System library run on the JVM: tasks, LINQ over async sequences,
//! logging, formatting — each source compiled, run, its result checked.

mod support;

use yog_ids::script_problem::LOG_BY_METHOD;

/// `Task.WhenAll` of tasks with results: their results, in order, as an
/// array of their type; `WhenAny` the first done.
#[test]
fn when_all_gives_results() {
    let src = "using System.Threading.Tasks;\n\
               public static class R {\n\
                   static async Task<i32> Twice(i32 n) { await Task.Yield(); return n * 2; }\n\
                   public static string Run() {\n\
                       let all = Task.WhenAll(Twice(1), Twice(2), Twice(3)).Result;\n\
                       let names = Task.WhenAll(Task.FromResult(\"a\"), Task.FromResult(\"b\")).Result;\n\
                       let first = Task.WhenAny(Task.FromResult(9)).Result.Result;\n\
                       return all[0] + all[1] + all[2] + \" \" + names[1] + \" \" + first;\n\
                   }\n\
               }\n";
    let Some(out) = support::run(&[("R.ys", src)], "t.RScript.R.Run()") else {
        return;
    };
    assert_eq!(out, "12 b 9");
}

/// LINQ over `IAsyncEnumerable<T>`: lazy filters and projections, values
/// awaited (`CountAsync`, `ToArrayAsync` of the items' own type).
#[test]
fn async_linq() {
    let src = "using System.Linq;\n\
               using System.Threading.Tasks;\n\
               public static class Q {\n\
                   static async IAsyncEnumerable<i32> Numbers(i32 n) {\n\
                       for (let mut i = 1; i <= n; i += 1) { await Task.Yield(); yield return i; }\n\
                   }\n\
                   static async Task<string> Go() {\n\
                       let evens = await Numbers(10).Where(x => x % 2 == 0).Select(x => x * 10).ToArrayAsync();\n\
                       let count = await Numbers(10).Skip(3).Take(4).CountAsync();\n\
                       let first = await Numbers(5).FirstAsync();\n\
                       let any = await Numbers(3).AnyAsync(x => x > 2);\n\
                       let sum = await new i32[] { 1, 2, 3 }.ToAsyncEnumerable().SumAsync();\n\
                       return evens[0] + \",\" + evens[4] + \" \" + count + \" \" + first + \" \" + any + \" \" + sum;\n\
                   }\n\
                   public static string Run() => Go().Result;\n\
               }\n";
    let Some(out) = support::run(&[("Q.ys", src)], "t.QScript.Q.Run()") else {
        return;
    };
    assert_eq!(out, "20,100 4 1 True 6");
}

/// `System.Logging`: a factory of a provider, its minimum level and
/// filters, message templates, scopes, `LoggerMessage`, a queued provider.
#[test]
fn logging() {
    let src = "using System.Logging;\n\
               using System.Threading;\n\
               using System.Threading.Tasks;\n\
               public readonly sealed class Sink : ILoggerProvider, ISupportExternalScope {\n\
                   public readonly Lock<List<string>> Lines = new Lock<List<string>>(new List<string>());\n\
                   private readonly Once<IExternalScopeProvider> _scopes = new Once<IExternalScopeProvider>();\n\
                   public readonly ILogger CreateLogger(string categoryName) => new SinkLogger(this, categoryName);\n\
                   public readonly void SetScopeProvider(IExternalScopeProvider scopeProvider) { _scopes.TrySet(scopeProvider); }\n\
                   public readonly string Scopes() {\n\
                       let mut text = \"\";\n\
                       let provider = _scopes.Get();\n\
                       if (provider != null) { provider.ForEachScope((scope, state) => { text = text + \"[\" + scope + \"]\"; }, 0); }\n\
                       return text;\n\
                   }\n\
                   public void Dispose() { }\n\
               }\n\
               public readonly sealed class SinkLogger(Sink sink, string category) : ILogger {\n\
                   public readonly void Log<TState>(LogLevel logLevel, EventId eventId, TState state, Error? error, Func<TState, Error?, string> formatter) {\n\
                       let line = logLevel + \" \" + category + sink.Scopes() + \": \" + formatter(state, error);\n\
                       lock (sink.Lines, ref let lines) { lines.Add(line); }\n\
                   }\n\
                   public readonly bool IsEnabled(LogLevel logLevel) => true;\n\
                   public readonly IDisposable? BeginScope<TState>(TState state) => null;\n\
               }\n\
               public readonly sealed class Memory : QueuedLoggerProvider {\n\
                   public readonly Lock<List<string>> Written = new Lock<List<string>>(new List<string>());\n\
                   protected override async Task WriteAsync(QueuedEntry entry) {\n\
                       await Task.Yield();\n\
                       lock (Written, ref let w) { w.Add(entry.Message); }\n\
                   }\n\
               }\n\
               public static class L {\n\
                   public static string Run() {\n\
                       let sink = new Sink();\n\
                       let factory = LoggerFactory.Create(b => {\n\
                           b.AddProvider(sink);\n\
                           b.SetMinimumLevel(LogLevel.Debug).AddFilter(\"Noisy\", LogLevel.Error);\n\
                       });\n\
                       let log = factory.CreateLogger(\"App\");\n\
                       log.LogTrace(\"hidden\");\n\
                       log.LogInformation(\"Moved {Count} items to {Target}\", 3, \"chest\");\n\
                       let count = 4;\n\
                       let target = \"barrel\";\n\
                       let weight = 2.25;\n\
                       log.LogInformation(\"Moved {count} items to {target}, {weight,6:F1} kg\");\n\
                       using (let scope = log.BeginScope(\"Request {Id}\", 7)) {\n\
                           log.LogWarning(\"inside\");\n\
                       }\n\
                       factory.CreateLogger(\"Noisy.Part\").LogWarning(\"dropped\");\n\
                       let said = LoggerMessage.Define<i32>(LogLevel.Error, 5, \"Failed {Code}\");\n\
                       said(log, 42, null);\n\
                       let memory = new Memory();\n\
                       let queued = memory.CreateLogger(\"Q\");\n\
                       queued.LogInformation(\"one {N}\", 1);\n\
                       queued.LogInformation(\"two\");\n\
                       memory.FlushAsync().Wait();\n\
                       let mut text = \"\";\n\
                       lock (sink.Lines, ref let lines) { text = string.Join(\" | \", lines); }\n\
                       lock (memory.Written, ref let w) { text = text + \" || \" + string.Join(\",\", w); }\n\
                       return text + \" || \" + NullLogger.Instance.IsEnabled(LogLevel.Critical);\n\
                   }\n\
               }\n";
    // `LogInformation` & co. warned of: `[LoggerMessage]` methods are faster.
    let Some(out) = support::run_warned(&[("L.ys", src)], "t.LScript.L.Run()", &[LOG_BY_METHOD])
    else {
        return;
    };
    assert_eq!(
        out,
        "Information App: Moved 3 items to chest | Information App: Moved 4 items to barrel,    2.3 kg | Warning App[Request 7]: inside | Error App: Failed 42 || one 1,two || False"
    );
}

/// `[LoggerMessage]` methods: their bodies generated — the level checked
/// first, a typed state, the message formatted by compiled code; a
/// provider reads the values by name. Static (the logger a parameter) and
/// instance (a field's) forms, a `LogLevel` parameter, an error.
#[test]
fn logger_message_methods() {
    let src = "using System.Logging;\n\
               using System.Collections.Generic;\n\
               using System.Threading;\n\
               public readonly sealed class Sink : ILoggerProvider {\n\
                   public readonly Lock<List<string>> Lines = new Lock<List<string>>(new List<string>());\n\
                   public readonly ILogger CreateLogger(string categoryName) => new SinkLogger(this);\n\
                   public void Dispose() { }\n\
               }\n\
               public readonly sealed class SinkLogger(Sink sink) : ILogger {\n\
                   public readonly void Log<TState>(LogLevel logLevel, EventId eventId, TState state, Error? error, Func<TState, Error?, string> formatter) {\n\
                       let mut names = \"\";\n\
                       if (state is IReadOnlyList<KeyValuePair<string, object?>> values) {\n\
                           foreach (let pair in values) { names = names + pair.Key + \"=\" + pair.Value + \";\"; }\n\
                       }\n\
                       let line = logLevel + \" \" + eventId.Id + \":\" + eventId.Name + \" \" + formatter(state, error) + \" [\" + names + \"]\" + (error == null ? \"\" : \" !\");\n\
                       lock (sink.Lines, ref let lines) { lines.Add(line); }\n\
                   }\n\
                   public readonly bool IsEnabled(LogLevel logLevel) => logLevel >= LogLevel.Information;\n\
                   public readonly IDisposable? BeginScope<TState>(TState state) => null;\n\
               }\n\
               public static partial class Log {\n\
                   [LoggerMessage(3, LogLevel.Information, \"Moved {Count} items to {Target}, {Weight,6:F1} kg\")]\n\
                   public static partial void Moved(ILogger logger, i32 count, string target, f64 weight);\n\
                   [LoggerMessage(LogLevel.Debug, \"hidden {X}\")]\n\
                   public static partial void Hidden(ILogger logger, i32 x);\n\
                   [LoggerMessage(message: \"At {Level} \\{braces\\}\")]\n\
                   public static partial void Leveled(ILogger logger, LogLevel lvl, string level, Error? error);\n\
               }\n\
               public readonly sealed class Mover(ILogger logger) {\n\
                   [LoggerMessage(LogLevel.Warning, \"Stuck at {Pos}\")]\n\
                   public partial void Stuck(i32 pos);\n\
               }\n\
               public static class M {\n\
                   public static string Run() {\n\
                       let sink = new Sink();\n\
                       let log = sink.CreateLogger(\"App\");\n\
                       Log.Moved(log, 3, \"chest\", 2.25);\n\
                       Log.Hidden(log, 1);\n\
                       Log.Leveled(log, LogLevel.Error, \"top\", new Error(\"boom\"));\n\
                       new Mover(log).Stuck(7);\n\
                       let mut text = \"\";\n\
                       lock (sink.Lines, ref let lines) { text = string.Join(\" | \", lines); }\n\
                       return text;\n\
                   }\n\
               }\n";
    let Some(out) = support::run(&[("M.ys", src)], "t.MScript.M.Run()") else {
        return;
    };
    assert_eq!(
        out,
        "Information 3:Moved Moved 3 items to chest,    2.3 kg [Count=3;Target=chest;Weight=2.25;{OriginalFormat}=Moved {Count} items to {Target}, {Weight,6:F1} kg;] | \
         Error 0:Leveled At top {braces} [Level=top;{OriginalFormat}=At {Level} {{braces}};] ! | \
         Warning 0:Stuck Stuck at 7 [Pos=7;{OriginalFormat}=Stuck at {Pos};]"
    );
}

/// The game's log as a provider: added by `AddGameLog`, aliased `Game` in
/// the rules (its writing is the game's, not run here).
#[test]
fn game_log_provider() {
    let src = "using System.Logging;\n\
               using Yog;\n\
               public static class G {\n\
                   public static string Run() {\n\
                       let factory = LoggerFactory.Create(b => {\n\
                           b.AddGameLog().AddFilter((provider, category, level) => provider != null);\n\
                       });\n\
                       let log = factory.CreateLogger(\"Pipes\");\n\
                       return \"made\";\n\
                   }\n\
               }\n";
    let Some(out) = support::run(&[("G.ys", src)], "t.GScript.G.Run()") else {
        return;
    };
    assert_eq!(out, "made");
}

/// .NET's formatting: `{x,5:F2}` holes, numbers' `ToString(format)`
/// (standard and custom), `string.Format`.
#[test]
fn formatting() {
    let src = "public static class F {\n\
                   public static string Run() {\n\
                       let x = 1234.5678;\n\
                       let n = 42;\n\
                       let a = \"[{x:F2}] [{n,5}] [{n,-5}] [{n:X4}] [{-1:X}] [{x:N1}] [{0.256:P1}] [{x:E3}] [{n:D5}] [{x:0.0}] [{x:#,##0}]\";\n\
                       let b = string.Format(\"\"\"{0} + {1,4:F1} = {{{2}}}\"\"\", n, 2.25, true);\n\
                       let c = 255.ToString(\"x\") + \" \" + (12345678901i64).ToString(\"N0\") + \" \" + ((decimal)0.5).ToString(\"F3\") + \" \" + 1.5e-7.ToString(\"G\");\n\
                       return a + \" | \" + b + \" | \" + c;\n\
                   }\n\
               }\n";
    let Some(out) = support::run(&[("F.ys", src)], "t.FScript.F.Run()") else {
        return;
    };
    assert_eq!(
        out,
        "[1234.57] [   42] [42   ] [002A] [FFFFFFFF] [1,234.6] [25.6 %] [1.235E+003] [00042] [1234.6] [1,235] | 42 +  2.3 = {True} | ff 12,345,678,901 0.500 1.5E-07"
    );
}

/// `await using`: the value's `DisposeAsync` awaited where what follows
/// ends — its block's end, an early `return`, a body's end; `null` skipped.
#[test]
fn await_using() {
    let src = "using System.Threading;\n\
               using System.Threading.Tasks;\n\
               public readonly sealed class Res(string name, Lock<List<string>> log) : IAsyncDisposable {\n\
                   public async Task DisposeAsync() {\n\
                       await Task.Yield();\n\
                       lock (log, ref let l) { l.Add(name); }\n\
                   }\n\
               }\n\
               public static class U {\n\
                   static async Task<i32> Use(Lock<List<string>> log, bool early) {\n\
                       await using let a = new Res(\"a\", log);\n\
                       await using (let b = new Res(\"b\", log)) {\n\
                           lock (log, ref let l) { l.Add(\"body\"); }\n\
                       }\n\
                       Res? none = null;\n\
                       await using let c = none;\n\
                       if (early) {\n\
                           return 1;\n\
                       }\n\
                       lock (log, ref let l) { l.Add(\"end\"); }\n\
                       return 2;\n\
                   }\n\
                   public static string Run() {\n\
                       let log = new Lock<List<string>>(new List<string>());\n\
                       let x = Use(log, true).Result;\n\
                       let y = Use(log, false).Result;\n\
                       let mut text = \"\";\n\
                       lock (log, ref let l) { text = string.Join(\",\", l); }\n\
                       return x + \" \" + y + \" \" + text;\n\
                   }\n\
               }\n";
    let Some(out) = support::run(&[("U.ys", src)], "t.UScript.U.Run()") else {
        return;
    };
    assert_eq!(out, "1 2 body,b,a,body,b,end,a");
}

/// Content's typed ids on the JVM: their text (qualified when written
/// without a namespace), their parts, generic code taking any kind.
#[test]
fn content_ids() {
    let src = "using Yog;\n\
               public static class K {\n\
                   static string Path<T>(ContentId<T> id) => id.Path;\n\
                   public static string Run() {\n\
                       let stick = new ItemId(\"stick\");\n\
                       let name = \"minecraft:oak_log\";\n\
                       let log = new BlockId(name);\n\
                       let made = new BlockId(\"oak\" + \"_planks\");\n\
                       let logs = new TagId<BlockId>(\"logs\");\n\
                       return stick.Id + \" \" + stick.Namespace + \" \" + Path(log) + \" \" + made.Id + \" \" + (stick.Id == \"minecraft:stick\") + \" \" + logs.Id + \" \" + Path(logs);\n\
                   }\n\
               }\n";
    let Some(out) = support::run(&[("K.ys", src)], "t.KScript.K.Run()") else {
        return;
    };
    assert_eq!(
        out,
        "minecraft:stick minecraft oak_log minecraft:oak_planks True minecraft:logs logs"
    );
}

#[test]
fn queued_logger_flush_and_dispose_track_the_inner_drain_and_failure() {
    let source = r#"using System.Logging;
using System.Threading.Tasks;
public readonly sealed class GatedSink : QueuedLoggerProvider {
    public readonly TaskCompletionSource Entered = new TaskCompletionSource();
    public readonly TaskCompletionSource Gate = new TaskCompletionSource();
    protected override Task WriteAsync(QueuedEntry entry) {
        Entered.TrySetResult();
        return Gate.Task;
    }
}"#;
    let Some(result) = support::run(
        &[("GatedSink.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        var timeout = dev.yog.script.TimeSpan.FromSeconds(3);
        var good = new t.GatedSinkScript.GatedSink();
        var log = good.CreateLogger("test");
        dev.yog.script.logging.LoggerExtensions.LogInformation(log,"event",new Object[]{});
        if(!good.Entered.Task().Wait(timeout)) return "writer did not start";
        var flushed = good.FlushAsync();
        var disposing = good.DisposeAsync();
        if(flushed.IsCompleted() || disposing.IsCompleted()) return "premature flush or dispose";
        good.Gate.SetResult();
        if(!flushed.Wait(timeout) || !disposing.Wait(timeout)) return "drain did not complete";
        if(!good.FlushAsync().Wait(timeout)) return "flush after disposal hangs";
        var bad = new t.GatedSinkScript.GatedSink();
        var failingLog = bad.CreateLogger("test");
        dev.yog.script.logging.LoggerExtensions.LogInformation(failingLog,"event",new Object[]{});
        if(!bad.Entered.Task().Wait(timeout)) return "failing writer did not start";
        var first = bad.FlushAsync();
        var second = bad.FlushAsync();
        if(first.IsCompleted() || second.IsCompleted()) return "premature flushing before failure";
        bad.Gate.SetException(new dev.yog.script.Error("sink failed"));
        for(var pending : new dev.yog.script.threading.tasks.Task[]{first, second, bad.FlushAsync(), bad.DisposeAsync()}) {
            try {
                pending.Wait(timeout);
                return "failed drain did not fail its waiter";
            } catch(RuntimeException expected) {
                if(!pending.IsFaulted() || !String.valueOf(pending.failureOf()).contains("sink failed")) return "wrong failure";
            }
        }
        var cancelled = new t.GatedSinkScript.GatedSink();
        var cancelLog = cancelled.CreateLogger("test");
        dev.yog.script.logging.LoggerExtensions.LogInformation(cancelLog,"event",new Object[]{});
        if(!cancelled.Entered.Task().Wait(timeout)) return "cancellable writer did not start";
        var cancellationFlush = cancelled.FlushAsync();
        cancelled.Gate.SetCanceled();
        for(var pending : new dev.yog.script.threading.tasks.Task[]{cancellationFlush, cancelled.FlushAsync(), cancelled.DisposeAsync()}) {
            try {pending.Wait(timeout); return "cancelled writer did not cancel its waiter";}
            catch(java.util.concurrent.CancellationException expected) {
                if(!pending.IsCanceled() || pending.IsFaulted()) return "wrong cancelled writer status";
            }
        }
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn queued_target_flush_waits_for_buffered_io_and_propagates_failure() {
    let source = r#"using System.Logging;
using System.Threading;
using System.Threading.Tasks;
public readonly sealed class BufferedSink : QueuedLoggerProvider {
    public readonly Atomic<i32> Written = new Atomic<i32>(0);
    public readonly Atomic<i32> Flushed = new Atomic<i32>(0);
    public readonly TaskCompletionSource Entered = new TaskCompletionSource();
    public readonly TaskCompletionSource Gate = new TaskCompletionSource();
    public BufferedSink() : base(16, 4) {}
    protected override Task WriteAsync(QueuedEntry entry) {
        Written.Increment();
        return Task.CompletedTask;
    }
    protected override async Task FlushTargetAsync() {
        Entered.TrySetResult();
        await Gate.Task;
        Flushed.Store(Written.Load());
    }
}"#;
    let Some(result) = support::run(
        &[("BufferedSink.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        var timeout = dev.yog.script.TimeSpan.FromSeconds(3);
        var sink = new t.BufferedSinkScript.BufferedSink();
        var logger = sink.CreateLogger("test");
        var first = sink.FlushAsync();
        if(!sink.Entered.Task().Wait(timeout) || first.IsCompleted()) return "early empty flush";
        dev.yog.script.logging.LoggerExtensions.LogInformation(logger,"event",new Object[]{});
        var second = sink.FlushAsync();
        if(second.IsCompleted() || sink.Flushed.Load()!=0) return "premature marker";
        sink.Gate.SetResult();
        if(!first.Wait(timeout) || !second.Wait(timeout) || sink.Flushed.Load()!=1) return "buffer not flushed";
        dev.yog.script.logging.LoggerExtensions.LogInformation(logger,"tail",new Object[]{});
        if(!sink.DisposeAsync().Wait(timeout) || sink.Flushed.Load()!=2) return "shutdown did not flush";
        var bad = new t.BufferedSinkScript.BufferedSink();
        var badLogger = bad.CreateLogger("test");
        dev.yog.script.logging.LoggerExtensions.LogInformation(badLogger,"event",new Object[]{});
        var barrier = bad.FlushAsync();
        if(!bad.Entered.Task().Wait(timeout) || barrier.IsCompleted()) return "early failure";
        var later = bad.FlushAsync();
        bad.Gate.SetException(new dev.yog.script.Error("target flush failed"));
        for(var pending : new dev.yog.script.threading.tasks.Task[]{barrier, later, bad.DisposeAsync()}) {
            try {pending.Wait(timeout); return "failed flush succeeded";}
            catch(RuntimeException expected) {
                if(!pending.IsFaulted() || !String.valueOf(pending.failureOf()).contains("target flush failed")) return "wrong failure";
            }
        }
        var finalBad = new t.BufferedSinkScript.BufferedSink();
        dev.yog.script.logging.LoggerExtensions.LogInformation(finalBad.CreateLogger("test"),"tail",new Object[]{});
        var closing = finalBad.DisposeAsync();
        if(!finalBad.Entered.Task().Wait(timeout) || closing.IsCompleted()) return "shutdown early";
        finalBad.Gate.SetException(new dev.yog.script.Error("final flush failed"));
        for(var pending : new dev.yog.script.threading.tasks.Task[]{closing, finalBad.FlushAsync()}) {
            try {pending.Wait(timeout); return "final flush succeeded";}
            catch(RuntimeException expected) {
                if(!pending.IsFaulted() || !String.valueOf(pending.failureOf()).contains("final flush failed")) return "wrong final failure";
            }
        }
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn bounded_logger_drops_only_excess_entries_without_losing_flush_markers() {
    let source = r#"using System.Logging;
using System.Threading;
using System.Threading.Tasks;
public readonly sealed class BoundedSink : QueuedLoggerProvider {
    public readonly TaskCompletionSource Entered = new TaskCompletionSource();
    public readonly TaskCompletionSource Gate = new TaskCompletionSource();
    public readonly Atomic<i32> Written = new Atomic<i32>(0);
    public BoundedSink(i32 capacity) : base(capacity) { }
    protected override async Task WriteAsync(QueuedEntry entry) {
        Entered.TrySetResult();
        await Gate.Task;
        Written.Increment();
    }
}"#;
    let Some(result) = support::run(
        &[("BoundedSink.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        var timeout = dev.yog.script.TimeSpan.FromSeconds(4);
        for(int capacity : new int[]{2,257}) {
        var sink = new t.BoundedSinkScript.BoundedSink(capacity);
        var logger = sink.CreateLogger("bounded");
        dev.yog.script.logging.LoggerExtensions.LogInformation(logger,"first",new Object[]{});
        if(!sink.Entered.Task().Wait(timeout)) return "writer did not start";
        var pool = java.util.concurrent.Executors.newFixedThreadPool(8);
        try {
            var futures = new java.util.ArrayList<java.util.concurrent.Future<?>>();
            for(int i=0;i<8;i++) futures.add(pool.submit(() -> {
                for(int n=0;n<125;n++) dev.yog.script.logging.LoggerExtensions.LogInformation(logger,"burst",new Object[]{});
            }));
            for(var f:futures) f.get(3,java.util.concurrent.TimeUnit.SECONDS);
            if(sink.Capacity()!=capacity || sink.DroppedCount()!=(1001-capacity) || sink.Written.Load()!=0) return "admission exceeded capacity";
            var flush = sink.FlushAsync();
            if(flush.IsCompleted()) return "flush marker lost";
            sink.Gate.SetResult();
            if(!flush.Wait(timeout) || sink.Written.Load()!=capacity) return "drain lost accepted events";
            dev.yog.script.logging.LoggerExtensions.LogInformation(logger,"after flush",new Object[]{});
            if(!sink.FlushAsync().Wait(timeout) || sink.Written.Load()!=capacity+1) return "capacity was not released";
            if(!sink.DisposeAsync().Wait(timeout) || sink.DroppedCount()!=(1001-capacity)) return "unexpected dropped entries";
        } catch(Exception e) { return e.toString(); }
        finally { pool.shutdownNow(); sink.Gate.TrySetResult(); }
        }
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn generic_numeric_operands_compare_values_not_box_identity() {
    let source = r#"public static class Comparisons {
        public static bool Run() {
            let mut numbers = new List<i32>();
            numbers.Add(123456); numbers.Add(123456); numbers.Add(123457);
            let a = numbers[0]; let b = numbers[1];
            if (a != b || numbers[0] != numbers[1] || numbers[0] == numbers[2]) { return false; }
            let mut doubles = new List<f64>();
            doubles.Add(4.5); doubles.Add(4.5); doubles.Add(-0.0); doubles.Add(0.0);
            if (doubles[0] != doubles[1] || doubles[2] != doubles[3]) { return false; }
            let nan = 0.0 / 0.0;
            doubles.Add(nan); doubles.Add(nan);
            return doubles[4] != doubles[5];
        }
    }"#;
    let Some(result) = support::run(
        &[("Comparisons.ys", source)],
        "t.ComparisonsScript.Comparisons.Run()",
    ) else {
        return;
    };
    assert_eq!(result, "true");
}

#[test]
fn queued_logger_fault_releases_inflight_and_pending_before_publishing_completion() {
    let source = r#"using System.Logging;
using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;
public readonly sealed class FailingBatchSink : QueuedLoggerProvider {
    public readonly Atomic<i32> Calls = new Atomic<i32>(0);
    public readonly Atomic<i32> InBatch = new Atomic<i32>(0);
    public readonly TaskCompletionSource FirstEntered = new TaskCompletionSource();
    public readonly TaskCompletionSource FirstGate = new TaskCompletionSource();
    public readonly TaskCompletionSource Entered = new TaskCompletionSource();
    public readonly TaskCompletionSource Gate = new TaskCompletionSource();
    public FailingBatchSink(i32 batch, bool structured) : base(16, batch, structured) {}
    protected override Task WriteAsync(QueuedEntry entry) => Write(1);
    protected override Task WriteBatchAsync(IReadOnlyList<QueuedEntry> entries) => Write(entries.Count);
    protected override Task WriteStructuredAsync(StructuredLogEntry entry) => Write(1);
    protected override Task WriteStructuredBatchAsync(IReadOnlyList<StructuredLogEntry> entries) => Write(entries.Count);
    private Task Write(i32 count) {
        if (Calls.Increment() == 1) {
            FirstEntered.TrySetResult();
            return FirstGate.Task;
        }
        InBatch.Store(count);
        Entered.TrySetResult();
        return Gate.Task;
    }
}"#;
    let Some(result) = support::run(
        &[("FailingBatchSink.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        var timeout = dev.yog.script.TimeSpan.FromSeconds(4);
        var context = new dev.yog.script.threading.SynchronizationContext() {
            @Override public void Post(dev.yog.script.Action work) {
                // A game/UI thread may stop pumping after admission. The
                // writer must close itself without this context's help.
            }
        };
        for(int batch : new int[]{1,4}) for(boolean cancel : new boolean[]{false,true}) for(boolean structured : new boolean[]{false,true}) {
            var sink = new t.FailingBatchSinkScript.FailingBatchSink(batch,structured);
            var log = sink.CreateLogger("fault");
            var type = dev.yog.script.Type.Of(dev.yog.script.host.String.class);
            var level = dev.yog.script.logging.LogLevel.Information;
            var id = new dev.yog.script.logging.EventId(1,null);
            var formatting = new java.util.concurrent.CountDownLatch(1);
            var release = new java.util.concurrent.CountDownLatch(1);
            var pool = java.util.concurrent.Executors.newSingleThreadExecutor();
            try {
                dev.yog.script.threading.SynchronizationContext.SetSynchronizationContext(context);
                log.Log(type,level,id,"first",null,(m,e)->m);
                dev.yog.script.threading.SynchronizationContext.SetSynchronizationContext(null);
                if(!sink.FirstEntered.Task().Wait(timeout)) return "first write not started";
                for(int i=0;i<9;i++) log.Log(type,level,id,"queued",null,(m,e)->m);
                try {log.Log(type,level,id,"bad formatter",null,(m,e)->{throw new IllegalArgumentException("formatter failed");});return "formatter failure lost";}
                catch(IllegalArgumentException expected) {if(sink._accepted.Load()!=10) return "formatter reservation leaked";}
                var held = pool.submit(() -> log.Log(type,level,id,"held",null,(m,e)->{
                    formatting.countDown();
                    try {if(!release.await(4,java.util.concurrent.TimeUnit.SECONDS)) throw new IllegalStateException("formatter timeout");}
                    catch(InterruptedException ex) {throw new IllegalStateException(ex);}
                    return m;
                }));
                if(!formatting.await(4,java.util.concurrent.TimeUnit.SECONDS)) return "formatter not entered";
                sink.FirstGate.SetResult();
                if(!sink.Entered.Task().Wait(timeout) || sink.InBatch.Load()!=batch) return "wrong batch";
                var flush = sink.FlushAsync();
                var later = sink.FlushAsync();
                if(flush.IsCompleted() || later.IsCompleted()) return "premature flush";
                if(cancel) sink.Gate.SetCanceled();
                else sink.Gate.SetException(new dev.yog.script.Error("target failed"));
                for(var pending : new dev.yog.script.threading.tasks.Task[]{flush,later}) {
                    try {pending.Wait(timeout); return "failed writer succeeded";}
                    catch(java.util.concurrent.CancellationException expected) {
                        if(!cancel || !pending.IsCanceled()) return "wrong cancelled result";
                    }
                    catch(RuntimeException expected) {
                        if(cancel || !pending.IsFaulted() || !String.valueOf(pending.failureOf()).contains("target failed")) return "wrong failure";
                    }
                }
                // Read internals only in this test: the one producer still
                // formatting owns the sole reservation that may remain.
                if(!sink._closing.Load() || sink._accepted.Load()!=1 ||
                    !sink._queue.Reader().Completion().IsCompleted()) return "completion before drain cleanup: "+sink._accepted.Load();
                var lateFormats = new java.util.concurrent.atomic.AtomicInteger();
                log.Log(type,level,id,"late",null,(m,e)->{lateFormats.incrementAndGet();return m;});
                release.countDown();
                held.get(4,java.util.concurrent.TimeUnit.SECONDS);
                if(lateFormats.get()!=0 || sink._accepted.Load()!=0 || sink.DroppedCount()!=0 ||
                    sink.Calls.Load()!=2) return "reservation or admission leaked";
                var disposing = sink.DisposeAsync();
                try {disposing.Wait(timeout); return "dispose lost writer outcome";}
                catch(java.util.concurrent.CancellationException expected) {if(!cancel || !disposing.IsCanceled()) return "wrong disposal cancellation";}
                catch(RuntimeException expected) {if(cancel || !disposing.IsFaulted() || !String.valueOf(disposing.failureOf()).contains("target failed")) return "wrong disposal failure";}
            } catch(Exception e) {return e.toString();}
            finally {
                dev.yog.script.threading.SynchronizationContext.SetSynchronizationContext(null);
                release.countDown(); sink.FirstGate.TrySetResult(); sink.Gate.TrySetResult();
                pool.shutdownNow();
            }
        }
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
