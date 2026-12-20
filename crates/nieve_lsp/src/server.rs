#[cfg(test)]
mod bundled_copy_tests;
mod code_action;
mod declaration;
mod document_highlight;
mod document_symbols;
mod documents;
mod folding_range;
mod inlay;
mod references;
mod rename;
mod selection_range;
mod semantic_tokens;
mod signature_help;

use lsp_server::{Connection, ErrorCode, Message, Request, Response};
use lsp_types::{
    CodeActionKind, CodeActionOptions, CodeActionProviderCapability, CompletionOptions,
    FoldingRangeProviderCapability, Hover, HoverContents, MarkupContent, MarkupKind, OneOf,
    PositionEncodingKind, RenameOptions, SelectionRangeProviderCapability, ServerCapabilities,
    SignatureHelpOptions, TextDocumentPositionParams, TextDocumentSyncCapability,
    TextDocumentSyncKind, WorkDoneProgressOptions,
};
use nieve_session::Cancelled;
use serde_json::Value;

use crate::{DECLARATION_METHOD, Result, position};
use documents::{Documents, View, unwind};

pub fn serve_stdio() -> Result<()> {
    let (connection, threads) = Connection::stdio();
    serve(&connection)?;
    drop(connection);
    threads.join()?;
    Ok(())
}

fn serve(connection: &Connection) -> Result<()> {
    let capabilities = ServerCapabilities {
        position_encoding: Some(PositionEncodingKind::UTF16),
        text_document_sync: Some(TextDocumentSyncCapability::Kind(
            TextDocumentSyncKind::INCREMENTAL,
        )),
        hover_provider: Some(lsp_types::HoverProviderCapability::Simple(true)),
        definition_provider: Some(OneOf::Left(true)),
        document_highlight_provider: Some(OneOf::Left(true)),
        document_symbol_provider: Some(OneOf::Left(true)),
        folding_range_provider: Some(FoldingRangeProviderCapability::Simple(true)),
        semantic_tokens_provider: Some(
            lsp_types::SemanticTokensServerCapabilities::SemanticTokensOptions(
                semantic_tokens::options(),
            ),
        ),
        selection_range_provider: Some(SelectionRangeProviderCapability::Simple(true)),
        references_provider: Some(OneOf::Left(true)),
        code_action_provider: Some(CodeActionProviderCapability::Options(CodeActionOptions {
            code_action_kinds: Some(vec![CodeActionKind::QUICKFIX, CodeActionKind::REFACTOR]),
            ..CodeActionOptions::default()
        })),
        rename_provider: Some(OneOf::Right(RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: WorkDoneProgressOptions::default(),
        })),
        inlay_hint_provider: Some(OneOf::Left(true)),
        signature_help_provider: Some(SignatureHelpOptions {
            trigger_characters: Some(vec!["(".to_owned(), ",".to_owned()]),
            retrigger_characters: Some(vec![")".to_owned()]),
            ..SignatureHelpOptions::default()
        }),
        completion_provider: Some(CompletionOptions {
            trigger_characters: Some(
                ["(", ",", "!", "[", "<", ":", "."]
                    .map(str::to_owned)
                    .to_vec(),
            ),
            ..CompletionOptions::default()
        }),
        ..ServerCapabilities::default()
    };
    let initialize = connection.initialize(serde_json::to_value(capabilities)?)?;
    let hierarchical_symbols = initialize
        .pointer("/capabilities/textDocument/documentSymbol/hierarchicalDocumentSymbolSupport")
        .and_then(Value::as_bool)
        .unwrap_or_default();
    let completion_snippets = initialize
        .pointer("/capabilities/textDocument/completion/completionItem/snippetSupport")
        .and_then(Value::as_bool)
        .unwrap_or_default();

    if initialize
        .pointer("/capabilities/workspace/didChangeWatchedFiles/dynamicRegistration")
        .and_then(Value::as_bool)
        .unwrap_or_default()
    {
        connection.sender.send(watch_source_files().into())?;
    }

    let mut documents = Documents::new(completion_snippets);
    for message in &connection.receiver {
        match message {
            Message::Request(request) => {
                if connection.handle_shutdown(&request)? {
                    return Ok(());
                }
                // Requests run on a snapshot in their own thread. A later change cancels them,
                // and they answer `ContentModified`.
                let view = documents.view();
                let sender = connection.sender.clone();
                std::thread::spawn(move || {
                    let _ = sender.send(handle(request, &view, hierarchical_symbols).into());
                });
            }
            Message::Notification(notification) => {
                if notification.method == "exit" {
                    return Err("received exit before shutdown".into());
                }
                match documents.apply(notification) {
                    Ok(notifications) => {
                        for notification in notifications {
                            connection.sender.send(notification.into())?;
                        }
                        // Diagnostics are computed off the main thread too. A pass that a newer
                        // change cancels publishes nothing; the newer pass replaces it.
                        let view = documents.view();
                        let sender = connection.sender.clone();
                        std::thread::spawn(move || {
                            if let Ok(notifications) = view.diagnostics() {
                                for notification in notifications {
                                    let _ = sender.send(notification.into());
                                }
                            }
                        });
                    }
                    Err(error) => eprintln!("nieve lsp: {error}"),
                }
            }
            Message::Response(_) => {}
        }
    }
    Ok(())
}

