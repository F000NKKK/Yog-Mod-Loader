use std::{
    future::Future,
    hint::black_box,
    pin::pin,
    task::{Context, Poll, Waker},
    time::Instant,
};
use yog_di::{Arc, ContainerBuilder, Lifetime};

trait Value: Send + Sync {
    fn value(&self) -> u32;
}

struct Service(u32);
impl Value for Service {
    fn value(&self) -> u32 {
        self.0
    }
}

struct Key;

fn read<F: Future>(future: F) -> F::Output {
    match pin!(future)
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("cached service unexpectedly suspended"),
    }
}

#[test]
#[ignore = "local timing, not a CI assertion"]
fn async_cached_typed_resolution_cost() {
    let mut builder = ContainerBuilder::new();
    builder
        .register_async::<dyn Value, _, _, _>(Lifetime::Singleton, (), |()| async {
            Arc::new(Service(1)) as Arc<dyn Value>
        })
        .unwrap();
    builder
        .register_keyed_async::<dyn Value, Key, _, _, _>(Lifetime::Scoped, (), |()| async {
            Arc::new(Service(2)) as Arc<dyn Value>
        })
        .unwrap();
    let scope = builder.build().unwrap().scope();
    assert_eq!(read(scope.resolve_async::<dyn Value>()).unwrap().value(), 1);
    assert_eq!(
        read(scope.resolve_keyed_async::<dyn Value, Key>())
            .unwrap()
            .value(),
        2
    );
    const N: usize = 262_144;
    let mut ordinary = Vec::new();
    let mut keyed = Vec::new();
    for trial in 0..10 {
        for qualified in [trial % 2 == 0, trial % 2 != 0] {
            let start = Instant::now();
            let mut checksum = 0u32;
            for _ in 0..N {
                let value = if qualified {
                    read(black_box(&scope).resolve_keyed_async::<dyn Value, Key>()).unwrap()
                } else {
                    read(black_box(&scope).resolve_async::<dyn Value>()).unwrap()
                };
                checksum = checksum.wrapping_add(black_box(value.value()));
            }
            assert_eq!(checksum, if qualified { 2 } else { 1 } * N as u32);
            let ns = start.elapsed().as_nanos() as f64 / N as f64;
            if trial != 0 {
                if qualified {
                    keyed.push(ns)
                } else {
                    ordinary.push(ns)
                }
            }
        }
    }
    ordinary.sort_by(f64::total_cmp);
    keyed.sort_by(f64::total_cmp);
    println!(
        "async singleton {:.3} ns, keyed async scoped {:.3} ns",
        ordinary[4], keyed[4]
    );
}
