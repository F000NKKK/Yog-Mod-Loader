use super::*;

#[test]
fn explicit_anchors_are_line_and_utf16_exact() {
    let source = "// 🚀\r\nα β";
    let at = source.find('β').unwrap();
    let code = format!(
        "fn test() {{\n  {MARKER}{at}:{}*/ return 1;\n}}\n",
        source.len()
    );
    assert_eq!(
        source_anchors(source, &code).unwrap(),
        [SourceAnchor {
            generated_line: 2,
            source_line: 2,
            source_column_utf16: 3,
            source_start: at,
            source_end: source.len(),
        }]
    );
    assert!(source_anchors(source, "fn test() {}").unwrap().is_empty());
    assert!(source_anchors(source, "/*yog-source:1:999*/ x;").is_err());
    assert!(source_anchors(source, "/*yog-source:4:5*/ x;").is_err());
    assert!(source_anchors(source, "/*yog-source:0:1*/ ").is_err());
}

#[test]
fn utf16_columns_count_supplementary_characters_as_two_units() {
    let source = "🚀 x";
    let at = source.find('x').unwrap();
    let code = format!("{MARKER}{at}:{}*/ return 1;", source.len());
    assert_eq!(
        source_anchors(source, &code).unwrap()[0].source_column_utf16,
        4
    );
}
