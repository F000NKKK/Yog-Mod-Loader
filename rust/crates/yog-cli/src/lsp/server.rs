//! A single stdio client owns a session and its unsaved file contents.

use std::{collections::HashMap, io};

use lsp_types::{
    CompletionParams, DidChangeTextDocumentParams, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, GotoDefinitionParams, HoverParams, PublishDiagnosticsParams,
    SemanticTokensParams, SignatureHelpParams, Url,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use substrate_framing::{read_frame, write_frame};

use super::{completion, diagnostics, document, semantic, signature};

#[derive(Default)]
struct Session {
    documents: HashMap<Url, String>,
    initialized: bool,
    shutdown: bool,
    signature_label_offsets: bool,
}

impl Session {
    fn notify(&mut self, method: &str, params: Value) -> Option<PublishDiagnosticsParams> {
        if !self.initialized || self.shutdown {
            return None;
        }
        match method {
            "textDocument/didOpen" => {
                let DidOpenTextDocumentParams { text_document } = decode(params).ok()?;
                let result = diagnostics::analyze(
                    &text_document.uri,
                    &text_document.text,
                    text_document.version,
                );
                self.documents.insert(text_document.uri, text_document.text);
                result
            }
            "textDocument/didChange" => {
                let mut change = decode::<DidChangeTextDocumentParams>(params).ok()?;
                let current = self.documents.get_mut(&change.text_document.uri)?;
                let last = change.content_changes.pop()?;
                if last.range.is_some() {
                    return None;
                }
                *current = last.text;
                diagnostics::analyze(
                    &change.text_document.uri,
                    current,
                    change.text_document.version,
                )
            }
            "textDocument/didClose" => {
                let DidCloseTextDocumentParams { text_document } = decode(params).ok()?;
                self.documents.remove(&text_document.uri)?;
                Some(PublishDiagnosticsParams::new(
                    text_document.uri,
                    vec![],
                    None,
                ))
            }
            _ => None,
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, (i32, String)> {
        if method == "initialize" && !self.initialized {
            self.initialized = true;
            self.signature_label_offsets = params.pointer(
                "/capabilities/textDocument/signatureHelp/signatureInformation/parameterInformation/labelOffsetSupport",
            ).and_then(Value::as_bool).unwrap_or(false);
            return Ok(json!({ "capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": { "openClose": true, "change": 1 },
                "hoverProvider": true,
                "definitionProvider": true,
                "signatureHelpProvider": {"triggerCharacters":["(", ","], "retriggerCharacters":[")"]},
                "completionProvider": {"triggerCharacters":["."]},
                "semanticTokensProvider": {
                    "legend": {"tokenTypes": semantic::LEGEND, "tokenModifiers": semantic::MODIFIERS},
                    "full": true
                }
            }, "serverInfo": { "name": "Yog Script", "version": env!("CARGO_PKG_VERSION") } }));
        }
        if !self.initialized {
            return Err((-32002, "Server not initialized".into()));
        }
        if self.shutdown || method == "initialize" {
            return Err((-32600, "Invalid request in this session state".into()));
        }
        match method {
            "shutdown" => {
                self.shutdown = true;
                Ok(Value::Null)
            }
            "textDocument/completion" => {
                let request = decode::<CompletionParams>(params)?.text_document_position;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|text| {
                    completion::items(&uri, text, request.position)
                })))
            }
            "textDocument/signatureHelp" => {
                let request = decode::<SignatureHelpParams>(params)?.text_document_position_params;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|text| {
                    signature::help(&uri, text, request.position, self.signature_label_offsets)
                })))
            }
            "textDocument/hover" => {
                let request = decode::<HoverParams>(params)?.text_document_position_params;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|text| {
                    document::hover(&uri, text, request.position)
                })))
            }
            "textDocument/definition" => {
                let request = decode::<GotoDefinitionParams>(params)?.text_document_position_params;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|text| {
                    document::definition(&uri, text, request.position)
                })))
            }
            "textDocument/semanticTokens/full" => {
                let request = decode::<SemanticTokensParams>(params)?;
                let uri = request.text_document.uri;
                let tokens = self.documents.get(&uri).and_then(|text| {
                    let path = uri.to_file_path().ok()?;
                    Some(semantic::tokens(path.to_str()?, text))
                });
                Ok(json!(tokens))
            }
            _ => Err((-32601, format!("Method not found: {method}"))),
        }
    }
}

fn decode<T: DeserializeOwned>(params: Value) -> Result<T, (i32, String)> {
    serde_json::from_value(params).map_err(|error| (-32602, error.to_string()))
}

/// Serves standard LSP requests until the editor exits or closes stdin.
///
/// # Errors
///
/// The framed input or output failed, or the client exited without shutdown.
pub fn run() -> io::Result<()> {
    serve(io::stdin().lock(), io::stdout().lock())
}

fn serve(mut input: impl io::BufRead, mut output: impl io::Write) -> io::Result<()> {
    let mut session = Session::default();
    while let Some(mut message) = read_frame(&mut input)? {
        let params = message["params"].take();
        let method = message["method"].as_str().unwrap_or_default();
        if let Some(id) = message.get("id") {
            let response = match session.request(method, params) {
                Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                Err((code, message)) => {
                    json!({"jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message }})
                }
            };
            write_frame(&mut output, &response)?;
        } else if method == "exit" {
            return if session.shutdown {
                Ok(())
            } else {
                Err(io::Error::other("LSP exit before shutdown"))
            };
        } else if let Some(params) = session.notify(method, params) {
            write_frame(
                &mut output,
                &json!({
                    "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": params
                }),
            )?;
        }
    }
    Ok(())
}