/// Ask the client to report changes to Nieve files on disk, so files that are not open stay
/// current.
fn watch_source_files() -> Request {
    use lsp_types::{
        DidChangeWatchedFilesRegistrationOptions, FileSystemWatcher, GlobPattern, Registration,
        RegistrationParams,
    };
    let options = DidChangeWatchedFilesRegistrationOptions {
        watchers: ["**/*.nv", "**/nieve.json", "**/nieve.jsonc"]
            .into_iter()
            .map(|pattern| FileSystemWatcher {
                glob_pattern: GlobPattern::String(pattern.to_owned()),
                kind: None,
            })
            .collect(),
    };
    Request::new(
        "nieve/watch-source-files".to_owned().into(),
        "client/registerCapability".to_owned(),
        RegistrationParams {
            registrations: vec![Registration {
                id: "nieve-source-files".to_owned(),
                method: "workspace/didChangeWatchedFiles".to_owned(),
                register_options: serde_json::to_value(options).ok(),
            }],
        },
    )
}

/// Answer a request on a view, or `ContentModified` if a change cancelled it.
fn handle(request: Request, view: &View, hierarchical_symbols: bool) -> Response {
    let id = request.id.clone();
    Cancelled::catch(std::panic::AssertUnwindSafe(|| {
        dispatch(request, view, hierarchical_symbols)
    }))
    .unwrap_or_else(|_| {
        Response::new_err(
            id,
            ErrorCode::ContentModified as i32,
            "the document changed while the request ran".to_owned(),
        )
    })
}

#[cfg(test)]
fn respond(request: Request, documents: &Documents, hierarchical_symbols: bool) -> Response {
    handle(request, &documents.view(), hierarchical_symbols)
}

