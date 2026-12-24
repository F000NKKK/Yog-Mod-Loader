use std::{hint::black_box, time::Instant};
use yog_di::{Arc, ContainerBuilder, Error, Lifetime, Module};

struct Service<const INDEX: usize>;
struct ServiceModule;

impl Module for ServiceModule {
    fn load(&self, builder: &mut ContainerBuilder) -> Result<(), Error> {
        macro_rules! register {
            ($($index:expr),*) => { $(builder.register::<Service<$index>, _, _>(Lifetime::Singleton, (), |()| Arc::new(Service::<$index>))?;)* };
        }
        register!(
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
            24, 25, 26, 27, 28, 29, 30, 31
        );
        Ok(())
    }
}

fn direct() -> yog_di::Container {
    let mut builder = ContainerBuilder::new();
    ServiceModule.load(&mut builder).unwrap();
    builder.build().unwrap()
}

fn composed() -> yog_di::Container {
    let mut builder = ContainerBuilder::new();
    builder.register_module(&ServiceModule).unwrap();
    builder.build().unwrap()
}

#[test]
#[ignore = "local DI composition cost, not a CI assertion"]
fn module_registration_and_resolve_cost() {
    const BUILDS: u32 = 4096;
    const RESOLVES: u32 = 1_048_576;
    let direct_root = direct();
    let module_root = composed();
    let direct_scope = direct_root.scope();
    let module_scope = module_root.scope();
    assert!(Arc::ptr_eq(
        &direct_scope.resolve::<Service<31>>().unwrap(),
        &direct_scope.resolve::<Service<31>>().unwrap()
    ));
    assert!(Arc::ptr_eq(
        &module_scope.resolve::<Service<31>>().unwrap(),
        &module_scope.resolve::<Service<31>>().unwrap()
    ));
    let mut direct_build = Vec::new();
    let mut module_build = Vec::new();
    let mut direct_resolve = Vec::new();
    let mut module_resolve = Vec::new();
    for round in 0..9 {
        let measure_build = |build: fn() -> yog_di::Container| {
            let start = Instant::now();
            for _ in 0..BUILDS {
                black_box(build());
            }
            start.elapsed().as_secs_f64() * 1e6 / f64::from(BUILDS)
        };
        let measure_resolve = |scope: &yog_di::Scope| {
            let start = Instant::now();
            for _ in 0..RESOLVES {
                black_box(black_box(scope).resolve::<Service<31>>().unwrap());
            }
            start.elapsed().as_secs_f64() * 1e9 / f64::from(RESOLVES)
        };
        if round % 2 == 0 {
            direct_build.push(measure_build(direct));
            module_build.push(measure_build(composed));
            direct_resolve.push(measure_resolve(&direct_scope));
            module_resolve.push(measure_resolve(&module_scope));
        } else {
            module_build.push(measure_build(composed));
            direct_build.push(measure_build(direct));
            module_resolve.push(measure_resolve(&module_scope));
            direct_resolve.push(measure_resolve(&direct_scope));
        }
    }
    for values in [
        &mut direct_build,
        &mut module_build,
        &mut direct_resolve,
        &mut module_resolve,
    ] {
        values.sort_by(f64::total_cmp);
    }
    println!(
        "32 services build direct {:.3} us, module {:.3} us; cached resolve direct {:.3} ns, module {:.3} ns",
        direct_build[4], module_build[4], direct_resolve[4], module_resolve[4]
    );
}
