//! Safe, compiler-verified edits only; no server commands.

use lsp_types::{CodeActionParams, Diagnostic, NumberOrString};
use serde_json::{Value, json};
use yog_script_analyze::token::Span;

use super::document::offset;

pub(super) fn actions(
    request: &CodeActionParams,
    text: &str,
    version: i32,
    versioned: bool,
    opened: &crate::script::OpenSources<'_>,
) -> Vec<Value> {
    let Some(path) = super::uri::file_path(&request.text_document.uri) else {
        return Vec::new();
    };
    let Some(path) = path.to_str() else {
        return Vec::new();
    };
    let mut fixes = Vec::new();
    if wants(request, "quickfix") {
        for diagnostic in &request.context.diagnostics {
            let Some(span) = selected_unknown_type(request, text, diagnostic) else {
                continue;
            };
            let Some(fix) = crate::script::missing_import(path, text, span, opened) else {
                continue;
            };
            fixes.push(import_action(request, version, versioned, diagnostic, fix));
        }
        fixes.dedup();
    }
    if wants(request, "refactor.extract")
        || wants(request, "refactor.inline")
        || wants(request, "refactor.extract.function")
    {
        let Some(left) = offset(text, request.range.start) else {
            return fixes;
        };
        let Some(right) = offset(text, request.range.end) else {
            return fixes;
        };
        if left <= right {
            let plans = crate::script::with_refactor_env(path, opened, |env| {
                yog_script_analyze::variable_refactors(path, text, Span::new(left, right), env)
            });
            fixes.extend(
                plans
                    .into_iter()
                    .filter(|plan| wants(request, plan.kind.name()))
                    .filter_map(|plan| variable_action(request, text, version, versioned, plan)),
            );
        }
    }
    fixes
}

fn wants(request: &CodeActionParams, kind: &str) -> bool {
    request.context.only.as_ref().is_none_or(|kinds| {
        kinds.iter().any(|requested| {
            let requested = requested.as_str();
            requested.is_empty()
                || kind == requested
                || kind
                    .strip_prefix(requested)
                    .is_some_and(|suffix| suffix.starts_with('.'))
        })
    })
}

fn variable_action(
    request: &CodeActionParams,
    text: &str,
    version: i32,
    versioned: bool,
    plan: yog_script_analyze::VariableRefactor,
) -> Option<Value> {
    let uri = request.text_document.uri.as_str();
    let edit = json!({"range":super::document::range(text,plan.span.start,plan.span.end)?, "newText":plan.replacement});
    let changes = if versioned {
        json!({"documentChanges":[{"textDocument":{"uri":uri,"version":version},"edits":[edit]}]})
    } else {
        json!({"changes":{ (uri):[edit] }})
    };
    Some(json!({"title":plan.title,"kind":plan.kind.name(),"edit":changes}))
}

fn selected_unknown_type(
    request: &CodeActionParams,
    text: &str,
    diagnostic: &Diagnostic,
) -> Option<Span> {
    if !matches!(&diagnostic.code, Some(NumberOrString::String(code)) if code == yog_ids::script_problem::UNKNOWN_TYPE)
    {
        return None;
    }
    let left = offset(text, request.range.start)?;
    let right = offset(text, request.range.end)?;
    let start = offset(text, diagnostic.range.start)?;
    let end = offset(text, diagnostic.range.end)?;
    (left <= right && start < end && left <= end && right >= start).then(|| Span::new(start, end))
}

fn import_action(
    request: &CodeActionParams,
    version: i32,
    versioned: bool,
    diagnostic: &Diagnostic,
    fix: yog_script_analyze::ImportFix,
) -> Value {
    let uri = request.text_document.uri.as_str();
    let edit = json!({
        "range": { "start": {"line":0,"character":0}, "end": {"line":0,"character":0} },
        "newText": fix.insertion,
    });
    let changes = if versioned {
        json!({"documentChanges":[{"textDocument":{"uri":uri,"version":version},"edits":[edit]}]})
    } else {
        json!({"changes":{ (uri):[edit] }})
    };
    json!({
        "title": fix.title,
        "kind": "quickfix",
        "isPreferred": true,
        "diagnostics": [diagnostic],
        "edit": changes,
    })
}
