use std::{
    future::{Future, pending},
    task::{Context, Waker},
    time::Instant,
};
use yog_di::{Arc, ContainerBuilder, Lifetime};

#[test]
#[ignore = "local timing, not a CI assertion"]
fn pending_singleton_registration_cost() {
    for size in [128usize, 1024, 4096, 16_384] {
        let mut measurements = Vec::new();
        for _ in 0..5 {
            let mut builder = ContainerBuilder::new();
            builder
                .register_async::<usize, _, _, _>(Lifetime::Singleton, (), |()| async {
                    pending::<()>().await;
                    Arc::new(1usize)
                })
                .unwrap();
            let root = builder.build().unwrap();
            let scope = root.scope();
            let mut context = Context::from_waker(Waker::noop());
            let mut owner = Box::pin(scope.resolve_async::<usize>());
            assert!(owner.as_mut().poll(&mut context).is_pending());
            let mut waiters: Vec<_> = (0..size)
                .map(|_| Box::pin(scope.resolve_async::<usize>()))
                .collect();
            let start = Instant::now();
            for waiter in &mut waiters {
                assert!(waiter.as_mut().poll(&mut context).is_pending());
            }
            measurements.push(start.elapsed().as_nanos());
            drop(waiters);
            drop(owner);
        }
        measurements.sort_unstable();
        println!(
            "{size} waiters median={} ns ({:.1} ns/waiter)",
            measurements[2],
            measurements[2] as f64 / size as f64
        );
    }
}
