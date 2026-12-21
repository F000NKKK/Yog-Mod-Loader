//! Translate the analyzer's lexical edit into a standard LSP WorkspaceEdit.

use lsp_types::{Position, TextEdit, Uri};
use serde_json::{Value, json};
use yog_script_analyze::RenameError;

use super::document::{offset, range};
use crate::script::{OpenSources, with_refactor_env};

type RequestError = (i32, String);

pub(super) fn unsupported() -> RequestError {
    failure(RenameError::Unsupported)
}

fn failure(error: RenameError) -> RequestError {
    (-32803, error.to_string())
}

pub(super) fn prepare(
    uri: &Uri,
    text: &str,
    position: Position,
    opened: &OpenSources<'_>,
) -> Option<Value> {
    let path = super::uri::file_path(uri)?;
    let path = path.to_str()?;
    let cursor = offset(text, position)?;
    let span = with_refactor_env(path, opened, |env| {
        yog_script_analyze::prepare_local_rename(path, text, cursor, env)
    })?;
    Some(json!({
        "range": range(text, span.start, span.end)?,
        "placeholder": text.get(span.start as usize..span.end as usize)?
    }))
}

pub(super) fn edit(
    uri: &Uri,
    text: &str,
    version: i32,
    position: Position,
    new_name: &str,
    opened: &OpenSources<'_>,
    versioned: bool,
) -> Result<Value, RequestError> {
    let path = super::uri::file_path(uri).ok_or_else(unsupported)?;
    let path = path.to_str().ok_or_else(unsupported)?;
    let cursor = offset(text, position).ok_or_else(unsupported)?;
    let spans = with_refactor_env(path, opened, |env| {
        yog_script_analyze::rename_local(path, text, cursor, new_name, env)
    })
    .map_err(failure)?;
    let edits = spans
        .into_iter()
        .map(|span| {
            Some(TextEdit::new(
                range(text, span.start, span.end)?,
                new_name.to_owned(),
            ))
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(unsupported)?;
    if versioned {
        Ok(
            json!({"documentChanges":[{"textDocument":{"uri":uri,"version":version},"edits":edits}]}),
        )
    } else {
        Ok(json!({"changes":{uri.as_str():edits}}))
    }
}
