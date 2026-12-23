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
    resource_create: bool,
    opened: &crate::script::OpenSources<'_>,
    cache: &crate::script::ProjectCache,
) -> Vec<Value> {
    let Some(path) = super::uri::file_path(&request.text_document.uri) else {
        return Vec::new();
    };
    let Some(path) = path.to_str() else {
        return Vec::new();
    };
    let mut fixes = if wants(request, "quickfix") {
        quick_fixes(request, text, version, versioned, path, opened)
    } else {
        Vec::new()
    };
    // Source actions are opt-in. Avoid full-document checks on every
    // ordinary lightbulb request.
    if request.context.only.is_some() && wants(request, "source.organizeImports") {
        fixes.extend(organize_imports(
            request, text, version, versioned, path, opened, cache,
        ));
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
    fixes.extend(nominal_refactors(
        request,
        text,
        version,
        versioned,
        resource_create,
        path,
        opened,
    ));
    fixes
}

fn organize_imports(
    request: &CodeActionParams,
    text: &str,
    version: i32,
    versioned: bool,
    path: &str,
    opened: &crate::script::OpenSources<'_>,
    cache: &crate::script::ProjectCache,
) -> Option<Value> {
    let spans = crate::script::with_cleanup_env(path, opened, cache, |env| {
        yog_script_analyze::unused_usings(path, text, env)
    });
    let edits = spans
        .into_iter()
        .map(|span| {
            Some(json!({"range":super::document::range(text, span.start, span.end)?, "newText":""}))
        })
        .collect::<Option<Vec<_>>>()?;
    if edits.is_empty() {
        return None;
    }
    let uri = request.text_document.uri.as_str();
    let edit = if versioned {
        json!({"documentChanges":[{"textDocument":{"uri":uri,"version":version},"edits":edits}]})
    } else {
        json!({"changes":{(uri):edits}})
    };
    Some(json!({"title":"Remove unused usings","kind":"source.organizeImports","edit":edit}))
}

fn nominal_refactors(
    request: &CodeActionParams,
    text: &str,
    version: i32,
    versioned: bool,
    resource_create: bool,
    path: &str,
    opened: &crate::script::OpenSources<'_>,
) -> Vec<Value> {
    let (Some(left), Some(right)) = (
        offset(text, request.range.start),
        offset(text, request.range.end),
    ) else {
        return Vec::new();
    };
    if left > right {
        return Vec::new();
    }
    let selection = Span::new(left, right);
    let mut fixes = Vec::new();
    fixes.extend(interface_refactors(
        request,
        text,
        version,
        (versioned, resource_create),
        path,
        selection,
        opened,
    ));
    if resource_create
        && wants(request, "refactor.extract.moveType")
        && let Some(file) = crate::script::move_type_file(path, text, selection, opened)
        && let Some(action) = file_action(
            request,
            text,
            version,
            file,
            "Move type to",
            "refactor.extract.moveType",
        )
    {
        fixes.push(action);
    }
    if wants(request, "refactor.rewrite.pullMemberUp") {
        fixes.extend(pull_action(
            request, text, version, versioned, path, selection, opened,
        ));
    }
    fixes
}

fn interface_refactors(
    request: &CodeActionParams,
    text: &str,
    version: i32,
    capabilities: (bool, bool),
    path: &str,
    selection: Span,
    opened: &crate::script::OpenSources<'_>,
) -> Vec<Value> {
    let (versioned, resource_create) = capabilities;
    let mut fixes = Vec::new();
    let file_requested = resource_create && wants(request, "refactor.extract.interfaceFile");
    let inline_requested = wants(request, "refactor.extract.interface");
    if (file_requested || inline_requested)
        && let Some(fix) = crate::script::extract_interface(path, text, selection, opened)
    {
        if file_requested
            && let Some(file) = crate::script::extract_interface_file(path, text, opened, &fix)
            && let Some(action) = file_action(
                request,
                text,
                version,
                file,
                "Extract interface to",
                "refactor.extract.interfaceFile",
            )
        {
            fixes.push(action);
        }
        if inline_requested
            && let Some(action) = extract_interface_action(request, text, version, versioned, fix)
        {
            fixes.push(action);
        }
    }
    fixes
}

fn pull_action(
    request: &CodeActionParams,
    text: &str,
    version: i32,
    versioned: bool,
    path: &str,
    selection: Span,
    opened: &crate::script::OpenSources<'_>,
) -> Option<Value> {
    if let Some(fix) = crate::script::pull_member_up(path, text, selection, opened) {
        return pull_member_action(request, text, version, versioned, fix);
    }
    let fix = crate::script::pull_base_member(path, text, selection, opened)?;
    base_move_action(request, text, version, versioned, fix)
}

fn base_move_action(
    request: &CodeActionParams,
    text: &str,
    version: i32,
    versioned: bool,
    fix: crate::script::BaseMove,
) -> Option<Value> {
    let uri = request.text_document.uri.as_str();
    let insert = json!({"range":super::document::range(text,fix.at,fix.at)?,"newText":fix.text});
    let remove = json!({"range":super::document::range(text,fix.removed.start,fix.removed.end)?,"newText":""});
    let edits = if fix.at < fix.removed.start {
        vec![insert, remove]
    } else {
        vec![remove, insert]
    };
    let changes = if versioned {
        json!({"documentChanges":[{"textDocument":{"uri":uri,"version":version},"edits":edits}]})
    } else {
        json!({"changes":{(uri):edits}})
    };
    Some(json!({"title":fix.title,"kind":"refactor.rewrite.pullMemberUp","edit":changes}))
}

fn file_action(
    request: &CodeActionParams,
    text: &str,
    version: i32,
    fix: crate::script::FileRefactor,
    title: &str,
    kind: &str,
) -> Option<Value> {
    let uri = request.text_document.uri.as_str();
    let target = super::uri::file_uri(&fix.path)?;
    let target = target.as_str();
    let filename = fix.path.file_name()?.to_str()?;
    let range = super::document::range(text, fix.span.start, fix.span.end)?;
    Some(json!({
        "title":format!("{title} {filename}"),
        "kind":kind,
        "edit":{"documentChanges":[
            {"kind":"create","uri":target},
            {"textDocument":{"uri":target,"version":null},"edits":[
                {"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":0}},"newText":fix.content}
            ]},
            {"textDocument":{"uri":uri,"version":version},"edits":[{"range":range,"newText":fix.replacement}]}
        ]}
    }))
}

