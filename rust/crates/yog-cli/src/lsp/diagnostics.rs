//! Diagnostics use the same source coordinates as the semantic analyzer.

use lsp_types::{
    Diagnostic, DiagnosticSeverity, NumberOrString, Position, PublishDiagnosticsParams, Range, Uri,
};
use yog_data::Severity;

pub(super) fn analyze(
    uri: &Uri,
    text: &str,
    version: i32,
    project: Option<&crate::script::ScriptProject>,
) -> Option<PublishDiagnosticsParams> {
    let source = super::uri::file_path(uri)?;
    let problems = crate::script::diagnostic_text(source.to_str()?, text, project);
    let diagnostics = problems
        .into_iter()
        .filter_map(|problem| convert(text, problem))
        .collect();
    Some(PublishDiagnosticsParams::new(
        uri.clone(),
        diagnostics,
        Some(version),
    ))
}

fn convert(text: &str, problem: yog_data::Diagnostic) -> Option<Diagnostic> {
    let start = position(text, problem.line?, problem.col.unwrap_or(1))?;
    let end = problem
        .end_line
        .zip(problem.end_col)
        .and_then(|(line, column)| position(text, line, column))
        .filter(|&end| end >= start)
        .unwrap_or(start);
    Some(Diagnostic {
        range: Range::new(start, end),
        severity: Some(match problem.severity {
            Severity::Error => DiagnosticSeverity::ERROR,
            Severity::Warning => DiagnosticSeverity::WARNING,
            Severity::Note => DiagnosticSeverity::INFORMATION,
        }),
        code: problem
            .code
            .map(|code| NumberOrString::String(code.as_str().into())),
        source: Some("yog-script".into()),
        message: problem.message,
        ..Diagnostic::default()
    })
}

fn position(text: &str, line: u32, column: u32) -> Option<Position> {
    let line = line.checked_sub(1)?;
    let row = text.split('\n').nth(line as usize)?;
    let row = row.strip_suffix('\r').unwrap_or(row);
    let column = row
        .chars()
        .take(column.checked_sub(1)? as usize)
        .map(char::len_utf16)
        .sum::<usize>();
    Some(Position::new(line, column as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_scalar_columns_into_utf16() {
        let p = position("zero\r\n💡x", 2, 2).unwrap();
        assert_eq!(p, Position::new(1, 2));
    }
}
