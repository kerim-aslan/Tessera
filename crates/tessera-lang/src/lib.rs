//! **tessera-lang** — Zero-dependency lexer, AST, and parser for the `.tess` UI language v0.1.

pub mod ast;
pub mod lexer;
pub mod parser;

pub use ast::{Arg, BinaryOp, Document, Expr, Item, Node, Span, UnaryOp};
pub use parser::{parse, ParseError};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_spec_button_example() {
        let src = r#"
            // Tessera v0.1 spec example
            button("Kaydet") {
                padding: (16, 8)
                radius: 8
                bg: theme.primary
                anim: spring(stiffness: 280, damping: 24)

                hover { bg: theme.primary_hover }
                press { scale: 0.96 }

                shader("glow.wgsl") {
                    intensity: state.glow
                    color: theme.accent
                }
            }
        "#;

        let doc = parse(src).expect("spec button example should parse");
        assert_eq!(doc.items.len(), 1);
        let Item::Node(btn) = &doc.items[0] else {
            panic!("expected Node");
        };
        assert_eq!(btn.name, "button");
        assert_eq!(btn.args.len(), 1);
        assert_eq!(btn.args[0].value, Expr::String("Kaydet".into()));
        // 4 properties + hover + press + shader = 7 items
        assert_eq!(btn.body.len(), 7);
    }

    #[test]
    fn parses_window_state_if_each_and_events() {
        let src = r#"
            window("Pixel Engine") {
                draggable: true
                state open: false

                row {
                    text("Başlık")
                    spacer()
                    button("Menü") {
                        on_click: open = !open
                    }
                    button("Güncelle") {
                        on_click: app.update()
                    }
                }

                if(app.has_update) {
                    badge("Yeni") { bg: #E8A03A }
                } else {
                    text("Güncel")
                }

                each(app.items) {
                    row {
                        text(item.name)
                    }
                }
            }
        "#;

        let doc = parse(src).expect("full window spec should parse");
        let Item::Node(win) = &doc.items[0] else {
            panic!("expected window node");
        };
        assert_eq!(win.name, "window");
        assert!(matches!(win.body[1], Item::State { .. }));
        assert!(matches!(win.body[3], Item::If { .. }));
        assert!(matches!(win.body[4], Item::Each { .. }));
    }

    #[test]
    fn supports_same_line_comma_separated_properties() {
        let src = r#"surface { padding: (12, 8), radius: 6, bg: #1A1A1D }"#;
        let doc = parse(src).expect("comma properties should parse");
        let Item::Node(n) = &doc.items[0] else {
            panic!("expected node");
        };
        assert_eq!(n.body.len(), 3);
    }

    #[test]
    fn parses_unspaced_subtraction_and_component_and_named_each() {
        let src = r#"
            component Pill(label, color) {
                badge(label) { bg: color }
            }
            window("Calc") {
                row {
                    w: a-b
                    each(entry in app.entries) {
                        Pill(entry.title, theme.primary)
                    }
                }
            }
        "#;
        let doc = parse(src).expect("component, named each, and a-b should parse");
        assert!(matches!(&doc.items[0], Item::ComponentDef { name, params, .. } if name == "Pill" && params.len() == 2));
        let Item::Node(win) = &doc.items[1] else {
            panic!("expected window");
        };
        let Item::Node(row) = &win.body[0] else {
            panic!("expected row");
        };
        let Item::Property { name, value, .. } = &row.body[0] else {
            panic!("expected property w");
        };
        assert_eq!(name, "w");
        assert!(matches!(value, Expr::Binary { op: BinaryOp::Sub, .. }));
        assert!(matches!(&row.body[1], Item::Each { binding: Some(b), .. } if b == "entry"));
    }
}
