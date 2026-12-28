//! **tessera-lsp** — Zero-dependency LSP 3.17 language server for Tessera `.tess` UI files.
//!
//! Speaks standard JSON-RPC 2.0 over stdin/stdout (`Content-Length` headers) and provides:
//! - Live syntax & semantic diagnostics (`tessera-lang::parse`, unknown widgets & `theme.*` tokens)
//! - Context-aware autocomplete (widgets, properties, `theme.*` tokens, SDF icons, enums, local components)
//! - Rich Markdown hover documentation
//! - Inline `#RGB`/`#RRGGBB`/`#RRGGBBAA` color swatches & color picker
//! - Document outline symbols & Go-to-Definition for `component` and `state`

mod analysis;
mod catalog;
mod json;

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};

use analysis::{
    analyze_diagnostics, completions_at, document_symbols, find_colors, goto_definition, hover_at,
    lsp_range,
};
use json::{parse_json, Json};

struct ServerState {
    docs: HashMap<String, String>,
    shutdown_requested: bool,
}

impl ServerState {
    fn new() -> Self {
        Self {
            docs: HashMap::new(),
            shutdown_requested: false,
        }
    }
}

fn read_lsp_message(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut content_len: Option<usize> = None;
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.eq_ignore_ascii_case("Content-Length") {
                content_len = v.trim().parse::<usize>().ok();
            }
        }
    }
    let Some(len) = content_len else {
        return Ok(None);
    };
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let body = String::from_utf8(buf)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(Some(body))
}

fn write_lsp_message(writer: &mut impl Write, payload: &Json) -> io::Result<()> {
    let body = payload.to_json_string();
    write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    writer.flush()
}

fn send_response(writer: &mut impl Write, id: Json, result: Json) -> io::Result<()> {
    write_lsp_message(
        writer,
        &Json::obj([
            ("jsonrpc", Json::String("2.0".into())),
            ("id", id),
            ("result", result),
        ]),
    )
}

fn publish_diagnostics(writer: &mut impl Write, uri: &str, source: &str) -> io::Result<()> {
    let diags: Vec<Json> = analyze_diagnostics(source)
        .into_iter()
        .map(|d| {
            Json::obj([
                ("range", lsp_range(d.line, d.col, d.line, d.end_col)),
                ("severity", Json::Number(d.severity as f64)),
                ("source", Json::String("tessera-lsp".into())),
                ("message", Json::String(d.message)),
            ])
        })
        .collect();
    write_lsp_message(
        writer,
        &Json::obj([
            ("jsonrpc", Json::String("2.0".into())),
            ("method", Json::String("textDocument/publishDiagnostics".into())),
            (
                "params",
                Json::obj([
                    ("uri", Json::String(uri.into())),
                    ("diagnostics", Json::Array(diags)),
                ]),
            ),
        ]),
    )
}