fn pull_member_action(
    request: &CodeActionParams,
    text: &str,
    version: i32,
    versioned: bool,
    fix: yog_script_analyze::InterfaceFix,
) -> Option<Value> {
    let uri = request.text_document.uri.as_str();
    let edit = json!({"range":super::document::range(text,fix.at,fix.at)?,"newText":fix.insertion});
    let changes = if versioned {
        json!({"documentChanges":[{"textDocument":{"uri":uri,"version":version},"edits":[edit]}]})
    } else {
        json!({"changes":{(uri):[edit]}})
    };
    Some(json!({"title":fix.title,"kind":"refactor.rewrite.pullMemberUp","edit":changes}))
}

fn extract_interface_action(
    request: &CodeActionParams,
    text: &str,
    version: i32,
    versioned: bool,
    fix: yog_script_analyze::ExtractInterface,
) -> Option<Value> {
    let uri = request.text_document.uri.as_str();
    let edits = fix
        .edits
        .into_iter()
        .map(|edit| {
            Some(json!({"range":super::document::range(text,edit.at,edit.at)?,"newText":edit.text}))
        })
        .collect::<Option<Vec<_>>>()?;
    let changes = if versioned {
        json!({"documentChanges":[{"textDocument":{"uri":uri,"version":version},"edits":edits}]})
    } else {
        json!({"changes":{ (uri):edits }})
    };
    Some(json!({"title":fix.title,"kind":"refactor.extract.interface","edit":changes}))
}

fn quick_fixes(
    request: &CodeActionParams,
    text: &str,
    version: i32,
    versioned: bool,
    path: &str,
    opened: &crate::script::OpenSources<'_>,
) -> Vec<Value> {
    let mut fixes = Vec::new();
    for diagnostic in &request.context.diagnostics {
        let action = if let Some(span) = selected_diagnostic(
            request,
            text,
            diagnostic,
            yog_ids::script_problem::UNKNOWN_TYPE,
        ) {
            crate::script::missing_import(path, text, span, opened)
                .map(|fix| import_action(request, version, versioned, diagnostic, fix))
        } else if let Some(span) =
            selected_diagnostic(request, text, diagnostic, yog_ids::script_problem::INHERIT)
        {
            crate::script::generate_interface(path, text, span, opened).and_then(|fix| {
                interface_action(request, text, version, versioned, diagnostic, fix)
            })
        } else {
            None
        };
        if let Some(action) = action
            && !fixes
                .iter()
                .any(|old: &Value| old["title"] == action["title"] && old["edit"] == action["edit"])
        {
            fixes.push(action);
        }
    }
    fixes
}

fn interface_action(
    request: &CodeActionParams,
    text: &str,
    version: i32,
    versioned: bool,
    diagnostic: &Diagnostic,
    fix: yog_script_analyze::InterfaceFix,
) -> Option<Value> {
    let uri = request.text_document.uri.as_str();
    let edit = json!({"range":super::document::range(text,fix.at,fix.at)?,"newText":fix.insertion});
    let changes = if versioned {
        json!({"documentChanges":[{"textDocument":{"uri":uri,"version":version},"edits":[edit]}]})
    } else {
        json!({"changes":{ (uri):[edit] }})
    };
    Some(
        json!({"title":fix.title,"kind":"quickfix","isPreferred":true,"diagnostics":[diagnostic],"edit":changes}),
    )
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

fn selected_diagnostic(
    request: &CodeActionParams,
    text: &str,
    diagnostic: &Diagnostic,
    expected: &str,
) -> Option<Span> {
    if !matches!(&diagnostic.code, Some(NumberOrString::String(code)) if code == expected) {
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
