//! Translate checked source edits into a standard LSP WorkspaceEdit.

use std::{collections::BTreeMap, path::PathBuf};

use lsp_types::{Position, TextEdit, Uri};
use serde_json::{Value, json};
use yog_script_analyze::RenameError;

use super::document::{offset, range};
use crate::script::{
    OpenSources, ProjectEdit, prepare_project_rename, rename_project, with_refactor_env,
};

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
    })
    .or_else(|| prepare_project_rename(path, text, cursor, opened))?;
    Some(json!({
        "range": range(text, span.start, span.end)?,
        "placeholder": text.get(span.start as usize..span.end as usize)?
    }))
}

pub(super) fn edit(
    uri: &Uri,
    text: &str,
    version: impl Fn(&Uri) -> Option<i32>,
    position: Position,
    new_name: &str,
    opened: &OpenSources<'_>,
    versioned: bool,
) -> Result<Value, RequestError> {
    let path = super::uri::file_path(uri).ok_or_else(unsupported)?;
    let path = path.to_str().ok_or_else(unsupported)?;
    let cursor = offset(text, position).ok_or_else(unsupported)?;
    let result = with_refactor_env(path, opened, |env| {
        yog_script_analyze::rename_local(path, text, cursor, new_name, env)
    });
    let changes = match result {
        Ok(spans) => vec![ProjectEdit {
            path: PathBuf::from(path),
            text: text.to_owned(),
            spans,
        }],
        Err(RenameError::Unsupported) => {
            rename_project(path, text, cursor, new_name, opened).map_err(failure)?
        }
        Err(error) => return Err(failure(error)),
    };
    workspace_edit(changes, new_name, version, versioned).ok_or_else(unsupported)
}

fn workspace_edit(
    changes: Vec<ProjectEdit>,
    new_name: &str,
    version: impl Fn(&Uri) -> Option<i32>,
    versioned: bool,
) -> Option<Value> {
    let mut plain = BTreeMap::new();
    let mut documents = Vec::new();
    for change in changes {
        let uri = super::uri::file_uri(&change.path)?;
        let edits = change
            .spans
            .into_iter()
            .map(|span| {
                Some(TextEdit::new(
                    range(&change.text, span.start, span.end)?,
                    new_name.to_owned(),
                ))
            })
            .collect::<Option<Vec<_>>>()?;
        if versioned {
            documents
                .push(json!({"textDocument":{"uri":uri,"version":version(&uri)},"edits":edits}));
        } else {
            plain.insert(uri.to_string(), edits);
        }
    }
    Some(if versioned {
        json!({"documentChanges":documents})
    } else {
        json!({"changes":plain})
    })
}
