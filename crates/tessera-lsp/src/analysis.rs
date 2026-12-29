//! `.tess` semantic analysis, diagnostics, completions, hover, colors, outline symbols, and definitions.

use std::collections::HashSet;

use tessera_lang::{parse, Document, Expr, Item, Node, Span};

use crate::catalog::{
    enum_values_for_prop, is_known_theme_token, is_known_widget, ICONS, PROPERTIES, THEME_TOKENS,
    WIDGETS,
};
use crate::json::Json;

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub line: u32,
    pub col: u32,
    pub end_col: u32,
    pub severity: u32, // 1 = Error, 2 = Warning
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct ColorMatch {
    pub line: u32,
    pub start_col: u32,
    pub end_col: u32,
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

/// Converts a 0-based byte offset on a line into a UTF-16 code-unit column (required by LSP).
fn utf16_col(line: &str, byte_idx: usize) -> u32 {
    let clamped = byte_idx.min(line.len());
    line[..clamped].encode_utf16().count() as u32
}

/// Converts a 0-based UTF-16 character column into a byte offset on `line`.
fn byte_idx_from_utf16(line: &str, utf16_target: u32) -> usize {
    let mut u16_count = 0u32;
    for (byte_i, ch) in line.char_indices() {
        if u16_count >= utf16_target {
            return byte_i;
        }
        u16_count += ch.len_utf16() as u32;
    }
    line.len()
}

/// Converts a 1-based char column from `tessera_lang::Span` to a 0-based UTF-16 column.
fn span_to_lsp(source: &str, span: Span) -> (u32, u32) {
    let line0 = span.line.saturating_sub(1);
    let Some(line_str) = source.lines().nth(line0) else {
        return (line0 as u32, span.col.saturating_sub(1) as u32);
    };
    let char_col0 = span.col.saturating_sub(1);
    let mut u16_col = 0u32;
    for (ci, ch) in line_str.chars().enumerate() {
        if ci >= char_col0 {
            break;
        }
        u16_col += ch.len_utf16() as u32;
    }
    (line0 as u32, u16_col)
}

/// Runs `tessera_lang::parse` + lightweight semantic validation (unknown `theme.*` tokens & unknown widgets).
pub fn analyze_diagnostics(source: &str) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    match parse(source) {
        Err(err) => {
            let (line, col) = span_to_lsp(source, err.span);
            diags.push(Diagnostic {
                line,
                col,
                end_col: col + 1,
                severity: 1,
                message: err.message,
            });
        }
        Ok(doc) => {
            let mut local_components = HashSet::new();
            for item in &doc.items {
                if let Item::ComponentDef { name, .. } = item {
                    local_components.insert(name.clone());
                }
            }
            validate_items(&doc.items, source, &local_components, &mut diags);
        }
    }
    diags
}

fn validate_items(
    items: &[Item],
    source: &str,
    components: &HashSet<String>,
    diags: &mut Vec<Diagnostic>,
) {
    for item in items {
        match item {
            Item::ComponentDef { body, .. } => validate_items(body, source, components, diags),
            Item::If {
                condition,
                then_body,
                else_body,
                span,
            } => {
                validate_expr(condition, *span, source, diags);
                validate_items(then_body, source, components, diags);
                validate_items(else_body, source, components, diags);
            }
            Item::Each {
                iterable,
                body,
                span,
                ..
            } => {
                validate_expr(iterable, *span, source, diags);
                validate_items(body, source, components, diags);
            }
            Item::State { value, span, .. } | Item::Property { value, span, .. } => {
                validate_expr(value, *span, source, diags);
            }
            Item::Node(node) => {
                // Allow built-in widgets, declared `component`s, and PascalCase custom registered widgets
                let is_pascal = node
                    .name
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_uppercase());
                if !is_known_widget(&node.name) && !components.contains(&node.name) && !is_pascal {
                    let (line, col) = span_to_lsp(source, node.span);
                    diags.push(Diagnostic {
                        line,
                        col,
                        end_col: col + node.name.encode_utf16().count() as u32,
                        severity: 2,
                        message: format!(
                            "Bilinmeyen Tessera bileşeni `{}` (özel widget değilse yazımı kontrol et).",
                            node.name
                        ),
                    });
                }
                for a in &node.args {
                    validate_expr(&a.value, node.span, source, diags);
                }
                validate_items(&node.body, source, components, diags);
            }
        }
    }
}