fn dispatch(request: Request, documents: &View, hierarchical_symbols: bool) -> Response {
    let method = request.method.as_str();
    if method == DECLARATION_METHOD {
        return declaration::respond(request, documents);
    }
    if method == "textDocument/codeAction" {
        return code_action::respond(request, documents);
    }
    if method == "textDocument/documentHighlight" {
        return document_highlight::respond(request, documents);
    }
    if method == "textDocument/documentSymbol" {
        return document_symbols::respond(request, documents, hierarchical_symbols);
    }
    if method == "textDocument/foldingRange" {
        return folding_range::respond(request, documents);
    }
    if method == "textDocument/semanticTokens/full" {
        return semantic_tokens::respond(request, documents);
    }
    if method == "textDocument/selectionRange" {
        return selection_range::respond(request, documents);
    }
    if method == "textDocument/inlayHint" {
        return inlay::respond(request, documents);
    }
    if method == "textDocument/references" {
        return references::respond(request, documents);
    }
    if method == "textDocument/prepareRename" {
        return rename::prepare(request, documents);
    }
    if method == "textDocument/rename" {
        return rename::respond(request, documents);
    }
    if method == "textDocument/signatureHelp" {
        return signature_help::respond(request, documents);
    }
    if !matches!(
        method,
        "textDocument/hover" | "textDocument/definition" | "textDocument/completion"
    ) {
        return Response::new_err(request.id, ErrorCode::MethodNotFound as i32, request.method);
    }
    let params = match serde_json::from_value::<TextDocumentPositionParams>(request.params) {
        Ok(params) => params,
        Err(error) => {
            return Response::new_err(
                request.id,
                ErrorCode::InvalidParams as i32,
                error.to_string(),
            );
        }
    };

    let result = documents
        .get(&params.text_document.uri)
        .and_then(|document| {
            let offset = position::byte_offset(document.text, params.position)?;
            if method == "textDocument/completion" {
                if documents::is_package_manifest(&params.text_document.uri) {
                    let items = unwind(documents.snapshot().manifest_completions(
                        document.parsed,
                        document.text,
                        offset,
                    ));
                    return Some(serde_json::to_value(completion_items(
                        document.text,
                        items,
                        documents.completion_snippets,
                    )));
                }
                let at = documents.at(&params.text_document.uri, offset)?;
                let items = unwind(documents.snapshot().completions(at));
                return Some(serde_json::to_value(completion_items(
                    document.text,
                    items,
                    documents.completion_snippets,
                )));
            }
            if method == "textDocument/hover"
                && let Some(reference) =
                    document.parsed.keyword_documentation(offset).or_else(|| {
                        document
                            .parsed
                            .attribute_documentation(document.text, offset)
                    })
            {
                return Some(serde_json::to_value(Hover {
                    contents: HoverContents::Markup(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value: if reference.topic.example.trim().is_empty() {
                            reference.topic.summary.to_owned()
                        } else {
                            format!(
                                "{}\n\n```nieve\n{}\n```",
                                reference.topic.summary, reference.topic.example
                            )
                        },
                    }),
                    range: Some(position::lsp_range(document.text, reference.span)),
                }));
            }
            let at = documents.at(&params.text_document.uri, offset)?;
            let snapshot = documents.snapshot();
            let symbol = unwind(snapshot.symbol_at(at));
            if method == "textDocument/hover"
                && symbol.as_ref().is_none_or(|(_, symbol)| {
                    symbol.kind == nieve_analysis::SymbolKind::BuiltinType
                })
                && let Some(builtin) = unwind(snapshot.builtin_type_documentation(at))
            {
                // Name the declaration the reference resolved to, such as `nv::outcome::Option`.
                let origin = symbol
                    .as_ref()
                    .and_then(|(_, symbol)| symbol.origin.as_deref())
                    .map(|origin| format!("\n\n{origin}"))
                    .unwrap_or_default();
                let description = symbol
                    .as_ref()
                    .and_then(|(_, symbol)| symbol.documentation.as_deref())
                    .unwrap_or(&builtin.description);
                return Some(serde_json::to_value(Hover {
                    contents: HoverContents::Markup(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value: format!(
                            "**Built-in type**\n\n{}{origin}\n\n```nieve\n{}\n```",
                            description, builtin.signature
                        ),
                    }),
                    range: Some(position::lsp_range(document.text, builtin.span)),
                }));
            }
            let (file, symbol) = symbol?;
            let result = if method == "textDocument/hover" {
                serde_json::to_value(Hover {
                    contents: HoverContents::Markup(MarkupContent {
                        kind: if symbol.documentation.is_some() || symbol.origin.is_some() {
                            MarkupKind::Markdown
                        } else {
                            MarkupKind::PlainText
                        },
                        value: if symbol.documentation.is_some() || symbol.origin.is_some() {
                            let operation = matches!(
                                symbol.kind,
                                nieve_analysis::SymbolKind::Function
                                    | nieve_analysis::SymbolKind::Operation
                            ) && symbol.origin.is_some()
                                || symbol.kind == nieve_analysis::SymbolKind::Operation;
                            let mut summary = String::from(if operation {
                                "**Operation**"
                            } else if symbol.kind == nieve_analysis::SymbolKind::BuiltinType {
                                "**Built-in type**"
                            } else {
                                "**Declaration**"
                            });
                            if let Some(docs) = &symbol.documentation {
                                summary.push_str(&format!("\n\n{docs}"));
                            }
                            if let Some(origin) = &symbol.origin {
                                summary.push_str(&format!("\n\n{origin}"));
                            }
                            format!("{summary}\n\n```nieve\n{}\n```", symbol.signature)
                        } else {
                            symbol.signature.into_owned()
                        },
                    }),
                    range: None,
                })
            } else {
                serde_json::to_value(documents.location(&nieve_session::Location {
                    file,
                    span: symbol.definition,
                })?)
            };
            Some(result)
        });
    match result.transpose() {
        Ok(value) => Response::new_ok(request.id, value.unwrap_or(Value::Null)),
        Err(error) => Response::new_err(
            request.id,
            ErrorCode::InternalError as i32,
            error.to_string(),
        ),
    }
}

