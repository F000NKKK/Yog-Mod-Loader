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
