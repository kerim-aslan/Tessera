//! **tessera-ui** — Generational Arena `UiTree`, open `CustomWidget` registry,
//! fine-grained signal graph, lexical scopes, component expansion, and live `.tess` hot-reload.

pub mod anim_state;
pub mod icons;
pub mod loader;
pub mod runtime;
pub mod tree;
pub mod value;
pub mod widget;
pub mod widgets_editor;
pub mod widgets_ext;
pub mod widgets_studio;

pub use icons::draw_named_icon;
pub use runtime::{HitRegionSnapshot, TessRuntime};
pub use tree::{
    AlignKind, AnchorKind, CommandItem, CrumbItem, LayerItem, LayoutStyle, LogEntry, MenuItem,
    NodeId, ScopeId, SelectOption, TabItem, TableColumn, TableRow, TimelineTrack, ToolItem,
    TreeItem, UiNode, UiTree, VisualStyle, WidgetKind,
};
pub use value::{parse_hex_color, ActionEvent, Bindings, UiValue};
pub use widget::{CustomWidget, WidgetRegistry};

#[cfg(test)]
mod tests {
    use super::*;
    use tessera_core::{
        Color, CursorIcon, HitTestRegion, ImeEvent, Key, KeyState, Modifiers, MouseButton, Point,
        PointerEvent, Rect, Size,
    };
    use tessera_render::Painter;

