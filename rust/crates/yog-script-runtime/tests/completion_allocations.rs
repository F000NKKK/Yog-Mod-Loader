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
