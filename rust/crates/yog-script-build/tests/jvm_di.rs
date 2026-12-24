//! The authored dependency-injection library, compiled to Java and run on the JVM.
mod support;

const SOURCE: &[(&str, &str)] = &[(
    "DependencyInjection.ys",
    include_str!("fixtures/DependencyInjection.ys"),
)];

#[test]
fn typed_handles_are_shared_by_their_declared_lifetime() {
    let Some(output) = support::run(SOURCE, "t.DependencyInjectionScript.Probe.Lifetimes()") else {
        return;
    };
    assert_eq!(output, "true");
}

#[test]
fn different_closed_generic_types_have_distinct_registrations() {
    let Some(output) = support::run(SOURCE, "t.DependencyInjectionScript.Probe.ClosedGenerics()")
    else {
        return;
    };
    assert_eq!(output, "true");
}

#[test]
fn typed_dependency_pairs_compose() {
    let Some(output) = support::run(SOURCE, "t.DependencyInjectionScript.Probe.Paired()") else {
        return;
    };
    assert_eq!(output, "true");
}

#[test]
fn separate_builds_never_share_singletons() {
    let Some(output) = support::run(SOURCE, "t.DependencyInjectionScript.Probe.Isolated()") else {
        return;
    };
    assert_eq!(output, "true");
}

#[test]
fn the_graph_rejects_bad_registrations() {
    for (name, expected) in [
        ("Missing", "missing service"),
        ("Duplicate", "duplicate service"),
        ("Cycle", "dependency cycle"),
        ("Captive", "singleton captures scoped dependency"),
        ("Disposed", "scope is disposed"),
    ] {
        let expr = format!(
            "((java.util.function.Supplier<String>) () -> {{ try {{ t.DependencyInjectionScript.Probe.{name}(); return \"accepted\"; }} catch (dev.yog.script.YsPanic p) {{ return p.getMessage(); }} }}).get()"
        );
        let Some(output) = support::run(SOURCE, &expr) else {
            return;
        };
        assert!(output.starts_with(expected), "{name}: {output}");
    }
}

