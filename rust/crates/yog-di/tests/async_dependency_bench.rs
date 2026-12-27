use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    future::Future,
    hint::black_box,
    pin::pin,
    task::{Context, Poll, Waker},
    time::Instant,
};
use yog_di::{Arc, ContainerBuilder, Lifetime, dependency, keyed_dependency};

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAllocator;
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.get() {
            ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn read<F: Future>(future: F) -> F::Output {
    match pin!(future)
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("ready activation unexpectedly suspended"),
    }
}

struct A(u64);
struct B(u64);
struct C(u64);
struct Key;
struct Consumer(u64);
struct AsyncConsumer(u64);

#[test]
#[ignore = "local timing and exact allocation comparison"]
fn nested_async_dependency_activation_cost() {
    let mut builder = ContainerBuilder::new();
    builder
        .register_async::<A, _, _, _>(Lifetime::Singleton, (), |()| async { Arc::new(A(1)) })
        .unwrap();
    builder
        .register::<B, _, _>(Lifetime::Singleton, (), |()| Arc::new(B(2)))
        .unwrap();
    builder
        .register_keyed::<B, Key, _, _>(Lifetime::Singleton, (), |()| Arc::new(B(3)))
        .unwrap();
    builder
        .register_async::<C, _, _, _>(Lifetime::Singleton, (), |()| async { Arc::new(C(4)) })
        .unwrap();
    builder
        .register::<Consumer, _, _>(
            Lifetime::Transient,
            (
                (dependency::<A>(), dependency::<B>()),
                (keyed_dependency::<B, Key>(), dependency::<C>()),
            ),
            |((a, b), (key, c))| Arc::new(Consumer(a.0 + b.0 + key.0 + c.0)),
        )
        .unwrap();
    builder
        .register_async::<AsyncConsumer, _, _, _>(
            Lifetime::Transient,
            (
                (dependency::<A>(), dependency::<B>()),
                (keyed_dependency::<B, Key>(), dependency::<C>()),
            ),
            |((a, b), (key, c))| async move { Arc::new(AsyncConsumer(a.0 + b.0 + key.0 + c.0)) },
        )
        .unwrap();
    let scope = builder.build().unwrap().scope();
    assert_eq!(read(scope.resolve_async::<Consumer>()).unwrap().0, 10);
    assert_eq!(read(scope.resolve_async::<AsyncConsumer>()).unwrap().0, 10);
    const N: usize = 262_144;
    for name in ["sync factory", "async factory"] {
        let mut times = vec![];
        let mut counts = vec![];
        for _ in 0..7 {
            let start = Instant::now();
            let mut checksum = 0;
            ALLOCATIONS.set(0);
            COUNTING.set(true);
            for _ in 0..N {
                let v = if name == "sync factory" {
                    read(black_box(&scope).resolve_async::<Consumer>())
                        .unwrap()
                        .0
                } else {
                    read(black_box(&scope).resolve_async::<AsyncConsumer>())
                        .unwrap()
                        .0
                };
                checksum += black_box(v);
            }
            COUNTING.set(false);
            counts.push(ALLOCATIONS.get());
            assert_eq!(checksum, 10 * N as u64);
            times.push(start.elapsed().as_secs_f64() * 1e9 / N as f64);
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "{name}: {:.3}ns, allocations/activation {:.3}, raw {times:?} {counts:?}",
            times[3],
            counts[0] as f64 / N as f64
        );
        assert!(counts.iter().all(|n| *n == counts[0]));
    }
}

#[test]
#[ignore = "local timing and exact allocation comparison"]
fn factory_registration_cost() {
    const N: usize = 131_072;
    for name in ["sync registration", "async registration"] {
        let mut times = Vec::new();
        let mut counts = Vec::new();
        for _ in 0..7 {
            let start = Instant::now();
            ALLOCATIONS.set(0);
            COUNTING.set(true);
            for i in 0..N {
                let mut builder = ContainerBuilder::new();
                let captured = black_box(i as u64);
                if name == "sync registration" {
                    builder
                        .register::<A, _, _>(Lifetime::Transient, (), move |()| {
                            Arc::new(A(captured))
                        })
                        .unwrap();
                } else {
                    builder
                        .register_async::<A, _, _, _>(
                            Lifetime::Transient,
                            (),
                            move |()| async move { Arc::new(A(captured)) },
                        )
                        .unwrap();
                }
                black_box(builder);
            }
            COUNTING.set(false);
            counts.push(ALLOCATIONS.get());
            times.push(start.elapsed().as_secs_f64() * 1e9 / N as f64);
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "{name}: {:.3}ns, allocations/registration {:.3}, raw {times:?} {counts:?}",
            times[3],
            counts[0] as f64 / N as f64
        );
        assert!(counts.iter().all(|n| *n == counts[0]));
    }
}
