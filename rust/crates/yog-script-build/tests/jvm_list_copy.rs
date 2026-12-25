//! Checked List.ToArray lowering uses the actual JVM runtime's typed copy.
mod support;

const SOURCES: &[(&str, &str)] = &[
    (
        "ListCopyNode.ys",
        include_str!("fixtures/list_copy/ListCopyNode.ys"),
    ),
    (
        "ListCopy.ys",
        include_str!("fixtures/list_copy/ListCopy.ys"),
    ),
];

#[test]
fn exact_list_materializes_detached_typed_arrays_and_preserves_virtual_dispatch() {
    let Some(result) = support::run(SOURCES, include_str!("fixtures/list_copy/driver.java.txt"))
    else {
        return;
    };
    assert_eq!(result, "PASS");
}
