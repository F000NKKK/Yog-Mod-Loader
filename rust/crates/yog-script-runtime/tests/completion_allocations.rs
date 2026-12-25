use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    hint::black_box,
};
use yog_script_runtime::ScriptCompletionSource;

thread_local! {
    static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
}

struct CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| {
            if let Some(value) = count.get() {
                count.set(Some(value + 1));
            }
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn allocations(work: impl FnOnce()) -> usize {
    ALLOCATIONS.with(|count| count.set(Some(0)));
    work();
    ALLOCATIONS.with(|count| count.replace(None).unwrap())
}

#[test]
fn rejected_scalar_completions_do_not_allocate_a_payload() {
    let source = ScriptCompletionSource::new();
    let task = source.task();
    assert_eq!(allocations(|| assert!(source.try_set_result(42))), 1);
    assert_eq!(
        allocations(|| {
            for value in 0..4096 {
                assert!(!black_box(source.try_set_result(black_box(value))));
            }
        }),
        0
    );
    assert_eq!(*task.result().unwrap().unwrap(), 42);
}

#[test]
fn only_the_winning_exception_allocates_its_message() {
    let source = ScriptCompletionSource::<i32>::new();
    let task = source.task();
    assert_eq!(
        allocations(|| assert!(source.try_set_exception("original"))),
        1
    );
    assert_eq!(
        allocations(|| {
            for _ in 0..4096 {
                assert!(!black_box(source.try_set_exception(black_box("late"))));
            }
        }),
        0
    );
    assert_eq!(task.result().unwrap().unwrap_err().to_string(), "original");
}

#[test]
#[ignore = "local release-mode microbenchmark"]
fn rejected_exception_admission_benchmark() {
    use std::time::Instant;
    use yog_script_runtime::{TaskCompletionSource, TaskError};
    const CALLS: usize = 1 << 20;
    let eager = TaskCompletionSource::<i32>::new();
    let lazy = ScriptCompletionSource::<i32>::new();
    assert!(eager.try_set_result(0));
    assert!(lazy.try_set_result(0));
    fn measure(work: impl Fn() -> bool) -> f64 {
        let start = Instant::now();
        for _ in 0..CALLS {
            assert!(!black_box(work()));
        }
        start.elapsed().as_secs_f64() * 1e9 / CALLS as f64
    }
    let eager_call = || eager.try_set_error(TaskError::fault(black_box("rejected failure")));
    let lazy_call = || lazy.try_set_exception(black_box("rejected failure"));
    assert_eq!(
        allocations(|| {
            assert!(!eager_call());
        }),
        1
    );
    assert_eq!(
        allocations(|| {
            assert!(!lazy_call());
        }),
        0
    );
    let mut before = Vec::new();
    let mut after = Vec::new();
    for _ in 0..9 {
        before.push(measure(eager_call));
        after.push(measure(lazy_call));
        after.push(measure(lazy_call));
        before.push(measure(eager_call));
    }
    before.sort_by(f64::total_cmp);
    after.sort_by(f64::total_cmp);
    eprintln!(
        "rejected native exception, ns/op: eager allocation reference p50 {:.3}; lazy p50 {:.3}; samples {before:?} {after:?}",
        before[9], after[9]
    );
}

#[test]
fn ready_combinations_do_not_allocate_observation_state() {
    use yog_script_runtime::Task;
    let tasks = [
        Task::from_result(1),
        Task::from_result(2),
        Task::from_result(3),
    ];
    let units = [Task::from_result(()), Task::from_result(())];
    assert_eq!(
        allocations(|| {
            let any = Task::when_any(black_box(&tasks));
            assert_eq!(
                *any.result().unwrap().unwrap().result().unwrap().unwrap(),
                1
            );
        }),
        1
    );
    assert_eq!(
        allocations(|| {
            assert!(Task::when_all_void(black_box(&units)).is_completed_successfully());
        }),
        1
    );
    let count = allocations(|| {
        let all = Task::when_all(black_box(&tasks));
        assert_eq!(all.result().unwrap().unwrap().len(), 3);
    });
    // The result vector and its shared handle, with no scheduler/observer.
    assert!(count <= 3, "ready combination allocated {count} times");
}

#[test]
fn ready_scalar_combination_uses_only_the_contiguous_array_and_shared_result() {
    use yog_script_runtime::Task;
    let tasks = (0..128).map(Task::from_result).collect::<Vec<_>>();
    assert_eq!(
        allocations(|| {
            let result = Task::when_all_values(black_box(&tasks))
                .result()
                .unwrap()
                .unwrap();
            assert_eq!(result.len(), 128);
            assert_eq!(result.iter().sum::<i32>(), 8128);
        }),
        2
    );
}

#[test]
fn warmed_semaphore_acquire_release_is_allocation_free() {
    use yog_script_runtime::Semaphore;
    let gate = Semaphore::new(1, 1).unwrap();
    assert_eq!(
        allocations(|| {
            for _ in 0..4096 {
                let acquired = black_box(gate.wait_async());
                assert!(acquired.is_completed_successfully());
                assert_eq!(gate.release(1).unwrap(), 0);
            }
        }),
        0
    );
}

#[test]
#[ignore = "local release-mode microbenchmark"]
fn native_semaphore_direct_await_benchmark() {
    use std::{
        future::Future,
        pin::pin,
        task::{Context, Poll, Waker},
        time::Instant,
    };
    use yog_script_runtime::Semaphore;
    let gate = Semaphore::new(1, 1).unwrap();
    let direct = || {
        let mut acquisition = pin!(gate.acquire());
        let mut context = Context::from_waker(Waker::noop());
        assert!(matches!(
            acquisition.as_mut().poll(&mut context),
            Poll::Ready(Ok(()))
        ));
        assert_eq!(gate.release(1).unwrap(), 0);
    };
    let materialized = || {
        let acquired = gate.wait_async();
        let mut observation = pin!(acquired.observe());
        let mut context = Context::from_waker(Waker::noop());
        assert!(matches!(
            observation.as_mut().poll(&mut context),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(gate.release(1).unwrap(), 0);
    };
    assert_eq!(allocations(direct), 0);
    assert_eq!(allocations(materialized), 0);
    fn measure(work: impl Fn()) -> f64 {
        const N: usize = 1 << 18;
        let start = Instant::now();
        for _ in 0..N {
            black_box(&work)();
        }
        start.elapsed().as_secs_f64() * 1e9 / N as f64
    }
    let mut fused = Vec::new();
    let mut old = Vec::new();
    for _ in 0..9 {
        old.push(measure(materialized));
        fused.push(measure(direct));
        fused.push(measure(direct));
        old.push(measure(materialized));
    }
    old.sort_by(f64::total_cmp);
    fused.sort_by(f64::total_cmp);
    eprintln!(
        "semaphore acquire/release ns: materialized {:.3}, fused {:.3}",
        old[9], fused[9]
    );
}

#[test]
fn shared_task_result_does_not_wrap_the_existing_owner() {
    use std::sync::Arc;
    use yog_script_runtime::Task;
    let service = Arc::new(73);
    let mut resolved = None;
    let shared = allocations(|| {
        let owner = service.clone();
        resolved = Some(Task::start_shared(async move { Ok(owner) }));
    });
    let nested = allocations(|| {
        let owner = service.clone();
        let task = Task::start(async move { Ok(owner) });
        assert!(Arc::ptr_eq(
            task.result().unwrap().unwrap().as_ref(),
            &service
        ));
    });
    assert!(Arc::ptr_eq(
        &resolved.unwrap().result().unwrap().unwrap(),
        &service
    ));
    assert_eq!(
        nested,
        shared + 1,
        "shared result must omit its extra Arc allocation"
    );
}

#[test]
#[ignore = "local release-mode microbenchmark"]
fn shared_task_result_benchmark() {
    use std::{sync::Arc, time::Instant};
    use yog_script_runtime::Task;
    let service = Arc::new(73_i32);
    let nested = || {
        let owner = black_box(service.clone());
        let result = Task::start(async move { Ok(owner) });
        assert!(Arc::ptr_eq(
            result.result().unwrap().unwrap().as_ref(),
            &service
        ));
    };
    let shared = || {
        let owner = black_box(service.clone());
        let result = Task::start_shared(async move { Ok(owner) });
        assert!(Arc::ptr_eq(&result.result().unwrap().unwrap(), &service));
    };
    let nested_allocations = allocations(nested);
    let shared_allocations = allocations(shared);
    assert_eq!(nested_allocations, shared_allocations + 1);
    fn measure(work: impl Fn()) -> f64 {
        const N: usize = 1 << 18;
        let start = Instant::now();
        for _ in 0..N {
            black_box(&work)();
        }
        start.elapsed().as_secs_f64() * 1e9 / N as f64
    }
    let mut before = Vec::new();
    let mut after = Vec::new();
    for _ in 0..9 {
        before.push(measure(nested));
        after.push(measure(shared));
        after.push(measure(shared));
        before.push(measure(nested));
    }
    before.sort_by(f64::total_cmp);
    after.sort_by(f64::total_cmp);
    eprintln!(
        "shared task ready result ns: nested {:.3}, direct {:.3}; allocations {} -> {}",
        before[9], after[9], nested_allocations, shared_allocations
    );
}

#[test]
fn ready_and_pre_cancelled_semaphore_reservations_allocate_nothing() {
    use std::{
        future::Future,
        pin::pin,
        task::{Context, Poll, Waker},
    };
    use yog_script_runtime::{CancellationSource, CancellationToken, Semaphore};
    let gate = Semaphore::new(1, 1).unwrap();
    let source = CancellationSource::new();
    let token = source.token();
    assert_eq!(
        allocations(|| {
            for _ in 0..4096 {
                for token in [&CancellationToken::none(), &token] {
                    assert!(
                        black_box(gate.wait_async_cancellable(token)).is_completed_successfully()
                    );
                    gate.release(1).unwrap();
                    let mut acquire = pin!(gate.acquire_cancellable(token));
                    assert!(matches!(
                        acquire
                            .as_mut()
                            .poll(&mut Context::from_waker(Waker::noop())),
                        Poll::Ready(Ok(()))
                    ));
                    gate.release(1).unwrap();
                }
            }
        }),
        0
    );
    source.cancel();
    assert_eq!(
        allocations(|| {
            for _ in 0..4096 {
                assert!(black_box(gate.wait_async_cancellable(&token)).is_cancelled());
            }
        }),
        0
    );
    assert_eq!(gate.current_count(), 1);
}