    #[test]
    fn automatic_draggable_and_interactive_override() {
        let src = r#"
            window("Test") {
                row {
                    h: 40
                    draggable: true
                    text("Title")
                    spacer()
                    button("Save") {
                        w: 80, h: 28
                        on_click: app.save()
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let bindings = Bindings::new();
        rt.update(0.016, Size::new(800.0, 600.0), &bindings);

        let snap = rt.hit_snapshot().read().unwrap().clone();
        assert_eq!(
            snap.classify(Point::new(300.0, 20.0), Size::new(800.0, 600.0), false),
            HitTestRegion::Caption
        );
        assert_eq!(
            snap.classify(Point::new(760.0, 20.0), Size::new(800.0, 600.0), false),
            HitTestRegion::Client
        );
    }

    #[test]
    fn local_state_toggle_on_click() {
        let src = r#"
            window("StateTest") {
                state open: false
                button("Toggle") {
                    w: 100, h: 32
                    on_click: open = !open
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let bindings = Bindings::new();
        rt.update(0.016, Size::new(400.0, 300.0), &bindings);
        assert_eq!(rt.local_state("open"), Some(&UiValue::Bool(false)));

        let p = Point::new(50.0, 16.0);
        rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: p,
            },
            &bindings,
        );
        rt.on_pointer(
            PointerEvent::Released {
                button: MouseButton::Left,
                position: p,
            },
            &bindings,
        );
        assert_eq!(rt.local_state("open"), Some(&UiValue::Bool(true)));
    }

    #[test]
    fn retained_input_cursor_editing_and_ime() {
        let src = r#"
            window("InputTest") {
                input(app.name) {
                    w: 200, h: 34
                    on_change: app.set_name(value)
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut bindings = Bindings::new();
        bindings.set_str("app.name", "ab");
        rt.update(0.016, Size::new(400.0, 200.0), &bindings);

        // Focus near end of input
        rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: Point::new(150.0, 16.0),
            },
            &bindings,
        );
        // Move left once and insert 'X' -> "aXb"
        rt.on_key(Key::ArrowLeft, KeyState::Pressed, &bindings);
        let (consumed, actions) =
            rt.on_key(Key::Character("X".into()), KeyState::Pressed, &bindings);
        assert!(consumed);
        assert_eq!(actions[0].arg_str(0), Some("aXb"));

        // Home + Delete removes 'a' -> "Xb"
        rt.on_key(Key::Home, KeyState::Pressed, &bindings);
        let (_, actions) = rt.on_key(Key::Delete, KeyState::Pressed, &bindings);
        assert_eq!(actions[0].arg_str(0), Some("Xb"));

        // Ctrl+A + IME commit replaces all -> "ğü"
        rt.on_modifiers(Modifiers {
            ctrl: true,
            ..Default::default()
        });
        rt.on_key(Key::Character("a".into()), KeyState::Pressed, &bindings);
        rt.on_modifiers(Modifiers::default());
        let (ime_ok, actions) = rt.on_ime(ImeEvent::Commit("ğü".into()), &bindings);
        assert!(ime_ok);
        assert_eq!(actions[0].arg_str(0), Some("ğü"));
    }

    #[test]
    fn parse_hex_color_safe_on_utf8() {
        assert!(parse_hex_color("9×").is_none());
        assert!(parse_hex_color("32×32").is_none());
        assert!(parse_hex_color("#B4BEFE").is_some());
    }

    #[test]
    fn keyed_each_recycles_slots_without_memory_leak() {
        let src = r#"
            window("Test") {
                col {
                    each(app.toasts) {
                        row { text(item.text) { size: 12 } }
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut bindings = Bindings::new();
        bindings.set_list("app.toasts", Vec::new());
        rt.update(0.016, Size::new(800.0, 600.0), &bindings);
        let root_before = rt.tree.root;

        let make = |id: u64, msg: &str| {
            let mut m = std::collections::HashMap::new();
            m.insert("id".into(), UiValue::Number(id as f64));
            m.insert("text".into(), UiValue::String(msg.into()));
            m
        };

        // Add & expire 50 items one by one -> arena capacity must stay bounded (free-list reuse!)
        for i in 1..=50u64 {
            bindings.set_list("app.toasts", vec![make(i, &format!("Msg {i}"))]);
            rt.update(0.016, Size::new(800.0, 600.0), &bindings);
        }
        bindings.set_list("app.toasts", Vec::new());
        rt.update(0.016, Size::new(800.0, 600.0), &bindings);

        assert_eq!(rt.tree.root, root_before);
        assert!(
            rt.tree.slot_capacity() < 16,
            "Arena leaked slots: capacity was {}",
            rt.tree.slot_capacity()
        );
    }

    #[test]
    fn fine_grained_sync_only_touches_subscribed_nodes() {
        let src = r#"
            window("FineGrained") {
                col {
                    text(app.fps) { w: 100 }
                    text(app.title) { w: 100 }
                    text("Static 1")
                    text("Static 2")
                    text("Static 3")
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut bindings = Bindings::new();
        bindings.set_str("app.fps", "60");
        bindings.set_str("app.title", "Hello");
        rt.update(0.016, Size::new(400.0, 300.0), &bindings);

        // Mutate ONLY `app.fps` -> ONLY 1 node should be synced!
        bindings.set_str("app.fps", "120");
        rt.update(0.016, Size::new(400.0, 300.0), &bindings);
        assert_eq!(rt.last_synced_nodes(), 1);

        // Idle frame -> 0 nodes synced!
        rt.update(0.016, Size::new(400.0, 300.0), &bindings);
        assert_eq!(rt.last_synced_nodes(), 0);
    }

    #[test]
    fn theme_switch_preserves_explicit_static_colors() {
        let src = r#"
            window("ThemeTest") {
                button("Custom") {
                    id: "custom_btn"
                    w: 100, h: 32
                    bg: #FF0000
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut bindings = Bindings::new();
        rt.update(0.016, Size::new(400.0, 300.0), &bindings);

        bindings.apply_pastel_light();
        rt.update(0.016, Size::new(400.0, 300.0), &bindings);

        let btn_id = rt.tree.by_id("custom_btn").unwrap();
        let btn = rt.tree.get(btn_id).unwrap();
        assert_eq!(btn.style.bg, Color::hex(0xFF0000));
    }

    #[test]
    fn modal_blocks_click_through_to_underlying_buttons() {
        let src = r#"
            window("ModalTest") {
                stack {
                    button("Behind") {
                        anchor: top_left
                        w: 200, h: 200
                        on_click: app.behind_clicked()
                    }
                    if(app.modal) {
                        stack {
                            anchor: fill
                            modal: true
                            bg: #00000088
                        }
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut bindings = Bindings::new();
        bindings.set_bool("app.modal", true);
        rt.update(0.016, Size::new(400.0, 300.0), &bindings);

        let p = Point::new(50.0, 50.0);
        let (consumed, actions1) = rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: p,
            },
            &bindings,
        );
        let (_, actions2) = rt.on_pointer(
            PointerEvent::Released {
                button: MouseButton::Left,
                position: p,
            },
            &bindings,
        );
        assert!(consumed);
        assert!(actions1.is_empty());
        assert!(actions2.is_empty());
    }

    #[test]
    fn reusable_component_with_isolated_local_state() {
        let src = r#"
            component ToggleChip(title) {
                button(title) {
                    state on: false
                    w: 80, h: 30
                    active: on
                    on_click: on = !on
                }
            }
            window("CompTest") {
                row {
                    ToggleChip("A") { id: "chip_a" }
                    ToggleChip("B") { id: "chip_b" }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let bindings = Bindings::new();
        rt.update(0.016, Size::new(300.0, 100.0), &bindings);

        // Click chip A only -> chip A becomes active, chip B stays inactive!
        let p_a = Point::new(20.0, 15.0);
        rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: p_a,
            },
            &bindings,
        );
        rt.on_pointer(
            PointerEvent::Released {
                button: MouseButton::Left,
                position: p_a,
            },
            &bindings,
        );
        rt.update(0.016, Size::new(300.0, 100.0), &bindings);

        let a = rt.tree.get(rt.tree.by_id("chip_a").unwrap()).unwrap();
        let b = rt.tree.get(rt.tree.by_id("chip_b").unwrap()).unwrap();
        assert!(a.style.active);
        assert!(!b.style.active);
    }

    #[test]
    fn open_custom_widget_registry_works_from_tess() {
        struct Meter {
            level: f32,
        }
        impl CustomWidget for Meter {
            fn set_primary_arg(&mut self, value: &UiValue) {
                self.level = value.as_f32().unwrap_or(0.0);
            }
            fn paint(&self, _rect: Rect, _painter: &mut Painter<'_>) {}
            fn is_interactive(&self) -> bool {
                true
            }
            fn cursor_icon(&self) -> CursorIcon {
                CursorIcon::Pointer
            }
        }

        let mut reg = WidgetRegistry::new();
        reg.register("meter", || Meter { level: 0.0 });
        let src = r#"
            window("Custom") {
                meter(0.75) { id: "m1", w: 120, h: 24 }
            }
        "#;
        let mut rt = TessRuntime::from_source_with_registry(src, reg).unwrap();
        let bindings = Bindings::new();
        rt.update(0.016, Size::new(300.0, 200.0), &bindings);

        let mid = rt.tree.by_id("m1").unwrap();
        assert!(matches!(
            rt.tree.get(mid).unwrap().widget,
            WidgetKind::Custom { ref name, .. } if name == "meter"
        ));
    }

    #[test]
    fn sparse_visual_anim_skips_static_nodes() {
        let src = r#"
            window("Sparse") {
                col {
                    text("Static")
                    spacer()
                    divider()
                    button("Click") { w: 80, h: 30 }
                }
            }
        "#;
        let rt = TessRuntime::from_source(src).unwrap();
        let mut static_without_anim = 0;
        let mut interactive_with_anim = 0;
        for id in rt.tree.live_ids() {
            let n = rt.tree.get(id).unwrap();
            match n.widget {
                WidgetKind::Text { .. } | WidgetKind::Spacer | WidgetKind::Divider => {
                    assert!(n.visual_anim.is_none());
                    static_without_anim += 1;
                }
                WidgetKind::Button { .. } => {
                    assert!(n.visual_anim.is_some());
                    interactive_with_anim += 1;
                }
                _ => {}
            }
        }
        assert_eq!(static_without_anim, 3);
        assert_eq!(interactive_with_anim, 1);
    }

    #[test]
    fn keyboard_tab_space_enter_slider_arrows_and_escape() {
        let src = r#"
            window("KbdTest") {
                col {
                    button("Run") {
                        w: 100, h: 32
                        on_click: app.run()
                    }
                    toggle(app.flag) {
                        w: 160, h: 28
                        on_change: app.set_flag(value)
                    }
                    slider(app.val) {
                        w: 200, h: 40
                        min: 0, max: 100, step: 5
                        on_change: app.set_val(value)
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut bindings = Bindings::new();
        bindings.set_bool("app.flag", false);
        bindings.set_num("app.val", 50.0);
        rt.update(0.016, Size::new(400.0, 300.0), &bindings);

        // Tab -> focuses button, Enter triggers app.run()
        rt.on_key(Key::Tab, KeyState::Pressed, &bindings);
        let (consumed, actions) = rt.on_key(Key::Enter, KeyState::Pressed, &bindings);
        assert!(consumed);
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].name, "app.run");

        // Tab -> focuses toggle, Space toggles true
        rt.on_key(Key::Tab, KeyState::Pressed, &bindings);
        let (consumed, actions) = rt.on_key(Key::Space, KeyState::Pressed, &bindings);
        assert!(consumed);
        assert_eq!(actions[0].name, "app.set_flag");
        assert_eq!(actions[0].arg_bool(0), Some(true));

        // Tab -> focuses slider, ArrowRight increments by step (50 -> 55)
        rt.on_key(Key::Tab, KeyState::Pressed, &bindings);
        let (consumed, actions) = rt.on_key(Key::ArrowRight, KeyState::Pressed, &bindings);
        assert!(consumed);
        assert_eq!(actions[0].name, "app.set_val");
        assert_eq!(actions[0].arg_f32(0), Some(55.0));

        // Escape clears focus
        let (consumed, _) = rt.on_key(Key::Escape, KeyState::Pressed, &bindings);
        assert!(consumed);
    }

    #[test]
    fn stage2_select_search_and_keyboard_selection() {
        let src = r#"
            window("SelectTest") {
                select(app.lang) {
                    w: 220, h: 36
                    searchable: true
                    options: app.langs
                    on_change: app.set_lang(value)
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut bindings = Bindings::new();
        let make = |label: &str, value: &str| {
            let mut m = std::collections::HashMap::new();
            m.insert("label".into(), UiValue::String(label.into()));
            m.insert("value".into(), UiValue::String(value.into()));
            m
        };
        bindings.set_str("app.lang", "rust");
        bindings.set_list(
            "app.langs",
            vec![make("Rust", "rust"), make("TypeScript", "ts"), make("WGSL", "wgsl")],
        );
        rt.update(0.016, Size::new(500.0, 400.0), &bindings);

        // Click trigger to open dropdown
        rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: Point::new(80.0, 18.0),
            },
            &bindings,
        );
        // Type "wg" to filter to WGSL and press Enter
        rt.on_key(Key::Character("w".into()), KeyState::Pressed, &bindings);
        rt.on_key(Key::Character("g".into()), KeyState::Pressed, &bindings);
        let (consumed, actions) = rt.on_key(Key::Enter, KeyState::Pressed, &bindings);
        assert!(consumed);
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].name, "app.set_lang");
        assert_eq!(actions[0].arg_str(0), Some("wgsl"));
    }

    #[test]
    fn stage2_stepper_buttons_and_keyboard_editing() {
        let src = r#"
            window("StepperTest") {
                stepper(app.cols) {
                    w: 140, h: 34
                    min: 1, max: 12, step: 1
                    on_change: app.set_cols(value)
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut bindings = Bindings::new();
        bindings.set_num("app.cols", 4.0);
        rt.update(0.016, Size::new(300.0, 120.0), &bindings);

        // Click '+' on right edge -> 5
        let (_, actions) = rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: Point::new(125.0, 17.0),
            },
            &bindings,
        );
        assert_eq!(actions[0].arg_f32(0), Some(5.0));

        // Direct keyboard typing "9" + Enter -> 9
        rt.on_key(Key::Character("9".into()), KeyState::Pressed, &bindings);
        let (_, actions) = rt.on_key(Key::Enter, KeyState::Pressed, &bindings);
        assert_eq!(actions[0].arg_f32(0), Some(9.0));
    }

    #[test]
    fn stage2_textarea_multiline_editing_and_chip_callout_dismiss() {
        let src = r#"
            window("Stage2Test") {
                col {
                    textarea(app.notes) {
                        w: 300, h: 90
                        on_change: app.set_notes(value)
                    }
                    chip("Tag") {
                        w: 80, h: 26
                        removable: true
                        on_close: app.remove_tag()
                    }
                    callout("Note") {
                        w: 300, h: 60
                        dismissible: true
                        on_close: app.dismiss_callout()
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut bindings = Bindings::new();
        bindings.set_str("app.notes", "Hi");
        rt.update(0.016, Size::new(400.0, 300.0), &bindings);

        // Click textarea, press Enter, type '!'
        rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: Point::new(200.0, 16.0),
            },
            &bindings,
        );
        let (_, a1) = rt.on_key(Key::Enter, KeyState::Pressed, &bindings);
        assert_eq!(a1[0].arg_str(0), Some("Hi\n"));
        let (_, a2) = rt.on_key(Key::Character("!".into()), KeyState::Pressed, &bindings);
        assert_eq!(a2[0].arg_str(0), Some("Hi\n!"));

        // Click chip close button on right edge (y=90..116, x=68)
        let (_, a3) = rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: Point::new(70.0, 102.0),
            },
            &bindings,
        );
        assert_eq!(a3[0].name, "app.remove_tag");

        // Click callout dismiss button on top-right (y=116..176, x=280)
        let (_, a4) = rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: Point::new(280.0, 134.0),
            },
            &bindings,
        );
        assert_eq!(a4[0].name, "app.dismiss_callout");
    }

    #[test]
    fn stage3_split_pane_tree_table_tabs_and_command_palette() {
        let src = r#"
            window("EditorTest") {
                stack {
                    split_pane {
                        id: "sp"
                        direction: "horizontal"
                        ratio: 0.3
                        on_change: app.set_ratio(value)
                        tree_view(app.sel_node) {
                            items: app.tree
                            on_select: app.sel_tree(value)
                            on_toggle: app.tog_tree(value)
                        }
                        col {
                            tabs(app.tab) {
                                items: app.tabs
                                addable: true
                                on_change: app.sel_tab(value)
                                on_close: app.close_tab(value)
                                on_add: app.add_tab()
                            }
                            table {
                                columns: app.cols
                                rows: app.rows
                                multi_select: true
                                on_sort: app.sort(value)
                                on_select: app.sel_row(value)
                            }
                        }
                    }
                    command_palette {
                        open: app.cmd_open
                        items: app.cmds
                        on_select: app.run_cmd(value)
                        on_close: app.close_cmd()
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        b.set_str("app.sel_node", "src");
        b.set_str("app.tab", "main");
        b.set_bool("app.cmd_open", false);

        let mut dir = std::collections::HashMap::new();
        dir.insert("id".into(), UiValue::String("src".into()));
        dir.insert("label".into(), UiValue::String("src".into()));
        dir.insert("depth".into(), UiValue::Number(0.0));
        dir.insert("is_dir".into(), UiValue::Bool(true));
        dir.insert("expanded".into(), UiValue::Bool(true));
        b.set_list("app.tree", vec![dir]);

        let mut tab1 = std::collections::HashMap::new();
        tab1.insert("id".into(), UiValue::String("main".into()));
        tab1.insert("label".into(), UiValue::String("main.rs".into()));
        tab1.insert("closable".into(), UiValue::Bool(true));
        b.set_list("app.tabs", vec![tab1]);

        let mut col1 = std::collections::HashMap::new();
        col1.insert("key".into(), UiValue::String("name".into()));
        col1.insert("label".into(), UiValue::String("Dosya".into()));
        b.set_list("app.cols", vec![col1]);

        let mut row1 = std::collections::HashMap::new();
        row1.insert("id".into(), UiValue::String("r1".into()));
        row1.insert("name".into(), UiValue::String("runtime.rs".into()));
        b.set_list("app.rows", vec![row1]);

        let mut cmd1 = std::collections::HashMap::new();
        cmd1.insert("id".into(), UiValue::String("fmt".into()));
        cmd1.insert("label".into(), UiValue::String("Format Document".into()));
        b.set_list("app.cmds", vec![cmd1]);

        rt.update(0.016, Size::new(1000.0, 600.0), &b);

        // 1. Click tree folder chevron -> on_toggle("src")
        let (_, acts) = rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: Point::new(16.0, 18.0),
            },
            &b,
        );
        assert_eq!(acts[0].name, "app.tog_tree");
        assert_eq!(acts[0].arg_str(0), Some("src"));

        // 2. Drag splitter handle (~x=298) to x=400 -> ratio updates near 0.4
        rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: Point::new(300.0, 200.0),
            },
            &b,
        );
        let (_, acts) = rt.on_pointer(PointerEvent::Moved(Point::new(400.0, 200.0)), &b);
        assert_eq!(acts[0].name, "app.set_ratio");
        assert!(acts[0].arg_f32(0).unwrap() > 0.35);
        rt.on_pointer(
            PointerEvent::Released {
                button: MouseButton::Left,
                position: Point::new(400.0, 200.0),
            },
            &b,
        );

        // 3. Open command palette, type "form", press Enter -> app.run_cmd("fmt") + app.close_cmd()
        b.set_bool("app.cmd_open", true);
        rt.update(0.016, Size::new(1000.0, 600.0), &b);
        rt.on_key(Key::Character("f".into()), KeyState::Pressed, &b);
        rt.on_key(Key::Character("o".into()), KeyState::Pressed, &b);
        let (consumed, acts) = rt.on_key(Key::Enter, KeyState::Pressed, &b);
        assert!(consumed);
        assert_eq!(acts[0].name, "app.run_cmd");
        assert_eq!(acts[0].arg_str(0), Some("fmt"));
        assert_eq!(acts[1].name, "app.close_cmd");
    }

    #[test]
    fn stage4_studio_color_picker_scrub_vec3_layers_timeline_toolbar_console() {
        let src = r#"
            window("StudioTest") {
                row {
                    toolbar(app.tool) {
                        w: 46, h: 300
                        items: app.tools
                        on_select: app.set_tool(value)
                    }
                    col {
                        w: 280
                        color_picker(app.col) {
                            h: 228
                            on_change: app.set_col(value)
                        }
                        scrub(app.sz) {
                            min: 1, max: 100, step: 1
                            on_change: app.set_sz(value)
                        }
                        vec3(app.pos) {
                            step: 1
                            on_change: app.set_pos(value)
                        }
                    }
                    col {
                        grow: 1
                        timeline(app.frame) {
                            h: 140, duration: 100
                            on_change: app.set_frame(value)
                            on_toggle: app.toggle_play()
                        }
                        console {
                            items: app.logs
                            filter: "all"
                            on_change: app.set_filter(value)
                            on_close: app.clear_logs()
                        }
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        b.set_str("app.tool", "move");
        b.set_color("app.col", Color::hex(0x6D7AF2));
        b.set_num("app.sz", 20.0);
        b.set(
            "app.pos",
            UiValue::Tuple(vec![
                UiValue::Number(1.0),
                UiValue::Number(2.0),
                UiValue::Number(3.0),
            ]),
        );
        b.set_num("app.frame", 10.0);

        let mut t1 = std::collections::HashMap::new();
        t1.insert("id".into(), UiValue::String("move".into()));
        t1.insert("icon".into(), UiValue::String("move".into()));
        let mut t2 = std::collections::HashMap::new();
        t2.insert("id".into(), UiValue::String("pencil".into()));
        t2.insert("icon".into(), UiValue::String("pencil".into()));
        b.set_list("app.tools", vec![t1, t2]);
        b.set_list("app.logs", Vec::new());

        rt.update(0.016, Size::new(960.0, 480.0), &b);

        // 1. Click second tool in toolbar (y ~ 48) -> "pencil"
        let (_, acts) = rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: Point::new(23.0, 52.0),
            },
            &b,
        );
        assert_eq!(acts[0].name, "app.set_tool");
        assert_eq!(acts[0].arg_str(0), Some("pencil"));

        // 2. Drag scrub control horizontally (x=100 -> 140) -> increases value above 20
        rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: Point::new(100.0, 240.0),
            },
            &b,
        );
        let (_, acts) = rt.on_pointer(PointerEvent::Moved(Point::new(140.0, 240.0)), &b);
        assert_eq!(acts[0].name, "app.set_sz");
        assert!(acts[0].arg_f32(0).unwrap() > 25.0);
        rt.on_pointer(
            PointerEvent::Released {
                button: MouseButton::Left,
                position: Point::new(140.0, 240.0),
            },
            &b,
        );

        // 3. Click timeline play button -> app.toggle_play
        let (_, acts) = rt.on_pointer(
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position: Point::new(348.0, 18.0),
            },
            &b,
        );
        assert_eq!(acts[0].name, "app.toggle_play");
    }

    #[test]
    fn idle_complex_tree_settles_to_zero_work_and_zero_redraws() {
        let src = r#"
            window("PerfTest") {
                col {
                    breadcrumb { items: app.crumbs }
                    split_pane {
                        direction: "horizontal"
                        ratio: 0.3
                        tree_view(app.sel) { items: app.tree }
                        code_view(app.code) { language: "rust" }
                    }
                    callout("Ready") { variant: "ok", description: "Settled" }
                    kbd("Ctrl+K")
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        b.set_str("app.sel", "a");
        b.set_str("app.code", "fn main() {}");
        b.set_list("app.crumbs", Vec::new());
        b.set_list("app.tree", Vec::new());

        // Step until all initial springs settle
        for _ in 0..90 {
            rt.update(0.016, Size::new(1000.0, 700.0), &b);
        }

        // Next idle frame must do zero node syncs and request no continuous redraw!
        let still_animating = rt.update(0.016, Size::new(1000.0, 700.0), &b);
        assert!(!still_animating, "Idle complex UI should settle to 0% redraws");
        assert_eq!(rt.last_synced_nodes(), 0);
    }

    #[test]
    fn checkbox_defaults_to_draw_and_input_clear_hover_sets_pointer_cursor() {
        let src = r#"
            window("UxTest") {
                col {
                    checkbox(app.chk) { id: "cb", label: "Varsayılan" }
                    input(app.txt) { id: "inp", w: 240, h: 38, clearable: true }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        b.set_bool("app.chk", true);
        b.set_str("app.txt", "Merhaba");
        rt.update(0.016, Size::new(400.0, 200.0), &b);

        let cb_id = rt.tree.by_id("cb").unwrap();
        assert_eq!(rt.tree.get(cb_id).unwrap().style.motion, "draw");

        // Hover middle of input -> Text cursor
        rt.on_pointer(PointerEvent::Moved(Point::new(80.0, 44.0)), &b);
        rt.update(0.016, Size::new(400.0, 200.0), &b);
        assert_eq!(rt.cursor_icon(), tessera_core::CursorIcon::Text);

        // Hover clear 'x' button near right edge -> Pointer cursor
        rt.on_pointer(PointerEvent::Moved(Point::new(224.0, 44.0)), &b);
        rt.update(0.016, Size::new(400.0, 200.0), &b);
        assert_eq!(rt.cursor_icon(), tessera_core::CursorIcon::Pointer);
    }

    #[test]
    fn timeline_keyframe_kinds_toolbar_spring_and_accordion_auto_resize() {
        let src = r#"
            window("PolishTest") {
                col {
                    id: "parent_card"
                    col {
                        id: "acc"
                        smooth_h: true
                        expanded: app.open
                        padding: (12, 10)
                        text("Otomatik ölçülen akordeon metni") { wrap: true }
                    }
                    timeline(app.f) {
                        id: "tl"
                        h: 120
                        tracks: app.tracks
                    }
                    toolbar(app.tool) {
                        id: "tb"
                        w: 46, h: 120
                        items: app.tools
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        b.set_bool("app.open", false);
        b.set_num("app.f", 0.0);
        b.set_str("app.tool", "a");

        let mut trk = std::collections::HashMap::new();
        trk.insert("name".into(), UiValue::String("Anim".into()));
        trk.insert(
            "keyframes".into(),
            UiValue::String("0:circle, 20:diamond, 40:square, 60:triangle".into()),
        );
        b.set_list("app.tracks", vec![trk]);

        let mut t1 = std::collections::HashMap::new();
        t1.insert("id".into(), UiValue::String("a".into()));
        t1.insert("icon".into(), UiValue::String("move".into()));
        let mut t2 = std::collections::HashMap::new();
        t2.insert("id".into(), UiValue::String("b".into()));
        t2.insert("icon".into(), UiValue::String("pencil".into()));
        b.set_list("app.tools", vec![t1, t2]);

        for _ in 0..10 {
            rt.update(0.016, Size::new(500.0, 400.0), &b);
        }

        // Verify typed keyframes parsed correctly
        let tl_id = rt.tree.by_id("tl").unwrap();
        if let WidgetKind::Timeline { tracks, .. } = &rt.tree.get(tl_id).unwrap().widget {
            assert_eq!(tracks[0].keyframes.len(), 4);
            assert_eq!(tracks[0].keyframes[0].kind, crate::tree::KeyframeKind::Circle);
            assert_eq!(tracks[0].keyframes[1].kind, crate::tree::KeyframeKind::Diamond);
            assert_eq!(tracks[0].keyframes[2].kind, crate::tree::KeyframeKind::Square);
            assert_eq!(tracks[0].keyframes[3].kind, crate::tree::KeyframeKind::Triangle);
        } else {
            panic!("expected timeline");
        }

        // Verify closed accordion height is ~0, then expands smoothly when app.open = true
        let acc_id = rt.tree.by_id("acc").unwrap();
        let closed_h = rt.tree.get(acc_id).unwrap().rect.height;
        assert!(closed_h < 2.0, "closed accordion should be ~0, got {closed_h}");

        b.set_bool("app.open", true);
        for _ in 0..60 {
            rt.update(0.016, Size::new(500.0, 400.0), &b);
        }
        let open_h = rt.tree.get(acc_id).unwrap().rect.height;
        assert!(open_h > 25.0, "expanded accordion should auto-measure >25px, got {open_h}");

        // Verify toolbar sliding spring glides when switching active tool
        b.set_str("app.tool", "b");
        let moving = rt.update(0.016, Size::new(500.0, 400.0), &b);
        assert!(moving, "toolbar switching active tool should animate spring indicator");
    }

    #[test]
    fn layer_list_swap_animates_with_springs_and_settles() {
        let src = r#"
            window("LayerAnimTest") {
                layer_list(app.sel) {
                    id: "layers"
                    w: 280, h: 200
                    items: app.layers
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        let mk = |id: &str, name: &str| {
            let mut m = std::collections::HashMap::new();
            m.insert("id".into(), UiValue::String(id.into()));
            m.insert("name".into(), UiValue::String(name.into()));
            m
        };
        b.set_str("app.sel", "l1");
        b.set_list("app.layers", vec![mk("l1", "Katman 1"), mk("l2", "Katman 2")]);
        for _ in 0..10 {
            rt.update(0.016, Size::new(320.0, 240.0), &b);
        }
        assert!(!rt.update(0.016, Size::new(320.0, 240.0), &b));

        // Swap layer order -> spring animation must start immediately
        b.set_list("app.layers", vec![mk("l2", "Katman 2"), mk("l1", "Katman 1")]);
        let moving = rt.update(0.016, Size::new(320.0, 240.0), &b);
        assert!(moving, "swapping layers should trigger spring reorder animation");

        // Settle cleanly back to 0 idle redraws
        for _ in 0..90 {
            rt.update(0.016, Size::new(320.0, 240.0), &b);
        }
        assert!(!rt.update(0.016, Size::new(320.0, 240.0), &b));
    }

    #[test]
    fn toolbar_separator_cross_t_is_zero_when_parked_and_peaks_mid_crossing() {
        use crate::widgets_studio::toolbar_separator_cross_t;
        // Picker parked above separator (y=158..192), separator center at 200.5
        assert_eq!(toolbar_separator_cross_t(158.0, 192.0, 200.5), 0.0);
        // Rect parked below separator (y=205..239), separator center at 200.5
        assert_eq!(toolbar_separator_cross_t(205.0, 239.0, 200.5), 0.0);
        // Indicator gliding right across the separator -> peaks near 1.0!
        let mid = toolbar_separator_cross_t(182.0, 220.0, 200.5);
        assert!(mid > 0.95, "expected peak crossing factor near 1.0, got {mid}");
    }
}
