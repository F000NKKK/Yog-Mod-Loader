mod support;

#[test]
fn structured_queue_captures_detached_metadata_and_compiles_layouts() {
    let Some(result) = support::run(
        &[
            (
                "StructuredSink.ys",
                include_str!("fixtures/StructuredSink.ys"),
            ),
            (
                "StructuredMessages.ys",
                include_str!("fixtures/StructuredMessages.ys"),
            ),
        ],
        include_str!("fixtures/structured-logging-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn compiled_layout_appends_to_independent_reusable_buffers() {
    let Some(result) = support::run(
        &[(
            "LayoutBufferProbe.ys",
            include_str!("fixtures/LayoutBufferProbe.ys"),
        )],
        include_str!("fixtures/layout-buffer-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
