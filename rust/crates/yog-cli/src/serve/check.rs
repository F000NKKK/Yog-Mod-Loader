//! A source as it's being edited, checked: what an editor shows live —
//! its syntax, then every problem its format finds, each at its line and
//! column.

use yog_data::{Diagnostic, Schema};

/// What [`check`] found.
#[derive(Debug, Default, Schema)]
pub(crate) struct Checked {
    pub(crate) problems: Vec<Diagnostic>,
    /// Absent for non-Script formats. UTF-8 byte offsets into the submitted text.
    #[data(default)]
    pub(crate) semantic_tokens: Option<Vec<WireToken>>,
}

#[derive(Debug, Schema)]
pub(crate) struct WireToken {
    start: u32,
    end: u32,
    kind: String,
    #[data(default)]
    definition: Option<WireSpan>,
    #[data(default)]
    project_definition: Option<crate::script::ScriptLocation>,
    #[data(default)]
    documentation: Option<String>,
    #[data(default)]
    signature: Option<String>,
}

#[derive(Debug, Schema)]
struct WireSpan {
    start: u32,
    end: u32,
}

#[derive(Debug, Schema)]
struct WireCompletion {
    start: u32,
    end: u32,
    names: Vec<WireCompletionName>,
}

#[derive(Debug, Schema)]
struct WireCompletionName {
    spelling: String,
    kind: String,
}

pub(crate) fn complete(path: &str, text: &str, offset: Option<usize>) -> yog_data::Value {
    if yog_ids::Format::of_path(std::path::Path::new(path)) != Some(yog_ids::Format::Script) {
        return yog_data::Value::Null;
    }
    let Some(result) = offset.and_then(|offset| {
        if yog_script_analyze::is_member_completion(text, offset) {
            crate::script::complete_members(path, text, offset)
        } else {
            yog_script_analyze::complete_locals(path, text, offset)
        }
    }) else {
        return yog_data::Value::Null;
    };
    WireCompletion {
        start: result.range.start,
        end: result.range.end,
        names: result
            .names
            .into_iter()
            .map(|name| WireCompletionName {
                spelling: name.spelling,
                kind: name.kind.name().to_owned(),
            })
            .collect(),
    }
    .write()
}

/// The text of the file at `path` (unsaved, as edited), checked: a syntax
/// error, or what its format finds (none for a format it doesn't know).
pub(crate) fn check(path: &str, text: &str) -> Checked {
    // Yog Script is code, not Yog Data: its own reader says what's wrong.
    let format = yog_ids::Format::of_path(std::path::Path::new(path));
    if format == Some(yog_ids::Format::Script) {
        let (problems, semantic) = crate::script::highlight_text(path, text);
        return Checked {
            problems,
            semantic_tokens: Some(
                semantic
                    .into_iter()
                    .map(|(token, project_definition)| WireToken {
                        start: token.span.start,
                        end: token.span.end,
                        kind: token.kind.name().to_owned(),
                        definition: token.definition.map(|span| WireSpan {
                            start: span.start,
                            end: span.end,
                        }),
                        project_definition,
                        documentation: token.documentation,
                        signature: token.signature,
                    })
                    .collect(),
            ),
        };
    }
    if format == Some(yog_ids::Format::Nanites) {
        let problems = match crate::script::mod_root(std::path::Path::new(path)) {
            Some(root) => crate::script::check_text(path, text, root, None),
            None => yog_script_build::check_source(path, text),
        };
        return Checked {
            problems,
            semantic_tokens: None,
        };
    }
    let doc = match yog_data::text::parse(text) {
        Ok(doc) => doc,
        Err(e) => {
            return Checked {
                problems: vec![Diagnostic::syntax(e)],
                semantic_tokens: None,
            };
        }
    };
    let Some(format) = yog_ids::Format::of_path(std::path::Path::new(path)) else {
        return Checked::default();
    };
    let problems = yog_formats::problems(format, &doc.value)
        .into_iter()
        .map(|p| yog_data::placed(text, &doc, p))
        .collect();
    Checked {
        problems,
        semantic_tokens: None,
    }
}