#[test]
fn asynchronous_activation_is_shared_and_propagates_through_sync_consumers() {
    let source = include_str!("fixtures/AsyncDependencyInjection.ys");
    let Some(result) = support::run(
        &[("AsyncDependencyInjection.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        try {
            var service = dev.yog.script.Type.Of(t.AsyncDependencyInjectionScript.AsyncService.class);
            var consumer = dev.yog.script.Type.Of(t.AsyncDependencyInjectionScript.AsyncConsumer.class);
            var gate = new dev.yog.script.threading.tasks.TaskCompletionSource1<dev.yog.script.Shared<t.AsyncDependencyInjectionScript.AsyncService>>();
            var root = t.AsyncDependencyInjectionScript.AsyncComposition.Build(gate);
            var firstScope = root.CreateScope();
            var secondScope = root.CreateScope();
            try { firstScope.Resolve(consumer); return "sync accepted"; }
            catch (dev.yog.script.YsPanic e) { if (!e.getMessage().contains("async activation required")) return e.getMessage(); }
            var one = firstScope.<t.AsyncDependencyInjectionScript.AsyncConsumer>ResolveAsync(consumer);
            var two = secondScope.<t.AsyncDependencyInjectionScript.AsyncConsumer>ResolveAsync(consumer);
            if (one.IsCompleted() || two.IsCompleted()) return "completed before gate";
            var value = new dev.yog.script.Shared<>(new t.AsyncDependencyInjectionScript.AsyncService());
            gate.SetResult(value);
            if (one.Result().Value().Service() != value || two.Result().Value().Service() != value) return "singleton identity";
            if (!dev.yog.script.Shared.Same(one.Result(), firstScope.<t.AsyncDependencyInjectionScript.AsyncConsumer>ResolveAsync(consumer).Result())) return "scope not cached";
            if (dev.yog.script.Shared.Same(one.Result(), two.Result())) return "scopes shared";
            firstScope.Dispose();
            try { firstScope.<t.AsyncDependencyInjectionScript.AsyncConsumer>ResolveAsync(consumer).Result(); return "disposed accepted"; }
            catch (dev.yog.script.YsPanic e) { if (!e.getMessage().contains("scope is disposed")) return e.getMessage(); }
            return "PASS";
        } catch (Throwable t) { return t.toString(); }
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn concurrent_pending_and_faulted_async_lifetime_cells_do_not_block_or_poison() {
    let Some(result) = support::run(
        &[(
            "AsyncDependencyInjection.ys",
            include_str!("fixtures/AsyncDependencyInjection.ys"),
        )],
        r#"((java.util.function.Supplier<String>) () -> {
        try {
            var type = dev.yog.script.Type.Of(t.AsyncDependencyInjectionScript.AsyncService.class);
            var calls = new java.util.concurrent.atomic.AtomicInteger();
            var gate = new dev.yog.script.threading.tasks.TaskCompletionSource1<dev.yog.script.Shared<t.AsyncDependencyInjectionScript.AsyncService>>();
            var builder = new dev.yog.script.dependencyinjection.ContainerBuilder();
            builder.<t.AsyncDependencyInjectionScript.AsyncService>RegisterAsync(type, dev.yog.script.dependencyinjection.Lifetime.Singleton, () -> {
                calls.incrementAndGet(); return gate.Task();
            });
            var root = builder.Build();
            var pending = new java.util.ArrayList<java.util.concurrent.Future<dev.yog.script.threading.tasks.Task1<dev.yog.script.Shared<t.AsyncDependencyInjectionScript.AsyncService>>>>();
            var executor = java.util.concurrent.Executors.newFixedThreadPool(8);
            try {
                for (int i=0;i<8;i++) pending.add(executor.submit(() -> root.CreateScope().<t.AsyncDependencyInjectionScript.AsyncService>ResolveAsync(type)));
                var tasks = new java.util.ArrayList<dev.yog.script.threading.tasks.Task1<dev.yog.script.Shared<t.AsyncDependencyInjectionScript.AsyncService>>>();
                for (var call : pending) {
                    var task = call.get(2, java.util.concurrent.TimeUnit.SECONDS);
                    if (task.IsCompleted()) return "completed before gate";
                    tasks.add(task);
                }
                if (calls.get()!=1) return "duplicate activation";
                var value=new dev.yog.script.Shared<>(new t.AsyncDependencyInjectionScript.AsyncService());
                gate.SetResult(value);
                for (var task:tasks) if(task.Result()!=value) return "different handle";
            } finally { executor.shutdownNow(); }

            var attempts = new java.util.concurrent.atomic.AtomicInteger();
            var retryBuilder = new dev.yog.script.dependencyinjection.ContainerBuilder();
            retryBuilder.<t.AsyncDependencyInjectionScript.AsyncService>RegisterAsync(type, dev.yog.script.dependencyinjection.Lifetime.Singleton, () -> {
                if (attempts.incrementAndGet()==1) {
                    var failed=new dev.yog.script.threading.tasks.Task1<dev.yog.script.Shared<t.AsyncDependencyInjectionScript.AsyncService>>();
                    failed.fail(new dev.yog.script.YsPanic("first failure",""));
                    return failed;
                }
                return dev.yog.script.threading.tasks.Task.FromResult(new dev.yog.script.Shared<>(new t.AsyncDependencyInjectionScript.AsyncService()));
            });
            var scope=retryBuilder.Build().CreateScope();
            try { scope.ResolveAsync(type).Result(); return "first failure lost"; }
            catch (dev.yog.script.YsPanic e) { if (!e.getMessage().contains("first failure")) return e.getMessage(); }
            var first=scope.ResolveAsync(type).Result(); var second=scope.ResolveAsync(type).Result();
            if(first!=second || attempts.get()!=2) return "failure cached or success retried";
            return "PASS";
        } catch (Throwable t) { return t.toString(); }
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