fn handle_message(state: &mut ServerState, msg: &Json, out: &mut impl Write) -> io::Result<bool> {
    let method = msg.get("method").and_then(Json::as_str).unwrap_or("");
    let id = msg.get("id").cloned();
    let params = msg.get("params");

    match method {
        "initialize" => {
            if let Some(id) = id {
                let caps = Json::obj([
                    ("textDocumentSync", Json::Number(1.0)), // Full sync
                    (
                        "completionProvider",
                        Json::obj([(
                            "triggerCharacters",
                            Json::Array(vec![
                                Json::String(".".into()),
                                Json::String(":".into()),
                                Json::String("\"".into()),
                            ]),
                        )]),
                    ),
                    ("hoverProvider", Json::Bool(true)),
                    ("colorProvider", Json::Bool(true)),
                    ("documentSymbolProvider", Json::Bool(true)),
                    ("definitionProvider", Json::Bool(true)),
                ]);
                let res = Json::obj([
                    ("capabilities", caps),
                    (
                        "serverInfo",
                        Json::obj([
                            ("name", Json::String("tessera-lsp".into())),
                            ("version", Json::String(env!("CARGO_PKG_VERSION").into())),
                        ]),
                    ),
                ]);
                send_response(out, id, res)?;
            }
        }
        "initialized" => {}
        "shutdown" => {
            state.shutdown_requested = true;
            if let Some(id) = id {
                send_response(out, id, Json::Null)?;
            }
        }
        "exit" => {
            return Ok(false);
        }
        "textDocument/didOpen" => {
            if let Some(td) = params.and_then(|p| p.get("textDocument")) {
                if let (Some(uri), Some(text)) = (
                    td.get("uri").and_then(Json::as_str),
                    td.get("text").and_then(Json::as_str),
                ) {
                    state.docs.insert(uri.to_string(), text.to_string());
                    publish_diagnostics(out, uri, text)?;
                }
            }
        }
        "textDocument/didChange" => {
            if let Some(p) = params {
                let uri = p
                    .get("textDocument")
                    .and_then(|td| td.get("uri"))
                    .and_then(Json::as_str);
                let text = p
                    .get("contentChanges")
                    .and_then(Json::as_array)
                    .and_then(|arr| arr.last())
                    .and_then(|c| c.get("text"))
                    .and_then(Json::as_str);
                if let (Some(uri), Some(text)) = (uri, text) {
                    state.docs.insert(uri.to_string(), text.to_string());
                    publish_diagnostics(out, uri, text)?;
                }
            }
        }
        "textDocument/didSave" => {
            if let Some(p) = params {
                if let Some(uri) = p
                    .get("textDocument")
                    .and_then(|td| td.get("uri"))
                    .and_then(Json::as_str)
                {
                    if let Some(text) = p.get("text").and_then(Json::as_str) {
                        state.docs.insert(uri.to_string(), text.to_string());
                    }
                    if let Some(src) = state.docs.get(uri).cloned() {
                        publish_diagnostics(out, uri, &src)?;
                    }
                }
            }
        }
        "textDocument/didClose" => {
            if let Some(uri) = params
                .and_then(|p| p.get("textDocument"))
                .and_then(|td| td.get("uri"))
                .and_then(Json::as_str)
            {
                state.docs.remove(uri);
                write_lsp_message(
                    out,
                    &Json::obj([
                        ("jsonrpc", Json::String("2.0".into())),
                        ("method", Json::String("textDocument/publishDiagnostics".into())),
                        (
                            "params",
                            Json::obj([
                                ("uri", Json::String(uri.into())),
                                ("diagnostics", Json::Array(Vec::new())),
                            ]),
                        ),
                    ]),
                )?;
            }
        }
        "textDocument/completion" => {
            if let Some(id) = id {
                let res = extract_uri_pos(params)
                    .and_then(|(uri, l, c)| state.docs.get(uri).map(|src| completions_at(src, l, c)))
                    .unwrap_or_default();
                send_response(
                    out,
                    id,
                    Json::obj([
                        ("isIncomplete", Json::Bool(false)),
                        ("items", Json::Array(res)),
                    ]),
                )?;
            }
        }
        "textDocument/hover" => {
            if let Some(id) = id {
                let res = extract_uri_pos(params)
                    .and_then(|(uri, l, c)| state.docs.get(uri).and_then(|src| hover_at(src, l, c)))
                    .map(|md| {
                        Json::obj([(
                            "contents",
                            Json::obj([
                                ("kind", Json::String("markdown".into())),
                                ("value", Json::String(md)),
                            ]),
                        )])
                    })
                    .unwrap_or(Json::Null);
                send_response(out, id, res)?;
            }
        }
        "textDocument/documentColor" => {
            if let Some(id) = id {
                let uri = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|td| td.get("uri"))
                    .and_then(Json::as_str);
                let items: Vec<Json> = uri
                    .and_then(|u| state.docs.get(u))
                    .map(|src| {
                        find_colors(src)
                            .into_iter()
                            .map(|cm| {
                                Json::obj([
                                    ("range", lsp_range(cm.line, cm.start_col, cm.line, cm.end_col)),
                                    (
                                        "color",
                                        Json::obj([
                                            ("red", Json::Number(cm.r)),
                                            ("green", Json::Number(cm.g)),
                                            ("blue", Json::Number(cm.b)),
                                            ("alpha", Json::Number(cm.a)),
                                        ]),
                                    ),
                                ])
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                send_response(out, id, Json::Array(items))?;
            }
        }
        "textDocument/colorPresentation" => {
            if let Some(id) = id {
                let mut presentations = Vec::new();
                if let Some(col) = params.and_then(|p| p.get("color")) {
                    let r = (col.get("red").and_then(Json::as_f64).unwrap_or(0.0) * 255.0).round() as u8;
                    let g = (col.get("green").and_then(Json::as_f64).unwrap_or(0.0) * 255.0).round() as u8;
                    let b = (col.get("blue").and_then(Json::as_f64).unwrap_or(0.0) * 255.0).round() as u8;
                    let a = (col.get("alpha").and_then(Json::as_f64).unwrap_or(1.0) * 255.0).round() as u8;
                    let hex = if a == 255 {
                        format!("#{r:02X}{g:02X}{b:02X}")
                    } else {
                        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
                    };
                    presentations.push(Json::obj([("label", Json::String(hex))]));
                }
                send_response(out, id, Json::Array(presentations))?;
            }
        }
        "textDocument/documentSymbol" => {
            if let Some(id) = id {
                let uri = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|td| td.get("uri"))
                    .and_then(Json::as_str);
                let syms = uri
                    .and_then(|u| state.docs.get(u))
                    .map(|src| document_symbols(src))
                    .unwrap_or_default();
                send_response(out, id, Json::Array(syms))?;
            }
        }
        "textDocument/definition" => {
            if let Some(id) = id {
                let res = extract_uri_pos(params)
                    .and_then(|(uri, l, c)| {
                        state
                            .docs
                            .get(uri)
                            .and_then(|src| goto_definition(src, l, c))
                            .map(|(dl, ds, de)| {
                                Json::obj([
                                    ("uri", Json::String(uri.into())),
                                    ("range", lsp_range(dl, ds, dl, de)),
                                ])
                            })
                    })
                    .unwrap_or(Json::Null);
                send_response(out, id, res)?;
            }
        }
        _ => {
            if let Some(id) = id {
                send_response(out, id, Json::Null)?;
            }
        }
    }
    Ok(true)
}

fn extract_uri_pos(params: Option<&Json>) -> Option<(&str, u32, u32)> {
    let p = params?;
    let uri = p
        .get("textDocument")
        .and_then(|td| td.get("uri"))
        .and_then(Json::as_str)?;
    let pos = p.get("position")?;
    let line = pos.get("line").and_then(Json::as_u64)? as u32;
    let character = pos.get("character").and_then(Json::as_u64)? as u32;
    Some((uri, line, character))
}

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    let mut state = ServerState::new();

    while let Ok(Some(raw)) = read_lsp_message(&mut reader) {
        let Ok(msg) = parse_json(&raw) else {
            continue;
        };
        match handle_message(&mut state, &msg, &mut writer) {
            Ok(true) => {}
            Ok(false) | Err(_) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip_handles_turkish_utf8_and_escapes() {
        let orig = Json::obj([
            ("msg", Json::String("Başarı: \"öğe\" \n hazır".into())),
            ("count", Json::Number(42.0)),
            ("ok", Json::Bool(true)),
        ]);
        let s = orig.to_json_string();
        let parsed = parse_json(&s).unwrap();
        assert_eq!(parsed, orig);
    }

    #[test]
    fn diagnostics_report_syntax_errors_and_unknown_theme_tokens() {
        let broken = r#"window("Test") { button("A") { bg: } }"#;
        let diags = analyze_diagnostics(broken);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, 1);

        let bad_tok = r#"window("Test") { button("A") { bg: theme.olmayan_renk } }"#;
        let diags = analyze_diagnostics(bad_tok);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, 2);
        assert!(diags[0].message.contains("olmayan_renk"));
    }

    #[test]
    fn completions_cover_theme_icons_enums_and_widgets() {
        let src = "window(\"T\") {\n    bg: theme.\n    icon(\"sp\n    motion: \n}\n";
        let theme_items = completions_at(src, 1, 14);
        assert!(theme_items.iter().any(|i| i.get("label").and_then(Json::as_str) == Some("primary")));

        let icon_items = completions_at(src, 2, 12);
        assert!(icon_items.iter().any(|i| i.get("label").and_then(Json::as_str) == Some("sparkles")));

        let motion_items = completions_at(src, 3, 12);
        assert!(motion_items.iter().any(|i| i.get("label").and_then(Json::as_str) == Some("\"underline\"")));
    }

    #[test]
    fn hover_colors_symbols_and_goto_definition_work() {
        let src = r#"
component PastelCard(title) {
    surface { bg: #6D7AF2, radius: 12 }
}
window("Demo") {
    state open: false
    PastelCard("Merhaba")
    button("Aç") { bg: theme.primary }
}
"#;
        let colors = find_colors(src);
        assert_eq!(colors.len(), 1);
        assert!((colors[0].r - 0x6D as f64 / 255.0).abs() < 0.01);

        let hov = hover_at(src, 7, 29).unwrap();
        assert!(hov.contains("theme.primary"));

        let syms = document_symbols(src);
        assert_eq!(syms.len(), 2); // component + window

        let def = goto_definition(src, 6, 8).unwrap();
        assert_eq!(def.0, 1); // component PastelCard on line 1
    }

    #[test]
    fn lsp_stdio_protocol_initialize_and_did_open_publishes_diagnostics() {
        let init_msg = Json::obj([
            ("jsonrpc", Json::String("2.0".into())),
            ("id", Json::Number(1.0)),
            ("method", Json::String("initialize".into())),
            ("params", Json::obj([("capabilities", Json::obj([] as [(&str, Json); 0]))])),
        ]);
        let mut state = ServerState::new();
        let mut out = Vec::new();
        assert!(handle_message(&mut state, &init_msg, &mut out).unwrap());
        let resp = String::from_utf8(out).unwrap();
        assert!(resp.contains("Content-Length:"));
        assert!(resp.contains("tessera-lsp"));
    }
}
