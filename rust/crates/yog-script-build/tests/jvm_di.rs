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

#[test]
fn scoped_disposal_is_exclusive_ordered_and_repeatable() {
    let Some(result) = support::run(
        &[
            (
                "AsyncDependencyInjection.ys",
                include_str!("fixtures/AsyncDependencyInjection.ys"),
            ),
            (
                "ScopedCleanup.ys",
                include_str!("fixtures/ScopedCleanup.ys"),
            ),
        ],
        r#"((java.util.function.Supplier<String>) () -> {
        try {
            var service = dev.yog.script.Type.Of(t.AsyncDependencyInjectionScript.AsyncService.class);
            var consumer = dev.yog.script.Type.Of(t.AsyncDependencyInjectionScript.AsyncConsumer.class);
            var activation = new dev.yog.script.threading.tasks.TaskCompletionSource1<dev.yog.script.Shared<t.AsyncDependencyInjectionScript.AsyncService>>();
            var release = new dev.yog.script.threading.tasks.TaskCompletionSource();
            var log = new java.util.concurrent.CopyOnWriteArrayList<String>();
            var scope = t.ScopedCleanupScript.ScopedCleanup.Build(activation, release, log::add).CreateScope();
            var pending = scope.<t.AsyncDependencyInjectionScript.AsyncConsumer>ResolveAsync(consumer);
            if (pending.IsCompleted()) return "activation did not suspend";
            if (!scope.DisposeAsync().IsFaulted() || !log.isEmpty()) return "disposed active scope";
            var retained = new dev.yog.script.Shared<>(new t.AsyncDependencyInjectionScript.AsyncService());
            activation.SetResult(retained);
            var handle = pending.Result();
            if (handle.Value().Service() != retained) return "activation lost";
            var closed = scope.DisposeAsync();
            if (closed.IsCompleted() || !log.equals(java.util.List.of("consumer"))) return "wrong first disposal " + log;
            var pool = java.util.concurrent.Executors.newFixedThreadPool(8);
            try {
                var observations = new java.util.ArrayList<java.util.concurrent.Future<dev.yog.script.threading.tasks.Task>>();
                for (int i = 0; i < 80; i++) observations.add(pool.submit(scope::DisposeAsync));
                for (var observation : observations) if (observation.get(2, java.util.concurrent.TimeUnit.SECONDS) != closed) return "disposal reran";
            } finally { pool.shutdownNow(); }
            if (!scope.ResolveAsync(service).IsFaulted()) return "accepted during close";
            release.SetResult();
            closed.Wait();
            if (!log.equals(java.util.List.of("consumer", "service"))) return "wrong disposal order " + log;
            scope.Dispose();
            if (scope.DisposeAsync() != closed || handle.Value().Service().Value().Number() != 42) return "escaped handle invalid";
            if (!log.equals(java.util.List.of("consumer", "service"))) return "rerun/unused";
            log.clear();
            var root = t.ScopedCleanupScript.ScopedCleanup.Build(activation, release, log::add);
            if (t.ScopedCleanupScript.ScopedCleanup.Use(root).Result() != 42 || !log.equals(java.util.List.of("service"))) return "await using did not dispose";
            return "PASS";
        } catch (Throwable t) { return t.toString(); }
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn scoped_disposal_aggregates_failures_and_keeps_draining() {
    let Some(result) = support::run(
        &[(
            "AsyncDependencyInjection.ys",
            include_str!("fixtures/AsyncDependencyInjection.ys"),
        )],
        r#"((java.util.function.Supplier<String>) () -> {
        try {
            var service = dev.yog.script.Type.Of(t.AsyncDependencyInjectionScript.AsyncService.class);
            var consumer = dev.yog.script.Type.Of(t.AsyncDependencyInjectionScript.AsyncConsumer.class);
            var builder = new dev.yog.script.dependencyinjection.ContainerBuilder();
            var scoped = dev.yog.script.dependencyinjection.Lifetime.Scoped;
            builder.<t.AsyncDependencyInjectionScript.AsyncService>Register(service, scoped, () -> new dev.yog.script.Shared<>(new t.AsyncDependencyInjectionScript.AsyncService()));
            builder.<t.AsyncDependencyInjectionScript.AsyncConsumer>Register(consumer, scoped, () -> new dev.yog.script.Shared<>(new t.AsyncDependencyInjectionScript.AsyncConsumer(new dev.yog.script.Shared<>(new t.AsyncDependencyInjectionScript.AsyncService()))));
            var calls = new java.util.concurrent.atomic.AtomicInteger();
            builder.<t.AsyncDependencyInjectionScript.AsyncService>OnDisposeAsync(service, handle -> {
                calls.incrementAndGet(); throw new dev.yog.script.YsPanic("sync failure", "");
            });
            var suspended = new dev.yog.script.threading.tasks.Task();
            builder.<t.AsyncDependencyInjectionScript.AsyncConsumer>OnDisposeAsync(consumer, handle -> {
                calls.incrementAndGet();
                return suspended;
            });
            var scope = builder.Build().CreateScope();
            scope.Resolve(service); scope.Resolve(consumer);
            var closing = scope.DisposeAsync();
            if (closing.IsCompleted()) return "completed during pending cleanup";
            suspended.fail(new dev.yog.script.YsPanic("async failure", ""));
            if (!closing.IsFaulted() || calls.get() != 2 || closing.failureOf().getSuppressed().length != 2) return "lost failures";
            if (scope.DisposeAsync() != closing || calls.get() != 2) return "cleanup repeated";
            var selfBuilder = new dev.yog.script.dependencyinjection.ContainerBuilder();
            selfBuilder.<t.AsyncDependencyInjectionScript.AsyncService>Register(service, scoped, () -> new dev.yog.script.Shared<>(new t.AsyncDependencyInjectionScript.AsyncService()));
            var self = new java.util.concurrent.atomic.AtomicReference<dev.yog.script.dependencyinjection.Scope>();
            selfBuilder.OnDisposeAsync(service, handle -> self.get().DisposeAsync());
            self.set(selfBuilder.Build().CreateScope());
            self.get().Resolve(service);
            var cycle = self.get().DisposeAsync();
            if (!cycle.IsFaulted() || cycle.failureOf().getSuppressed().length != 1) return "self-disposal deadlock";
            return "PASS";
        } catch (Throwable t) { return t.toString(); }
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn sync_activation_also_holds_the_scope_open_and_rejections_do_not_poison_it() {
    let Some(result) = support::run(
        &[(
            "AsyncDependencyInjection.ys",
            include_str!("fixtures/AsyncDependencyInjection.ys"),
        )],
        r#"((java.util.function.Supplier<String>) () -> {
        try {
            var service = dev.yog.script.Type.Of(t.AsyncDependencyInjectionScript.AsyncService.class);
            var builder = new dev.yog.script.dependencyinjection.ContainerBuilder();
            var scoped = dev.yog.script.dependencyinjection.Lifetime.Scoped;
            var entered = new java.util.concurrent.CountDownLatch(1);
            var proceed = new java.util.concurrent.CountDownLatch(1);
            var calls = new java.util.concurrent.atomic.AtomicInteger();
            builder.<t.AsyncDependencyInjectionScript.AsyncService>Register(service, scoped, () -> {
                entered.countDown();
                try { if (!proceed.await(5, java.util.concurrent.TimeUnit.SECONDS)) throw new AssertionError("activation timeout"); }
                catch (InterruptedException ex) { throw new RuntimeException(ex); }
                return new dev.yog.script.Shared<>(new t.AsyncDependencyInjectionScript.AsyncService());
            });
            builder.<t.AsyncDependencyInjectionScript.AsyncService>OnDisposeAsync(service, handle -> {
                calls.incrementAndGet(); return dev.yog.script.threading.tasks.Task.CompletedTask();
            });
            try { builder.OnDisposeAsync(service, h -> dev.yog.script.threading.tasks.Task.CompletedTask()); return "duplicate accepted"; }
            catch (dev.yog.script.YsPanic expected) {}
            var invalid = new dev.yog.script.dependencyinjection.ContainerBuilder();
            invalid.<t.AsyncDependencyInjectionScript.AsyncService>Register(service, dev.yog.script.dependencyinjection.Lifetime.Transient,
                () -> new dev.yog.script.Shared<>(new t.AsyncDependencyInjectionScript.AsyncService()));
            try { invalid.OnDisposeAsync(service, h -> dev.yog.script.threading.tasks.Task.CompletedTask()); return "unsupported transient accepted"; }
            catch (dev.yog.script.YsPanic expected) {}
            var scope = builder.Build().CreateScope();
            var pool = java.util.concurrent.Executors.newSingleThreadExecutor();
            try {
                var active = pool.submit(() -> scope.Resolve(service));
                if (!entered.await(2, java.util.concurrent.TimeUnit.SECONDS)) return "factory not entered";
                if (!scope.DisposeAsync().IsFaulted() || calls.get() != 0) return "closed active sync scope";
                proceed.countDown();
                active.get(2, java.util.concurrent.TimeUnit.SECONDS);
                scope.DisposeAsync().Wait();
                if (calls.get() != 1) return "wrong cleanup count";
            } finally { proceed.countDown(); pool.shutdownNow(); }
            return "PASS";
        } catch (Throwable t) { return t.toString(); }
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn scoped_plan_preserves_mixed_lifetimes_and_async_flags_under_concurrent_scope_creation() {
    let Some(result) = support::run(
        SOURCE,
        r#"((java.util.function.Supplier<String>) () -> {
            try {
                var builder = new dev.yog.script.dependencyinjection.ContainerBuilder();
                var singletonType = dev.yog.script.Type.Of(t.DependencyInjectionScript.FixedClock.class);
                var syncType = dev.yog.script.Type.Of(t.DependencyInjectionScript.TransientProbe.class);
                var asyncType = dev.yog.script.Type.Of(t.DependencyInjectionScript.CycleProbe.class);
                var transientType = dev.yog.script.Type.Of(t.DependencyInjectionScript.MissingProbe.class);
                var counts = new java.util.concurrent.atomic.AtomicIntegerArray(3);
                var life = dev.yog.script.dependencyinjection.Lifetime.Singleton;
                builder.Register(singletonType, life, () -> new dev.yog.script.Shared<>(new t.DependencyInjectionScript.FixedClock()));
                builder.Register(syncType, dev.yog.script.dependencyinjection.Lifetime.Scoped, () -> {
                    counts.incrementAndGet(0); return new dev.yog.script.Shared<>(new t.DependencyInjectionScript.TransientProbe());
                });
                builder.Register(transientType, dev.yog.script.dependencyinjection.Lifetime.Transient, () -> {
                    counts.incrementAndGet(2); return new dev.yog.script.Shared<>(new t.DependencyInjectionScript.MissingProbe());
                });
                builder.RegisterAsync(asyncType, dev.yog.script.dependencyinjection.Lifetime.Scoped, () -> {
                    counts.incrementAndGet(1);
                    return dev.yog.script.threading.tasks.Task.FromResult(new dev.yog.script.Shared<>(new t.DependencyInjectionScript.CycleProbe()));
                });
                var root = builder.Build();
                var pool = java.util.concurrent.Executors.newFixedThreadPool(4);
                try {
                    var jobs = new java.util.ArrayList<java.util.concurrent.Future<Boolean>>();
                    for (int i = 0; i < 64; i++) jobs.add(pool.submit(() -> {
                        var scope = root.CreateScope();
                        try {
                            var first = scope.Resolve(syncType);
                            if (first != scope.Resolve(syncType)) return false;
                            try { scope.Resolve(asyncType); return false; }
                            catch (dev.yog.script.YsPanic expected) {
                                if (!expected.getMessage().contains("async activation required")) return false;
                            }
                            var second = scope.ResolveAsync(asyncType).Result();
                            return second == scope.ResolveAsync(asyncType).Result()
                                && scope.Resolve(transientType) != scope.Resolve(transientType)
                                && scope.Resolve(singletonType) == scope.Resolve(singletonType);
                        } finally { scope.Dispose(); }
                    }));
                    for (var job : jobs) if (!job.get(10, java.util.concurrent.TimeUnit.SECONDS)) return "identity/async mismatch";
                } finally { pool.shutdownNow(); root.Dispose(); }
                return counts.get(0)==64 && counts.get(1)==64 && counts.get(2)==128 ? "PASS" : counts.toString();
            } catch (Throwable t) { return t.toString(); }
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn lifetime_disposal_plans_ignore_unactivated_slots_and_other_lifetimes() {
    let Some(result) = support::run(
        SOURCE,
        r#"((java.util.function.Supplier<String>) () -> {
            try {
                var builder=new dev.yog.script.dependencyinjection.ContainerBuilder();
                var singleton=dev.yog.script.Type.Of(t.DependencyInjectionScript.FixedClock.class);
                var unusedSingleton=dev.yog.script.Type.Of(t.DependencyInjectionScript.TransientProbe.class);
                var scoped=dev.yog.script.Type.Of(t.DependencyInjectionScript.CycleProbe.class);
                var unusedScoped=dev.yog.script.Type.Of(t.DependencyInjectionScript.MissingProbe.class);
                var trace=new java.util.ArrayList<String>();
                var global=dev.yog.script.dependencyinjection.Lifetime.Singleton;
                var local=dev.yog.script.dependencyinjection.Lifetime.Scoped;
                builder.Register(singleton,global,()->new dev.yog.script.Shared<>(new t.DependencyInjectionScript.FixedClock()));
                builder.Register(unusedSingleton,global,()->new dev.yog.script.Shared<>(new t.DependencyInjectionScript.TransientProbe()));
                builder.Register(scoped,local,()->new dev.yog.script.Shared<>(new t.DependencyInjectionScript.CycleProbe()));
                builder.Register(unusedScoped,local,()->new dev.yog.script.Shared<>(new t.DependencyInjectionScript.MissingProbe()));
                builder.OnDisposeAsync(singleton,value->{trace.add("root");return dev.yog.script.threading.tasks.Task.CompletedTask();});
                builder.OnDisposeAsync(unusedSingleton,value->{trace.add("unused root");return dev.yog.script.threading.tasks.Task.CompletedTask();});
                builder.OnDisposeAsync(scoped,value->{trace.add("scope");return dev.yog.script.threading.tasks.Task.CompletedTask();});
                builder.OnDisposeAsync(unusedScoped,value->{trace.add("unused scope");return dev.yog.script.threading.tasks.Task.CompletedTask();});
                var root=builder.Build();
                var empty=root.CreateScope();
                empty.Dispose();
                if(!trace.isEmpty())return "empty scope "+trace;
                var first=root.CreateScope();var second=root.CreateScope();
                first.Resolve(singleton); first.Resolve(scoped);
                second.Resolve(scoped);
                first.Dispose();first.Dispose();
                if(!trace.equals(java.util.List.of("scope")))return "first "+trace;
                second.Dispose();
                if(!trace.equals(java.util.List.of("scope","scope")))return "second "+trace;
                root.Dispose();root.Dispose();
                return trace.equals(java.util.List.of("scope","scope","root"))?"PASS":trace.toString();
            }catch(Throwable failure){return failure.toString();}
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn compiled_activation_plan_keeps_sync_fast_path_faults_and_container_isolation() {
    let Some(result) = support::run(
        &[(
            "AsyncDependencyInjection.ys",
            include_str!("fixtures/AsyncDependencyInjection.ys"),
        )],
        include_str!("fixtures/di-resolve-plan-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