fn validate_expr(expr: &Expr, span: Span, source: &str, diags: &mut Vec<Diagnostic>) {
    match expr {
        Expr::Path(parts) if parts.len() == 2 && parts[0] == "theme" => {
            if !is_known_theme_token(&parts[1]) {
                let (line, col) = span_to_lsp(source, span);
                diags.push(Diagnostic {
                    line,
                    col,
                    end_col: col + parts[0].len() as u32 + 1 + parts[1].len() as u32,
                    severity: 2,
                    message: format!("Bilinmeyen tema token'ı `theme.{}`.", parts[1]),
                });
            }
        }
        Expr::Tuple(v) => {
            for e in v {
                validate_expr(e, span, source, diags);
            }
        }
        Expr::Call { callee, args } => {
            validate_expr(callee, span, source, diags);
            for a in args {
                validate_expr(&a.value, span, source, diags);
            }
        }
        Expr::Unary { expr, .. } => validate_expr(expr, span, source, diags),
        Expr::Binary { left, right, .. } => {
            validate_expr(left, span, source, diags);
            validate_expr(right, span, source, diags);
        }
        Expr::Assign { target, value } => {
            validate_expr(target, span, source, diags);
            validate_expr(value, span, source, diags);
        }
        _ => {}
    }
}

/// Context-aware completions (`theme.*`, icons, enum property values, widgets, properties, local components).
pub fn completions_at(source: &str, line: u32, character: u32) -> Vec<Json> {
    let line_str = source.lines().nth(line as usize).unwrap_or("");
    let byte_pos = byte_idx_from_utf16(line_str, character);
    let prefix = &line_str[..byte_pos];

    // 1. After `theme.` -> theme tokens
    if let Some(dot_idx) = prefix.rfind("theme.") {
        let after = &prefix[dot_idx + "theme.".len()..];
        if after.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return THEME_TOKENS
                .iter()
                .map(|t| {
                    Json::obj([
                        ("label", Json::String(t.name.into())),
                        ("kind", Json::Number(16.0)), // Color
                        ("detail", Json::String(format!("theme.{} ({})", t.name, t.detail))),
                        ("documentation", Json::String(t.doc.into())),
                    ])
                })
                .collect();
        }
    }

    // 2. Inside `icon("...")`, `icon_button("...")`, or `icon: "..."` -> built-in vector icon names
    if is_in_icon_string(prefix) {
        return ICONS
            .iter()
            .map(|ic| {
                Json::obj([
                    ("label", Json::String((*ic).into())),
                    ("kind", Json::Number(20.0)), // EnumMember
                    ("detail", Json::String("Tessera SDF Vektör İkon".into())),
                ])
            })
            .collect();
    }

    // 3. After `<prop>:` -> enum values or `theme.` colors
    if let Some(prop_name) = prop_before_colon(prefix) {
        let enums = enum_values_for_prop(prop_name);
        if !enums.is_empty() {
            return enums
                .iter()
                .map(|val| {
                    Json::obj([
                        ("label", Json::String((*val).into())),
                        ("kind", Json::Number(12.0)), // Value
                        ("detail", Json::String(format!("{prop_name} değeri"))),
                    ])
                })
                .collect();
        }
        if matches!(prop_name, "bg" | "bg_end" | "color" | "border_color") {
            return THEME_TOKENS
                .iter()
                .filter(|t| t.detail == "Color")
                .map(|t| {
                    Json::obj([
                        ("label", Json::String(format!("theme.{}", t.name))),
                        ("kind", Json::Number(16.0)),
                        ("detail", Json::String("Tema rengi".into())),
                        ("documentation", Json::String(t.doc.into())),
                    ])
                })
                .collect();
        }
    }

    // 4. General context: widgets + properties + declared `component`s in current document
    let mut items = Vec::with_capacity(WIDGETS.len() + PROPERTIES.len() + 8);
    if let Ok(doc) = parse(source) {
        for it in &doc.items {
            if let Item::ComponentDef { name, params, .. } = it {
                let param_list = params.join(", ");
                items.push(Json::obj([
                    ("label", Json::String(name.clone())),
                    ("kind", Json::Number(7.0)), // Class
                    ("detail", Json::String(format!("component {name}({param_list})"))),
                ]));
            }
        }
    }
    for w in WIDGETS {
        items.push(Json::obj([
            ("label", Json::String(w.name.into())),
            ("kind", Json::Number(7.0)), // Class / Widget
            ("detail", Json::String(w.detail.into())),
            ("documentation", Json::String(w.doc.into())),
            ("insertText", Json::String(w.snippet.into())),
            ("insertTextFormat", Json::Number(2.0)), // Snippet
        ]));
    }
    for p in PROPERTIES {
        items.push(Json::obj([
            ("label", Json::String(p.name.into())),
            ("kind", Json::Number(10.0)), // Property
            ("detail", Json::String(p.detail.into())),
            ("documentation", Json::String(p.doc.into())),
            ("insertText", Json::String(p.snippet.into())),
            ("insertTextFormat", Json::Number(2.0)), // Snippet
        ]));
    }
    items
}

