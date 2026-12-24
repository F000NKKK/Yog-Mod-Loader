//! A single stdio client owns a session and its unsaved file contents.

use std::{collections::HashMap, io, path::PathBuf, sync::Arc};
mod background;

use lsp_types::{
    CodeLensParams, CompletionParams, DidChangeTextDocumentParams, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, DocumentHighlightParams, DocumentSymbolParams, GotoDefinitionParams,
    HoverParams, InlayHintParams, PublishDiagnosticsParams, ReferenceParams, RenameParams,
    SemanticTokensParams, SignatureHelpParams, TextDocumentPositionParams, Uri,
    WorkspaceSymbolParams,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{
    code_action, completion, diagnostics, document, inlay, outline, rename, semantic, signature,
    workspace,
};

#[derive(Clone)]
struct OpenDocument {
    text: Arc<str>,
    version: i32,
}
#[derive(Default)]
struct Session {
    project_cache: std::sync::Arc<crate::script::ProjectCache>,
    background_cancel: Option<background::Cancellation>,
    documents: HashMap<Uri, OpenDocument>,
    workspace_roots: Vec<PathBuf>,
    initialized: bool,
    shutdown: bool,
    signature_label_offsets: bool,
    completion_label_details: bool,
    completion_snippets: bool,
    hierarchical_symbols: bool,
    versioned_edits: bool,
    resource_create: bool,
    semantic_refresh: bool,
    inlay_refresh: bool,
    code_lens_refresh: bool,
    refresh_id: u64,
    type_hierarchy: super::type_hierarchy::State,
    call_hierarchy: super::call_hierarchy::Registry,
}

impl Session {
    fn opened_sources<'a>(
        documents: impl Iterator<Item = (&'a Uri, &'a OpenDocument)>,
    ) -> Vec<(PathBuf, &'a str)> {
        let mut sources: Vec<_> = documents
            .filter_map(|(uri, doc)| Some((super::uri::file_path(uri)?, doc.text.as_ref())))
            .collect();
        sources.sort_by(|(a, _), (b, _)| a.cmp(b));
        sources
    }

    fn snapshot(&self) -> Self {
        Self {
            documents: self.documents.clone(),
            workspace_roots: self.workspace_roots.clone(),
            initialized: self.initialized,
            hierarchical_symbols: self.hierarchical_symbols,
            signature_label_offsets: self.signature_label_offsets,
            completion_label_details: self.completion_label_details,
            completion_snippets: self.completion_snippets,
            versioned_edits: self.versioned_edits,
            resource_create: self.resource_create,
            project_cache: Arc::clone(&self.project_cache),
            ..Self::default()
        }
    }

    fn diagnostics_for(&self, cancelled: impl Fn() -> bool) -> Vec<PublishDiagnosticsParams> {
        let opened = Self::opened_sources(self.documents.iter());
        let mut documents: Vec<_> = self.documents.iter().collect();
        documents.sort_by(|(a, _), (b, _)| a.as_str().cmp(b.as_str()));
        let mut projects = HashMap::new();
        let mut result = Vec::new();
        for (uri, doc) in documents {
            if cancelled() {
                break;
            }
            let path = super::uri::file_path(uri);
            let root = path.as_deref().and_then(crate::script::mod_root);
            let project = root.map(|root| {
                projects
                    .entry(root.to_owned())
                    .or_insert_with(|| self.project_cache.snapshot(root, &opened, None))
            });
            if let Some(params) = diagnostics::analyze(
                uri,
                &doc.text,
                doc.version,
                project.map(|snapshot| &snapshot.project),
            ) {
                result.push(params);
            }
        }
        result
    }

    /// Update the synchronized buffer immediately. Diagnostics are deliberately
    /// separate worker jobs: typing and formatting never wait for them.
    fn notify(&mut self, method: &str, params: Value) -> Option<(Uri, bool)> {
        if !self.initialized || self.shutdown {
            return None;
        }
        let changed = match method {
            "textDocument/didOpen" => {
                let DidOpenTextDocumentParams { text_document } = decode(params).ok()?;
                let uri = text_document.uri;
                self.documents.insert(
                    uri.clone(),
                    OpenDocument {
                        text: Arc::from(text_document.text),
                        version: text_document.version,
                    },
                );
                (uri, false)
            }
            "textDocument/didChange" => {
                let mut change = decode::<DidChangeTextDocumentParams>(params).ok()?;
                let current = self.documents.get_mut(&change.text_document.uri)?;
                let last = change.content_changes.pop()?;
                if last.range.is_some() || change.text_document.version <= current.version {
                    return None;
                }
                current.text = Arc::from(last.text);
                current.version = change.text_document.version;
                (change.text_document.uri, false)
            }
            "textDocument/didClose" => {
                let DidCloseTextDocumentParams { text_document } = decode(params).ok()?;
                self.documents.remove(&text_document.uri)?;
                (text_document.uri, true)
            }
            _ => return None,
        };
        Some(changed)
    }

    fn refresh_requests(&mut self, affected: usize) -> Vec<Value> {
        if affected < 2 {
            return Vec::new();
        }
        [
            (self.semantic_refresh, "workspace/semanticTokens/refresh"),
            (self.inlay_refresh, "workspace/inlayHint/refresh"),
            (self.code_lens_refresh, "workspace/codeLens/refresh"),
        ]
        .into_iter()
        .filter(|(enabled, _)| *enabled)
        .map(|(_, method)| {
            self.refresh_id += 1;
            json!({"jsonrpc":"2.0","id":format!("yog-refresh-{}",self.refresh_id),"method":method})
        })
        .collect()
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, (i32, String)> {
        if method == "initialize" && !self.initialized {
            self.initialized = true;
            self.workspace_roots = workspace::roots(&params);
            self.signature_label_offsets = params.pointer(
                "/capabilities/textDocument/signatureHelp/signatureInformation/parameterInformation/labelOffsetSupport",
            ).and_then(Value::as_bool).unwrap_or(false);
            self.completion_label_details = params
                .pointer("/capabilities/textDocument/completion/completionItem/labelDetailsSupport")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            self.completion_snippets = params
                .pointer("/capabilities/textDocument/completion/completionItem/snippetSupport")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            self.hierarchical_symbols = params
                .pointer(
                    "/capabilities/textDocument/documentSymbol/hierarchicalDocumentSymbolSupport",
                )
                .and_then(Value::as_bool)
                .unwrap_or(false);
            self.versioned_edits = params
                .pointer("/capabilities/workspace/workspaceEdit/documentChanges")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            self.resource_create = self.versioned_edits
                && params
                    .pointer("/capabilities/workspace/workspaceEdit/resourceOperations")
                    .and_then(Value::as_array)
                    .is_some_and(|operations| operations.iter().any(|op| op == "create"));
            self.semantic_refresh = params
                .pointer("/capabilities/workspace/semanticTokens/refreshSupport")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            self.inlay_refresh = params
                .pointer("/capabilities/workspace/inlayHint/refreshSupport")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            self.code_lens_refresh = params
                .pointer("/capabilities/workspace/codeLens/refreshSupport")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            return Ok(json!({ "capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": { "openClose": true, "change": 1 },
                "hoverProvider": true,
                "definitionProvider": true,
                "typeDefinitionProvider": true,
                "implementationProvider": true,
                "typeHierarchyProvider": true,
                "callHierarchyProvider": true,
                "codeActionProvider": { "codeActionKinds": ["source.organizeImports", "quickfix", "refactor.extract", "refactor.inline", "refactor.extract.function", "refactor.extract.interface", "refactor.extract.interfaceFile", "refactor.extract.moveType", "refactor.rewrite.pullMemberUp"] },
                "foldingRangeProvider": true,
                "documentFormattingProvider": true,
                "documentRangeFormattingProvider": true,
                "documentOnTypeFormattingProvider": {"firstTriggerCharacter": "}"},
                "documentSymbolProvider": true,
                "workspaceSymbolProvider": true,
                "documentHighlightProvider": true,
                "referencesProvider": true,
                "renameProvider": {"prepareProvider": true},
                "codeLensProvider": {"resolveProvider": false},
                "inlayHintProvider": {"resolveProvider": false},
                "signatureHelpProvider": {"triggerCharacters":["(", ","], "retriggerCharacters":[")"]},
                "completionProvider": {"triggerCharacters":[".", "["],"completionItem":{"labelDetailsSupport":true}},
                "experimental": {"semanticTokensPreview": true},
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
        let opened = Self::opened_sources(self.documents.iter());
        match method {
            "shutdown" => {
                self.shutdown = true;
                Ok(Value::Null)
            }
            "textDocument/completion" => {
                let request = decode::<CompletionParams>(params)?.text_document_position;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|doc| {
                    completion::items(
                        &uri,
                        &doc.text,
                        request.position,
                        completion::Capabilities {
                            label_details: self.completion_label_details,
                            snippets: self.completion_snippets,
                        },
                        &opened,
                        Some(&self.project_cache),
                    )
                })))
            }
            "textDocument/signatureHelp" => {
                let request = decode::<SignatureHelpParams>(params)?.text_document_position_params;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|doc| {
                    signature::help(
                        &uri,
                        &doc.text,
                        request.position,
                        self.signature_label_offsets,
                        &opened,
                        Some(&self.project_cache),
                    )
                })))
            }
            "textDocument/hover" => {
                let request = decode::<HoverParams>(params)?.text_document_position_params;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|doc| {
                    document::hover(
                        &uri,
                        &doc.text,
                        request.position,
                        &opened,
                        Some(&self.project_cache),
                    )
                })))
            }
            "textDocument/definition" => {
                let request = decode::<GotoDefinitionParams>(params)?.text_document_position_params;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|doc| {
                    document::definition(
                        &uri,
                        &doc.text,
                        request.position,
                        &opened,
                        Some(&self.project_cache),
                    )
                })))
            }
            "textDocument/typeDefinition" => {
                let request = decode::<TextDocumentPositionParams>(params)?;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|doc| {
                    document::type_definition(&uri, &doc.text, request.position, &opened)
                })))
            }
            "textDocument/implementation" => {
                let request = decode::<TextDocumentPositionParams>(params)?;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|doc| {
                    document::type_implementations(&uri, &doc.text, request.position, &opened)
                })))
            }
            "textDocument/prepareCallHierarchy" => {
                let request = decode::<TextDocumentPositionParams>(params)?;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|doc| {
                    self.call_hierarchy
                        .prepare(&uri, &doc.text, request.position, &opened)
                })))
            }
            "callHierarchy/incomingCalls" | "callHierarchy/outgoingCalls" => {
                let request = decode::<super::call_hierarchy::RelationsParams>(params)?;
                Ok(json!(self.call_hierarchy.relations(
                    request,
                    method == "callHierarchy/incomingCalls",
                    &opened
                )))
            }
            "textDocument/prepareTypeHierarchy" => {
                let request = decode::<TextDocumentPositionParams>(params)?;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|doc| {
                    self.type_hierarchy
                        .prepare(&uri, &doc.text, request.position, &opened)
                })))
            }
            "typeHierarchy/supertypes" | "typeHierarchy/subtypes" => {
                let item = params
                    .get("item")
                    .ok_or((-32602, "Missing hierarchy item".to_owned()))?;
                Ok(json!(self.type_hierarchy.expand(
                    item,
                    method == "typeHierarchy/supertypes",
                    &opened
                )))
            }
            "textDocument/foldingRange" => {
                let request = decode::<lsp_types::FoldingRangeParams>(params)?;
                let uri = request.text_document.uri;
                Ok(json!(
                    self.documents
                        .get(&uri)
                        .map(|doc| { document::folding_ranges(&doc.text) })
                ))
            }
            "textDocument/codeAction" => {
                let request = decode::<lsp_types::CodeActionParams>(params)?;
                let uri = &request.text_document.uri;
                Ok(json!(self.documents.get(uri).map(|doc| {
                    code_action::actions(
                        &request,
                        &doc.text,
                        doc.version,
                        self.versioned_edits,
                        self.resource_create,
                        &opened,
                        &self.project_cache,
                    )
                })))
            }
            "textDocument/formatting" => {
                let request = decode::<lsp_types::DocumentFormattingParams>(params)?;
                let uri = &request.text_document.uri;
                Ok(json!(self.documents.get(uri).and_then(|doc| {
                    super::formatting::edits(
                        uri,
                        &doc.text,
                        &request.options,
                        None,
                        &opened,
                        &self.project_cache,
                    )
                })))
            }
            "textDocument/rangeFormatting" => {
                let request = decode::<lsp_types::DocumentRangeFormattingParams>(params)?;
                let uri = &request.text_document.uri;
                Ok(json!(self.documents.get(uri).and_then(|doc| {
                    super::formatting::edits(
                        uri,
                        &doc.text,
                        &request.options,
                        Some(request.range),
                        &opened,
                        &self.project_cache,
                    )
                })))
            }
            "textDocument/onTypeFormatting" => {
                let request = decode::<lsp_types::DocumentOnTypeFormattingParams>(params)?;
                let uri = &request.text_document_position.text_document.uri;
                Ok(json!(self.documents.get(uri).and_then(|doc| {
                    super::formatting::on_type(
                        uri,
                        &doc.text,
                        &request.options,
                        request.text_document_position.position,
                        &request.ch,
                        &opened,
                        &self.project_cache,
                    )
                })))
            }
            "workspace/symbol" => {
                let request = decode::<WorkspaceSymbolParams>(params)?;
                Ok(json!(workspace::symbols(
                    &self.workspace_roots,
                    &opened,
                    &request.query
                )))
            }
            "textDocument/documentSymbol" => {
                let request = decode::<DocumentSymbolParams>(params)?;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|doc| {
                    outline::symbols(&uri, &doc.text, self.hierarchical_symbols)
                })))
            }
            "textDocument/inlayHint" => {
                let request = decode::<InlayHintParams>(params)?;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|doc| {
                    inlay::hints(
                        &uri,
                        &doc.text,
                        request.range,
                        &opened,
                        Some(&self.project_cache),
                    )
                })))
            }
            "textDocument/codeLens" => {
                let request = decode::<CodeLensParams>(params)?;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|doc| {
                    document::code_lenses(
                        &uri,
                        &doc.text,
                        &opened,
                        Some(&self.project_cache),
                        || {
                            self.background_cancel
                                .as_ref()
                                .is_some_and(background::Cancellation::cancelled)
                        },
                    )
                })))
            }
            "textDocument/references" => {
                let request = decode::<ReferenceParams>(params)?;
                let position = request.text_document_position;
                let uri = position.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|doc| {
                    document::references(
                        &uri,
                        &doc.text,
                        position.position,
                        request.context.include_declaration,
                        &opened,
                        Some(&self.project_cache),
                    )
                })))
            }
            "textDocument/prepareRename" => {
                let request = decode::<TextDocumentPositionParams>(params)?;
                let uri = request.text_document.uri;
                Ok(self
                    .documents
                    .get(&uri)
                    .and_then(|doc| rename::prepare(&uri, &doc.text, request.position, &opened))
                    .unwrap_or(Value::Null))
            }
            "textDocument/rename" => {
                let request = decode::<RenameParams>(params)?;
                let position = request.text_document_position;
                let uri = position.text_document.uri;
                let doc = self.documents.get(&uri).ok_or_else(rename::unsupported)?;
                rename::edit(
                    &uri,
                    &doc.text,
                    |uri| self.documents.get(uri).map(|doc| doc.version),
                    position.position,
                    &request.new_name,
                    &opened,
                    self.versioned_edits,
                )
            }
            "textDocument/documentHighlight" => {
                let request =
                    decode::<DocumentHighlightParams>(params)?.text_document_position_params;
                let uri = request.text_document.uri;
                Ok(json!(self.documents.get(&uri).and_then(|doc| {
                    document::highlights(
                        &uri,
                        &doc.text,
                        request.position,
                        &opened,
                        Some(&self.project_cache),
                    )
                })))
            }
            "workspace/semanticTokensPreview" => {
                let request = decode::<semantic::PreviewParams>(params)?;
                semantic::preview(&request, &self.workspace_roots, &opened)
                    .ok_or_else(|| (-32602, "Invalid semantic preview snapshot".into()))
            }
            "textDocument/semanticTokens/full" => {
                let request = decode::<SemanticTokensParams>(params)?;
                let uri = request.text_document.uri;
                let tokens = self.documents.get(&uri).and_then(|doc| {
                    let path = super::uri::file_path(&uri)?;
                    Some(semantic::tokens(
                        path.to_str()?,
                        &doc.text,
                        &opened,
                        Some(&self.project_cache),
                    ))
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
    background::run()
}

/// Serve isolated LSP sessions over a private local Yog IPC endpoint.
///
/// On Unix the endpoint is an absolute socket path in a private directory;
/// Windows uses a local Yog named pipe. Existing endpoints are not replaced.
///
/// # Errors
/// Returns an error if the local listener cannot bind or accept connections.
pub fn listen(endpoint: &str) -> io::Result<()> {
    background::listen(endpoint, None)
}

/// Serve LSP and a dedicated lightweight supervisor readiness channel.
///
/// The endpoints must be different and both use the same-user IPC policy.
/// # Errors
/// Returns an error if either listener cannot bind or accept connections.
pub fn listen_with_health(endpoint: &str, health: &str) -> io::Result<()> {
    background::listen(endpoint, Some(health))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_requests_respect_negotiated_capabilities() {
        let mut session = Session {
            inlay_refresh: true,
            ..Session::default()
        };
        assert!(session.refresh_requests(1).is_empty());
        let refreshes = session.refresh_requests(2);
        assert_eq!(refreshes.len(), 1);
        assert_eq!(refreshes[0]["method"], "workspace/inlayHint/refresh");
        session.semantic_refresh = true;
        let refreshes = session.refresh_requests(2);
        assert_eq!(refreshes.len(), 2);
        assert_eq!(refreshes[0]["method"], "workspace/semanticTokens/refresh");
        assert_eq!(refreshes[1]["method"], "workspace/inlayHint/refresh");
        assert_ne!(refreshes[0]["id"], refreshes[1]["id"]);
        session.code_lens_refresh = true;
        let refreshes = session.refresh_requests(2);
        assert_eq!(refreshes.len(), 3);
        assert_eq!(refreshes[2]["method"], "workspace/codeLens/refresh");
        assert_ne!(refreshes[1]["id"], refreshes[2]["id"]);
    }
}
