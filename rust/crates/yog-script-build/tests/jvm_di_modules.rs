//! Actual authored DI modules, composed before factory activation.
mod support;

const SOURCES: &[(&str, &str)] = &[
    (
        "ModuleService.ys",
        include_str!("fixtures/di_modules/ModuleService.ys"),
    ),
    (
        "ModuleConsumer.ys",
        include_str!("fixtures/di_modules/ModuleConsumer.ys"),
    ),
    (
        "ModuleExtra.ys",
        include_str!("fixtures/di_modules/ModuleExtra.ys"),
    ),
    (
        "ResourceModule.ys",
        include_str!("fixtures/di_modules/ResourceModule.ys"),
    ),
    (
        "ConsumerModule.ys",
        include_str!("fixtures/di_modules/ConsumerModule.ys"),
    ),
    (
        "FeatureModule.ys",
        include_str!("fixtures/di_modules/FeatureModule.ys"),
    ),
    (
        "OverlapModule.ys",
        include_str!("fixtures/di_modules/OverlapModule.ys"),
    ),
    (
        "FailedModule.ys",
        include_str!("fixtures/di_modules/FailedModule.ys"),
    ),
    (
        "ModuleProbe.ys",
        include_str!("fixtures/di_modules/ModuleProbe.ys"),
    ),
    (
        "CycleResourceModule.ys",
        include_str!("fixtures/di_modules/CycleResourceModule.ys"),
    ),
    (
        "NestedConflictModule.ys",
        include_str!("fixtures/di_modules/NestedConflictModule.ys"),
    ),
];

#[test]
fn nested_modules_keep_async_lifetime_and_failed_load_is_atomic() {
    let Some(result) = support::run(SOURCES, include_str!("fixtures/di_modules/driver.java.txt"))
    else {
        return;
    };
    assert_eq!(result, "PASS");
}