fn is_in_icon_string(prefix: &str) -> bool {
    let Some(q) = prefix.rfind('"') else {
        return false;
    };
    // Ensure quote is currently open (odd number of unescaped quotes)
    let quote_count = prefix.bytes().filter(|&b| b == b'"').count();
    if quote_count % 2 == 0 {
        return false;
    }
    let before = prefix[..q].trim_end();
    before.ends_with("icon(")
        || before.ends_with("icon_button(")
        || before.ends_with("icon:")
}

fn prop_before_colon(prefix: &str) -> Option<&str> {
    let colon = prefix.rfind(':')?;
    let after = &prefix[colon + 1..];
    if after.contains(',') || after.contains('{') || after.contains('}') {
        return None;
    }
    let before = prefix[..colon].trim_end();
    let start = before
        .rfind(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .map(|i| i + 1)
        .unwrap_or(0);
    let prop = &before[start..];
    if prop.is_empty() {
        None
    } else {
        Some(prop)
    }
}

/// Extracts word or `theme.xxx` identifier under `(line, character)` and returns Markdown hover info.
pub fn hover_at(source: &str, line: u32, character: u32) -> Option<String> {
    let line_str = source.lines().nth(line as usize)?;
    let byte_pos = byte_idx_from_utf16(line_str, character);

    // Expand dotted identifier around cursor (e.g. `theme.primary`)
    let bytes = line_str.as_bytes();
    let mut start = byte_pos.min(bytes.len());
    while start > 0 && is_ident_or_dot(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = byte_pos.min(bytes.len());
    while end < bytes.len() && is_ident_or_dot(bytes[end]) {
        end += 1;
    }
    let full = &line_str[start..end];
    if full.is_empty() {
        return None;
    }

    if let Some(tok) = full.strip_prefix("theme.") {
        if let Some(td) = THEME_TOKENS.iter().find(|t| t.name == tok) {
            return Some(format!(
                "**`theme.{}`** — `{}`\n\n{}",
                td.name, td.detail, td.doc
            ));
        }
    }

    // Extract single identifier around cursor
    let mut ws = byte_pos.min(bytes.len());
    while ws > 0 && is_ident_byte(bytes[ws - 1]) {
        ws -= 1;
    }
    let mut we = byte_pos.min(bytes.len());
    while we < bytes.len() && is_ident_byte(bytes[we]) {
        we += 1;
    }
    let word = &line_str[ws..we];
    if word.is_empty() {
        return None;
    }

    if let Some(w) = WIDGETS.iter().find(|w| w.name == word) {
        return Some(format!("**`{}`** — {}\n\n{}", w.name, w.detail, w.doc));
    }
    if let Some(p) = PROPERTIES.iter().find(|p| p.name == word) {
        return Some(format!(
            "**`{}`**: `{}`\n\n{}",
            p.name, p.detail, p.doc
        ));
    }
    if let Ok(doc) = parse(source) {
        for it in &doc.items {
            if let Item::ComponentDef { name, params, .. } = it {
                if name == word {
                    return Some(format!(
                        "**`component {}({})`**\n\nBu dosyada tanımlı yeniden kullanılabilir Tessera bileşeni.",
                        name,
                        params.join(", ")
                    ));
                }
            }
        }
    }
    if ICONS.contains(&word) {
        return Some(format!(
            "**`icon(\"{word}\")`**\n\nTessera yerleşik SDF vektör ikonu."
        ));
    }
    None
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_ident_or_dot(b: u8) -> bool {
    is_ident_byte(b) || b == b'.'
}

/// Finds all `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA` literals in `.tess` source for inline color pickers.
pub fn find_colors(source: &str) -> Vec<ColorMatch> {
    let mut out = Vec::new();
    for (line_idx, line) in source.lines().enumerate() {
        let bytes = line.as_bytes();
        let mut i = 0usize;
        let mut in_str = false;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
                in_str = !in_str;
                i += 1;
                continue;
            }
            if !in_str && b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                break;
            }
            if !in_str && b == b'#' {
                let start = i;
                i += 1;
                let hex_start = i;
                while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                    i += 1;
                }
                let hex = &line[hex_start..i];
                if let Some((r, g, b_c, a)) = parse_hex_rgba(hex) {
                    out.push(ColorMatch {
                        line: line_idx as u32,
                        start_col: utf16_col(line, start),
                        end_col: utf16_col(line, i),
                        r,
                        g,
                        b: b_c,
                        a,
                    });
                }
                continue;
            }
            i += 1;
        }
    }
    out
}

