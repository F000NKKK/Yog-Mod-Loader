//! Checked source anchors in the physical emitted Rust lines.
//! Only code emitted directly from a source construct gets an anchor;
//! compiler glue, unimplemented lowerers and synthetic lines stay unmapped.

use yog_data::Span;

const MARKER: &str = "/*yog-source:";

pub(super) fn mark(code: &mut String, span: Span) {
    use std::fmt::Write as _;
    // Checker-synthesized zero-width locations are not executable source.
    if span.start >= span.end {
        return;
    }
    let _ = write!(code, "{MARKER}{}:{}*/ ", span.start, span.end);
}

/// All coordinates are one-based except the original byte offsets (the end
/// is exclusive). The generated line is the physical file line rustc sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceAnchor {
    pub generated_line: usize,
    pub source_line: usize,
    pub source_column_utf16: usize,
    pub source_start: usize,
    pub source_end: usize,
}

/// Read only explicit compiler anchors, not method names, indentation or
/// a guessed nearest line. Invalid or out-of-range markers fail generation.
///
/// # Errors
/// A malformed marker or one that does not identify a checked UTF-8 span.
pub fn source_anchors(source: &str, generated: &str) -> Result<Vec<SourceAnchor>, String> {
    let line_starts: Vec<_> = std::iter::once(0)
        .chain(
            source
                .bytes()
                .enumerate()
                .filter_map(|(i, b)| (b == b'\n').then_some(i + 1)),
        )
        .collect();
    generated
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let marker = line.trim_start().strip_prefix(MARKER)?;
            Some(anchor(index + 1, marker, source, &line_starts))
        })
        .collect()
}

fn anchor(
    generated_line: usize,
    marker: &str,
    source: &str,
    line_starts: &[usize],
) -> Result<SourceAnchor, String> {
    let invalid = || format!("invalid checked source anchor on generated line {generated_line}");
    let (range, code) = marker.split_once("*/").ok_or_else(invalid)?;
    let (start, end) = range.split_once(':').ok_or_else(invalid)?;
    let start = start.parse::<usize>().map_err(|_| invalid())?;
    let end = end.parse::<usize>().map_err(|_| invalid())?;
    if code.trim().is_empty() || start >= end || source.get(start..end).is_none() {
        return Err(invalid());
    }
    let source_line = line_starts.partition_point(|offset| *offset <= start);
    let line_start = line_starts[source_line - 1];
    let column = source[line_start..start].encode_utf16().count() + 1;
    Ok(SourceAnchor {
        generated_line,
        source_line,
        source_column_utf16: column,
        source_start: start,
        source_end: end,
    })
}

#[cfg(test)]
mod tests;
