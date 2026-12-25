use std::{hint::black_box, time::Instant};
use yog_di::{Arc, ContainerBuilder};

struct Service(u32);
struct Qualifier<T>(std::marker::PhantomData<T>);
type Nested = Qualifier<Qualifier<Qualifier<Qualifier<Qualifier<Qualifier<Service>>>>>>;

#[test]
#[ignore = "local timing, not a CI assertion"]
fn qualified_resolution_cost() {
    let mut builder = ContainerBuilder::new();
    builder.instance(Arc::new(Service(1))).unwrap();
    builder
        .keyed_instance::<Service, Nested>(Arc::new(Service(2)))
        .unwrap();
    let scope = builder.build().unwrap().scope();
    const N: usize = 262_144;
    let mut ordinary = Vec::new();
    let mut qualified = Vec::new();
    for trial in 0..10 {
        for keyed in [trial % 2 == 0, trial % 2 != 0] {
            let start = Instant::now();
            let mut checksum = 0u32;
            for _ in 0..N {
                let value = if keyed {
                    black_box(&scope)
                        .resolve_keyed::<Service, Nested>()
                        .unwrap()
                } else {
                    black_box(&scope).resolve::<Service>().unwrap()
                };
                checksum = checksum.wrapping_add(black_box(value.0));
            }
            assert_eq!(checksum, if keyed { 2 } else { 1 } * N as u32);
            let ns = start.elapsed().as_nanos() as f64 / N as f64;
            if trial != 0 {
                if keyed {
                    qualified.push(ns);
                } else {
                    ordinary.push(ns);
                }
            }
        }
    }
    ordinary.sort_by(f64::total_cmp);
    qualified.sort_by(f64::total_cmp);
    println!(
        "ordinary {:.3} ns, qualified {:.3} ns",
        ordinary[4], qualified[4]
    );
}