fn parse_hex_rgba(hex: &str) -> Option<(f64, f64, f64, f64)> {
    match hex.len() {
        3 | 4 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            let a = if hex.len() == 4 {
                u8::from_str_radix(&hex[3..4], 16).ok()? * 17
            } else {
                255
            };
            Some((r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, a as f64 / 255.0))
        }
        6 | 8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = if hex.len() == 8 {
                u8::from_str_radix(&hex[6..8], 16).ok()?
            } else {
                255
            };
            Some((r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, a as f64 / 255.0))
        }
        _ => None,
    }
}

/// Builds hierarchical LSP `DocumentSymbol` outline entries from parsed `.tess` AST.
pub fn document_symbols(source: &str) -> Vec<Json> {
    let Ok(doc) = parse(source) else {
        return Vec::new();
    };
    collect_symbols(&doc.items, source)
}

fn collect_symbols(items: &[Item], source: &str) -> Vec<Json> {
    let mut syms = Vec::new();
    for item in items {
        match item {
            Item::ComponentDef {
                name,
                params,
                body,
                span,
            } => {
                let (line, col) = span_to_lsp(source, *span);
                let range = lsp_range(line, col, line, col + name.len() as u32);
                syms.push(Json::obj([
                    ("name", Json::String(format!("component {name}({})", params.join(", ")))),
                    ("kind", Json::Number(5.0)), // Class
                    ("range", range.clone()),
                    ("selectionRange", range),
                    ("children", Json::Array(collect_symbols(body, source))),
                ]));
            }
            Item::State { name, span, .. } => {
                let (line, col) = span_to_lsp(source, *span);
                let range = lsp_range(line, col, line, col + name.len() as u32);
                syms.push(Json::obj([
                    ("name", Json::String(format!("state {name}"))),
                    ("kind", Json::Number(13.0)), // Variable
                    ("range", range.clone()),
                    ("selectionRange", range),
                ]));
            }
            Item::Node(Node {
                name,
                args,
                body,
                span,
            }) => {
                let is_structural = matches!(
                    name.as_str(),
                    "window" | "dialog" | "drawer" | "popover" | "property_grid" | "split_pane" | "tabs"
                );
                let children = collect_symbols(body, source);
                if is_structural || !children.is_empty() {
                    let (line, col) = span_to_lsp(source, *span);
                    let label = if let Some(first) = args.first() {
                        if let Expr::String(s) = &first.value {
                            format!("{name}(\"{s}\")")
                        } else {
                            name.clone()
                        }
                    } else {
                        name.clone()
                    };
                    let range = lsp_range(line, col, line, col + name.len() as u32);
                    syms.push(Json::obj([
                        ("name", Json::String(label)),
                        ("kind", Json::Number(2.0)), // Module / Container
                        ("range", range.clone()),
                        ("selectionRange", range),
                        ("children", Json::Array(children)),
                    ]));
                }
            }
            Item::If {
                then_body,
                else_body,
                ..
            } => {
                syms.extend(collect_symbols(then_body, source));
                syms.extend(collect_symbols(else_body, source));
            }
            Item::Each { body, .. } => {
                syms.extend(collect_symbols(body, source));
            }
            Item::Property { .. } => {}
        }
    }
    syms
}