fn completion_items(
    text: &str,
    items: Vec<nieve_analysis::Completion<'_>>,
    snippets: bool,
) -> Vec<lsp_types::CompletionItem> {
    use lsp_types::{
        CompletionItem, CompletionItemKind, CompletionTextEdit, InsertTextFormat, TextEdit,
    };
    use nieve_analysis::SymbolKind;

    items
        .into_iter()
        .map(|item| {
            let (kind, priority) = match item.kind {
                SymbolKind::ArgumentLabel => (CompletionItemKind::FIELD, 0),
                SymbolKind::Parameter | SymbolKind::Local => (CompletionItemKind::VARIABLE, 1),
                SymbolKind::Function | SymbolKind::Operation => (CompletionItemKind::FUNCTION, 2),
                SymbolKind::Attribute => (CompletionItemKind::FUNCTION, 2),
                SymbolKind::Module => (CompletionItemKind::MODULE, 2),
                SymbolKind::Keyword => (CompletionItemKind::KEYWORD, 2),
                SymbolKind::Reference => (CompletionItemKind::REFERENCE, 2),
                SymbolKind::BuiltinType => (CompletionItemKind::CLASS, 2),
                SymbolKind::TypeParameter => (CompletionItemKind::TYPE_PARAMETER, 1),
                SymbolKind::Struct => (CompletionItemKind::STRUCT, 1),
                SymbolKind::Enum => (CompletionItemKind::ENUM, 0),
                SymbolKind::TypeAlias => (CompletionItemKind::CLASS, 1),
                SymbolKind::Trait => (CompletionItemKind::INTERFACE, 2),
                SymbolKind::Field => (CompletionItemKind::FIELD, 1),
                SymbolKind::Constant => (CompletionItemKind::CONSTANT, 1),
                SymbolKind::Diagnostic => (CompletionItemKind::REFERENCE, 2),
                SymbolKind::Requirement => (CompletionItemKind::REFERENCE, 2),
            };
            let mut insert_text_format = None;
            let text_edit = item.edit.map(|edit| {
                let replacement = match edit.snippet {
                    Some(snippet) if snippets => {
                        insert_text_format = Some(InsertTextFormat::SNIPPET);
                        snippet
                    }
                    _ => edit.replacement,
                };
                CompletionTextEdit::Edit(TextEdit::new(
                    position::lsp_range(text, edit.range),
                    replacement,
                ))
            });
            CompletionItem {
                label: if item.kind == SymbolKind::ArgumentLabel && text_edit.is_some() {
                    format!("{}:", item.name)
                } else {
                    item.name.to_string()
                },
                kind: Some(kind),
                detail: Some(item.signature.into_owned()),
                sort_text: Some(format!("{priority}:{}", item.name)),
                filter_text: text_edit.as_ref().map(|_| item.name.into_owned()),
                insert_text_format,
                text_edit,
                ..CompletionItem::default()
            }
        })
        .collect()
}