/// Resolves Go-to-Definition for `component` invocations and `state` variables declared in the file.
pub fn goto_definition(source: &str, line: u32, character: u32) -> Option<(u32, u32, u32)> {
    let line_str = source.lines().nth(line as usize)?;
    let byte_pos = byte_idx_from_utf16(line_str, character);
    let bytes = line_str.as_bytes();
    let mut ws = byte_pos.min(bytes.len());
    while ws > 0 && is_ident_byte(bytes[ws - 1]) {
        ws -= 1;
    }
    let mut we = byte_pos.min(bytes.len());
    while we < bytes.len() && is_ident_byte(bytes[we]) {
        we += 1;
    }
    let word = &line_str[ws..we];
    if word.is_empty() {
        return None;
    }
    let doc: Document = parse(source).ok()?;
    find_def_in_items(&doc.items, word, source)
}

fn find_def_in_items(items: &[Item], target: &str, source: &str) -> Option<(u32, u32, u32)> {
    for item in items {
        match item {
            Item::ComponentDef { name, span, body, .. } => {
                if name == target {
                    let (l, c) = span_to_lsp(source, *span);
                    return Some((l, c, c + name.encode_utf16().count() as u32));
                }
                if let Some(found) = find_def_in_items(body, target, source) {
                    return Some(found);
                }
            }
            Item::State { name, span, .. } => {
                if name == target {
                    let (l, c) = span_to_lsp(source, *span);
                    return Some((l, c, c + name.encode_utf16().count() as u32));
                }
            }
            Item::Node(n) => {
                if let Some(found) = find_def_in_items(&n.body, target, source) {
                    return Some(found);
                }
            }
            Item::If {
                then_body,
                else_body,
                ..
            } => {
                if let Some(found) = find_def_in_items(then_body, target, source) {
                    return Some(found);
                }
                if let Some(found) = find_def_in_items(else_body, target, source) {
                    return Some(found);
                }
            }
            Item::Each { body, .. } => {
                if let Some(found) = find_def_in_items(body, target, source) {
                    return Some(found);
                }
            }
            Item::Property { .. } => {}
        }
    }
    None
}

pub fn lsp_range(start_line: u32, start_col: u32, end_line: u32, end_col: u32) -> Json {
    Json::obj([
        (
            "start",
            Json::obj([
                ("line", Json::Number(start_line as f64)),
                ("character", Json::Number(start_col as f64)),
            ]),
        ),
        (
            "end",
            Json::obj([
                ("line", Json::Number(end_line as f64)),
                ("character", Json::Number(end_col as f64)),
            ]),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsp_validates_new_default_kit_widgets_and_theme_tokens_with_zero_diagnostics() {
        let src = r#"
window("App") {
    theme: "system"
    pastel_filter: true
    density: "regular"
    bg: theme.surface_low

    menu_bar { items: app.menus }
    row {
        nav_rail(app.tab) { items: app.nav, material: "glass" }
        boxed_list("Tercihler") {
            switch_row("Pastel") { checked: true }
            action_row("Tema") { chevron: true }
        }
        button("Tamam") {
            variant: "tonal"
            tone: "primary"
            bg: theme.primary_container
            color: theme.on_primary_container
            reveal_light: false
        }
        split_button("Çalıştır") { tone: "primary" }
        accordion("Detay") { expanded: false }
        avatar("KA") { status: "online" }
        empty_state("Boş") { action_label: "Ekle" }
    }
    toast("Silindi") { open: true, action_label: "Geri Al" }
}
"#;
        let diags = analyze_diagnostics(src);
        assert!(diags.is_empty(), "Unexpected diagnostics: {diags:?}");

        let token_completions = completions_at("    bg: theme.pri", 0, 17);
        assert!(!token_completions.is_empty());
        assert!(!enum_values_for_prop("material").is_empty());
        assert!(!enum_values_for_prop("density").is_empty());
        assert!(!enum_values_for_prop("elevation").is_empty());
    }
}
