//! **tessera-ui** — Generational Arena `UiTree`, open `CustomWidget` registry,
//! fine-grained signal graph, lexical scopes, component expansion, and live `.tess` hot-reload.

#[cfg(feature = "accesskit")]
pub mod accessibility;
pub mod anim_state;
pub mod dnd;
pub mod dock;
pub mod icons;
pub mod loader;
pub mod runtime;
pub mod text_edit;
pub mod tree;
pub mod value;
pub mod virtual_scroll;
pub mod widget;
pub mod widgets_data;
pub mod widgets_editor;
pub mod widgets_ext;
pub mod widgets_form;
pub mod widgets_kit;
pub mod widgets_overlay;
pub mod widgets_studio;

#[cfg(feature = "accesskit")]
pub use accessibility::{from_a11y_id, to_a11y_id, A11yBridge};
pub use dnd::{DragDropState, DragPayload, MarqueeSelection};
pub use dock::{
    close_tab, dock_drag_tab, dock_drag_tab_with_tear_off, dock_tab_hit_test, draw_dock_space,
    draw_dock_space_animated, hit_test_dock_drop_zone, layout_dock_tree, move_tab_to_zone,
    preview_rect_for_zone, reattach_tab, select_tab, set_split_ratio, DockAnimState,
    DockDirection, DockDividerRect, DockDragEvent, DockDragOutcome, DockDropZone, DockLayout,
    DockLeafRect, DockNode, DockSpaceState, DockTab, DockTabHit,
};
pub use widgets_data::{
    curve_editor_add_point, curve_editor_apply_tangent_mode, curve_editor_delete_selected,
    curve_editor_hit_test, curve_to_screen, draw_curve_editor, screen_to_curve,
    CurveEditorDragHelper, CurveHit,
};
pub use widgets_kit::{
    draw_accordion_frame_animated, draw_button, draw_button_animated, draw_menu_bar_popup,
    draw_scrollbar, draw_segmented, draw_segmented_animated, menu_bar_on_click, menu_bar_on_key,
    menu_bar_on_pointer_move, segmented_hit_test, AccordionAnimState, ButtonAnimState,
    ButtonVariant, MenuBarMenu, NativeMenuBarState, ScrollAreaState, SegmentedAnimState,
};
pub use widgets_overlay::{draw_tooltip_badge, TooltipItem, TooltipManager};
pub use widgets_studio::{
    draw_scrub_editable, draw_text_input, draw_timeline_interactive, draw_vec_input_editable,
    draw_vertical_icon_tabs, draw_vertical_icon_tabs_animated, timeline_hit_test_interactive,
    timeline_layout, vertical_icon_tabs_hit_test, NumericEditState, TextInputState, TimelineDrag,
    TimelineHit, TimelineLayout, TimelineViewState, VerticalIconTab, VerticalTabsAnimState,
};
pub use icons::draw_named_icon;
pub use runtime::{HitRegionSnapshot, TessRuntime};
pub use text_edit::TextEditState;
pub use tree::{
    AlertDialogState, AlignKind, AnchorKind, ColorWheelState, CommandItem, CrumbItem,
    CurveChannel, CurveEditorState, CurvePoint, DatePickerState, DrawerPanelState, DropZoneState,
    FloatingPanelState, GraphEdge, GraphNode, GridItem, HistoryItem, HistoryListState,
    HotkeyInputState, LayerItem, LayoutStyle, LogEntry, MenuItem, MultiSelectState, NavItem,
    NodeGraphState, NodeId, NotificationItem, NotificationStackState, PaginationState,
    PathBarState, RadialMenuState, RangeSliderState, ScopeId, SearchFilterBarState, SelectOption,
    SparklineState, SplitDropdownPanelState, TabItem, TableColumn, TableRow, TangentMode,
    TimePickerState, TimelineTrack, ToolItem, TooltipCardState, TreeItem, UiNode, UiTree,
    UnitInputState, VirtualGridState, VisualStyle, WidgetKind, WizardStepsState,
};
pub use value::{parse_hex_color, ActionEvent, Bindings, UiValue};
pub use virtual_scroll::{VirtualRange, VirtualWindow};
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
            PointerEvent::pressed(MouseButton::Left, p),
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
            PointerEvent::pressed(MouseButton::Left, Point::new(150.0, 16.0),),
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
    fn widget_kind_size_stays_compact() {
        let size = std::mem::size_of::<WidgetKind>();
        assert!(
            size <= 64,
            "WidgetKind grew too large ({size} bytes); box heavy variants so UiNode slots stay compact"
        );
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
            PointerEvent::pressed(MouseButton::Left, p),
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
            PointerEvent::pressed(MouseButton::Left, p_a),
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
        let rect = rt.node_rect(mid).expect("custom widget rect should exist");
        assert!((rect.width - 120.0).abs() < 1e-3);
        assert!((rect.height - 24.0).abs() < 1e-3);
        assert_eq!(rt.node_rect_by_id("m1"), Some(rect));
        let stale = NodeId {
            index: mid.index,
            generation: mid.generation + 1,
        };
        assert_eq!(rt.node_rect(stale), None);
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
                WidgetKind::Button(_) => {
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
            PointerEvent::pressed(MouseButton::Left, Point::new(80.0, 18.0),),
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
            PointerEvent::pressed(MouseButton::Left, Point::new(125.0, 17.0),),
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
            PointerEvent::pressed(MouseButton::Left, Point::new(200.0, 16.0),),
            &bindings,
        );
        let (_, a1) = rt.on_key(Key::Enter, KeyState::Pressed, &bindings);
        assert_eq!(a1[0].arg_str(0), Some("Hi\n"));
        let (_, a2) = rt.on_key(Key::Character("!".into()), KeyState::Pressed, &bindings);
        assert_eq!(a2[0].arg_str(0), Some("Hi\n!"));

        // Click chip close button on right edge (y=90..116, x=68)
        let (_, a3) = rt.on_pointer(
            PointerEvent::pressed(MouseButton::Left, Point::new(70.0, 102.0),),
            &bindings,
        );
        assert_eq!(a3[0].name, "app.remove_tag");

        // Click callout dismiss button on top-right (y=116..176, x=280)
        let (_, a4) = rt.on_pointer(
            PointerEvent::pressed(MouseButton::Left, Point::new(280.0, 134.0),),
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
            PointerEvent::pressed(MouseButton::Left, Point::new(16.0, 18.0),),
            &b,
        );
        assert_eq!(acts[0].name, "app.tog_tree");
        assert_eq!(acts[0].arg_str(0), Some("src"));

        // 2. Drag splitter handle (~x=298) to x=400 -> ratio updates near 0.4
        rt.on_pointer(
            PointerEvent::pressed(MouseButton::Left, Point::new(300.0, 200.0),),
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
            PointerEvent::pressed(MouseButton::Left, Point::new(23.0, 52.0),),
            &b,
        );
        assert_eq!(acts[0].name, "app.set_tool");
        assert_eq!(acts[0].arg_str(0), Some("pencil"));

        // 2. Drag scrub control horizontally (x=100 -> 140) -> increases value above 20
        rt.on_pointer(
            PointerEvent::pressed(MouseButton::Left, Point::new(100.0, 240.0),),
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
            PointerEvent::pressed(MouseButton::Left, Point::new(348.0, 18.0),),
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
        if let WidgetKind::Timeline(_bx) = &rt.tree.get(tl_id).unwrap().widget {
    let crate::tree::TimelineState { tracks, .. } = _bx.as_ref();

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

    #[test]
    fn matte_pastel_default_kit_widgets_and_system_theme_directives_work() {
        let src = r#"
            window("KitTest") {
                theme: "system"
                pastel_filter: true
                density: "compact"
                reduced_motion: false

                menu_bar {
                    id: "mb"
                    items: app.menus
                    on_select: app.on_menu(value)
                }
                row {
                    grow: 1
                    nav_rail(app.tab) {
                        id: "rail"
                        items: app.nav
                        collapsed: false
                        on_select: app.set_tab(value)
                        on_toggle: app.set_collapsed(value)
                    }
                    col {
                        grow: 1
                        gap: 8
                        boxed_list("Görünüm") {
                            id: "prefs"
                            switch_row("Pastel Filtresi") {
                                id: "sw"
                                subtitle: "Sistem rengine uygula"
                                checked: app.pf
                                on_change: app.set_pf(value)
                            }
                            action_row("Tema") {
                                id: "act"
                                trailing_text: "Porcelain"
                                chevron: true
                                on_click: app.open_theme()
                            }
                        }
                        row {
                            gap: 8
                            button("Kaydet") {
                                id: "btn"
                                variant: "tonal"
                                tone: "primary"
                                trailing_icon: "chevron_right"
                                reveal_light: true
                                on_click: app.save()
                            }
                            split_button("Çalıştır") {
                                id: "sbtn"
                                tone: "primary"
                                on_click: app.run()
                                on_toggle: app.run_menu()
                            }
                            avatar("KA") { status: "online" }
                        }
                        accordion("Detaylar") {
                            id: "ac"
                            expanded: false
                            on_toggle: app.on_acc(value)
                            text("İçerik")
                        }
                        empty_state("Öğe yok") {
                            id: "emp"
                            description: "Başlamak için ekleyin"
                            action_label: "Ekle"
                            on_click: app.add_item()
                        }
                    }
                }
                toast("Silindi") {
                    id: "tst"
                    open: app.toast_open
                    tone: "danger"
                    action_label: "Geri Al"
                    progress: 0.75
                    on_click: app.undo()
                    on_close: app.close_toast()
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        b.apply_system_appearance(Color::hex(0x0078D4), false, true);
        assert!(b.theme().pastel_filter);
        assert!(!b.theme().reveal_light_default);
        b.set_bool("app.pf", true);
        b.set_bool("app.toast_open", true);
        b.set_str("app.tab", "home");
        let mk_nav = |id: &str, label: &str| {
            let mut m = std::collections::HashMap::new();
            m.insert("id".into(), UiValue::String(id.into()));
            m.insert("label".into(), UiValue::String(label.into()));
            m
        };
        b.set_list("app.nav", vec![mk_nav("home", "Ana Sayfa"), mk_nav("set", "Ayarlar")]);
        b.set_list("app.menus", vec![mk_nav("file", "Dosya"), mk_nav("edit", "Düzen")]);

        rt.update(0.016, Size::new(900.0, 680.0), &b);

        // Verify window directives & one-liner sync_window_theme helper
        let (tname, pf, dens, rm) = rt.window_theme_directives();
        assert_eq!(tname.as_deref(), Some("system"));
        assert_eq!(pf, Some(true));
        assert_eq!(dens, Some(tessera_theme::Density::Compact));
        assert_eq!(rm, Some(false));
        rt.sync_window_theme(&mut b, Color::hex(0x0078D4), false);
        assert_eq!(b.theme().density, tessera_theme::Density::Compact);
        assert!(b.theme().pastel_filter);
        assert!(!b.theme().reveal_light_default);

        // Verify opt-in reveal_light on button vs default false on action_row
        let btn_node = rt.tree.get(rt.tree.by_id("btn").unwrap()).unwrap();
        assert!(btn_node.style.reveal_light);
        let act_node = rt.tree.get(rt.tree.by_id("act").unwrap()).unwrap();
        assert!(!act_node.style.reveal_light);

        // Clicking switch_row toggles checked and emits on_change(false)
        let sw_rect = rt.tree.get(rt.tree.by_id("sw").unwrap()).unwrap().rect;
        let (handled, actions) = rt.on_pointer(
            PointerEvent::pressed(MouseButton::Left, sw_rect.center()),
            &b,
        );
        assert!(handled);
        assert_eq!(actions[0].name, "app.set_pf");
        assert_eq!(actions[0].arg_bool(0), Some(false));
    }

    #[test]
    fn comprehensive_all_default_kit_components_interactions_and_animations_work() {
        let src = r#"
            window("FullAudit") {
                theme: "system"
                pastel_filter: true

                stack {
                    grow: 1
                    row {
                        anchor: fill
                        nav_rail(app.tab) {
                            id: "rail"
                            items: app.nav
                            collapsed: false
                            on_select: app.set_tab(value)
                            on_toggle: app.set_collapsed(value)
                        }
                        col {
                            grow: 1
                            gap: 8
                            padding: (12, 12)

                            boxed_list("Prefs") {
                                switch_row("SW") {
                                    id: "sw"
                                    checked: app.pf
                                    on_change: app.set_pf(value)
                                }
                                action_row("ACT") {
                                    id: "act"
                                    chevron: true
                                    on_click: app.open_act()
                                }
                            }

                            row {
                                h: 36
                                gap: 8
                                split_button("Run") {
                                    id: "sbtn"
                                    w: 120
                                    on_click: app.run_primary()
                                    on_toggle: app.run_menu()
                                }
                                button("Disabled") {
                                    id: "dis_btn"
                                    w: 100
                                    disabled: true
                                    on_click: app.should_never_fire()
                                }
                            }

                            accordion("Acc") {
                                id: "acc"
                                expanded: false
                                on_toggle: app.on_acc(value)
                                button("HiddenChild") {
                                    id: "hidden_btn"
                                    h: 34
                                    on_click: app.hidden_click()
                                }
                            }

                            empty_state("Empty") {
                                id: "emp"
                                h: 180
                                description: "Uzun bir açıklama metni sarma testi için buraya eklendi"
                                action_label: "Oluştur"
                                on_click: app.create_item()
                            }
                        }
                    }

                    popover {
                        id: "pop"
                        open: app.pop_open
                        anchor: top_right
                        w: 220, h: 120
                        offset: (-18, 40)
                        on_close: app.close_pop()
                        button("InsidePop") {
                            id: "pop_btn"
                            h: 34
                            on_click: app.pop_action()
                        }
                    }

                    toast("Silindi") {
                        id: "tst"
                        open: app.toast_open
                        action_label: "Geri Al"
                        on_click: app.undo()
                        on_close: app.close_toast()
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        b.set_bool("app.pf", true);
        b.set_bool("app.pop_open", false);
        b.set_bool("app.toast_open", false);
        b.set_str("app.tab", "a");
        let mk_nav = |id: &str, label: &str| {
            let mut m = std::collections::HashMap::new();
            m.insert("id".into(), UiValue::String(id.into()));
            m.insert("label".into(), UiValue::String(label.into()));
            m
        };
        b.set_list("app.nav", vec![mk_nav("a", "A"), mk_nav("b", "B")]);
        for _ in 0..10 {
            rt.update(0.016, Size::new(1000.0, 720.0), &b);
        }

        // 1. SplitButton: primary fires ONLY on_click (even after Released); trigger fires ONLY on_toggle.
        let sbtn_r = rt.tree.get(rt.tree.by_id("sbtn").unwrap()).unwrap().rect;
        let (pr, tr) = crate::widgets_kit::split_button_rects(sbtn_r);
        let (_, a1) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, pr.center()), &b);
        let (_, a2) = rt.on_pointer(PointerEvent::Released { button: MouseButton::Left, position: pr.center() }, &b);
        assert_eq!(a1.len(), 1);
        assert_eq!(a1[0].name, "app.run_primary");
        assert!(a2.is_empty(), "split_button must NOT double-fire on Released");

        let (_, a1) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, tr.center()), &b);
        let (_, a2) = rt.on_pointer(PointerEvent::Released { button: MouseButton::Left, position: tr.center() }, &b);
        assert_eq!(a1.len(), 1);
        assert_eq!(a1[0].name, "app.run_menu");
        assert!(a2.is_empty(), "split_button trigger must NOT fire primary on_click on Released");

        // 2. Disabled button ignores clicks.
        let dis_r = rt.tree.get(rt.tree.by_id("dis_btn").unwrap()).unwrap().rect;
        let (_, da1) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, dis_r.center()), &b);
        let (_, da2) = rt.on_pointer(PointerEvent::Released { button: MouseButton::Left, position: dis_r.center() }, &b);
        assert!(da1.is_empty() && da2.is_empty(), "disabled button must ignore clicks");

        // 3. SwitchRow fires ONCE on press (never double-fires on release).
        let sw_r = rt.tree.get(rt.tree.by_id("sw").unwrap()).unwrap().rect;
        let (_, sa1) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, sw_r.center()), &b);
        let (_, sa2) = rt.on_pointer(PointerEvent::Released { button: MouseButton::Left, position: sw_r.center() }, &b);
        assert_eq!(sa1.len(), 1);
        assert_eq!(sa1[0].name, "app.set_pf");
        assert!(sa2.is_empty(), "switch_row must NOT double-fire on Released");

        // 4. EmptyState: clicking card body does nothing; clicking action button fires ONCE.
        let emp_r = rt.tree.get(rt.tree.by_id("emp").unwrap()).unwrap().rect;
        let (_, ea0) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, Point::new(emp_r.x + 20.0, emp_r.y + 20.0)), &b);
        assert!(ea0.is_empty(), "empty_state background must not fire action");
        let emp_btn = crate::widgets_kit::empty_state_action_rect(emp_r, true).unwrap();
        let (_, ea1) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, emp_btn.center()), &b);
        let (_, ea2) = rt.on_pointer(PointerEvent::Released { button: MouseButton::Left, position: emp_btn.center() }, &b);
        assert_eq!(ea1.len(), 1);
        assert_eq!(ea1[0].name, "app.create_item");
        assert!(ea2.is_empty(), "empty_state button must NOT double-fire on Released");

        // 5. NavRail: selecting item moves pill, collapse button smoothly animates width from 216 -> 56.
        let rail_r = rt.tree.get(rt.tree.by_id("rail").unwrap()).unwrap().rect;
        assert!((rail_r.width - 216.0).abs() < 1.0);
        let collapse_pos = Point::new(rail_r.center().x, rail_r.y + 18.0);
        let (_, ra1) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, collapse_pos), &b);
        assert_eq!(ra1[0].name, "app.set_collapsed");
        assert_eq!(ra1[0].arg_bool(0), Some(true));
        rt.update(0.05, Size::new(1000.0, 720.0), &b);
        let mid_w = rt.tree.get(rt.tree.by_id("rail").unwrap()).unwrap().rect.width;
        assert!(mid_w > 60.0 && mid_w < 210.0, "nav_rail width should animate smoothly, got {mid_w}");
        for _ in 0..80 {
            rt.update(0.016, Size::new(1000.0, 720.0), &b);
        }
        let final_w = rt.tree.get(rt.tree.by_id("rail").unwrap()).unwrap().rect.width;
        assert!((final_w - 56.0).abs() < 1.5, "collapsed nav_rail should settle near 56px, got {final_w}");

        // 6. Accordion: closed height equals ACCORDION_HEADER_H; hidden child does NOT intercept clicks.
        let acc_r = rt.tree.get(rt.tree.by_id("acc").unwrap()).unwrap().rect;
        assert!((acc_r.height - crate::widgets_kit::ACCORDION_HEADER_H).abs() < 1.5);
        let (_, ha) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, Point::new(acc_r.x + 20.0, acc_r.y + 52.0)), &b);
        assert!(!ha.iter().any(|e| e.name == "app.hidden_click"), "collapsed accordion child must never fire");
        let (_, aa) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, Point::new(acc_r.x + 20.0, acc_r.y + 20.0)), &b);
        assert_eq!(aa[0].name, "app.on_acc");
        assert_eq!(aa[0].arg_bool(0), Some(true));

        // 7. Density switching measurably changes row heights.
        let regular_h = rt.tree.get(rt.tree.by_id("act").unwrap()).unwrap().rect.height;
        let mut t_spacious = *b.theme();
        t_spacious.density = tessera_theme::Density::Spacious;
        b.apply_theme(t_spacious);
        rt.update(0.016, Size::new(1000.0, 720.0), &b);
        let spacious_h = rt.tree.get(rt.tree.by_id("act").unwrap()).unwrap().rect.height;
        assert!(spacious_h > regular_h, "spacious density ({spacious_h}) must exceed regular ({regular_h})");

        // 8. Popover button click works inside top_right anchored popover (no double-offset!).
        b.set_bool("app.pop_open", true);
        for _ in 0..10 {
            rt.update(0.016, Size::new(1000.0, 720.0), &b);
        }
        let pop_btn_r = rt.tree.get(rt.tree.by_id("pop_btn").unwrap()).unwrap().rect;
        assert!(pop_btn_r.x > 700.0 && pop_btn_r.y < 100.0, "popover button should stay near top_right, got {pop_btn_r:?}");
        let (_, pa1) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, pop_btn_r.center()), &b);
        let (_, pa2) = rt.on_pointer(PointerEvent::Released { button: MouseButton::Left, position: pop_btn_r.center() }, &b);
        assert!(pa1.is_empty() && pa2.len() == 1 && pa2[0].name == "app.pop_action", "popover child button click failed");

        // 9. Toast: open Toast must NOT block clicks outside it; Undo fires click; horizontal swipe > 72px fires close!
        b.set_bool("app.pop_open", false);
        b.set_bool("app.toast_open", true);
        for _ in 0..60 {
            rt.update(0.016, Size::new(1000.0, 720.0), &b);
        }
        // Verify clicking SplitButton while Toast is OPEN still succeeds (no full-screen Toast swallow!).
        let sbtn_r_open = rt.tree.get(rt.tree.by_id("sbtn").unwrap()).unwrap().rect;
        let (pr_open, _) = crate::widgets_kit::split_button_rects(sbtn_r_open);
        let (_, pass_through) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, pr_open.center()), &b);
        let _ = rt.on_pointer(PointerEvent::Released { button: MouseButton::Left, position: pr_open.center() }, &b);
        assert_eq!(pass_through.len(), 1);
        assert_eq!(pass_through[0].name, "app.run_primary", "open toast must NOT block clicks outside its rect");

        let (tr, ar, _) = crate::widgets_kit::toast_layout(Size::new(1000.0, 720.0), true, 1.0, 0.0);
        let (_, ta_undo) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, ar.unwrap().center()), &b);
        assert_eq!(ta_undo[0].name, "app.undo");
        let _ = rt.on_pointer(PointerEvent::Released { button: MouseButton::Left, position: ar.unwrap().center() }, &b);

        let grab = Point::new(tr.x + 60.0, tr.center().y);
        let _ = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, grab), &b);
        let _ = rt.on_pointer(PointerEvent::Moved(Point::new(grab.x + 110.0, grab.y)), &b);
        let (_, ta_swipe) = rt.on_pointer(PointerEvent::Released { button: MouseButton::Left, position: Point::new(grab.x + 110.0, grab.y) }, &b);
        assert_eq!(ta_swipe[0].name, "app.close_toast", "swiping toast > 72px should dismiss it");
    }

    #[cfg(feature = "accesskit")]
    #[test]
    fn accesskit_initial_incremental_and_action_invocation() {
        let src = r#"
            window("A11yTest") {
                col {
                    button("Save") {
                        id: "save_btn"
                        w: 100, h: 32
                        on_click: app.save()
                    }
                    checkbox(app.agree) {
                        id: "agree_cb"
                        label: "Accept"
                        w: 160, h: 28
                        on_change: app.set_agree(value)
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut bindings = Bindings::new();
        bindings.set_bool("app.agree", false);
        rt.update(0.016, Size::new(400.0, 200.0), &bindings);

        let btn_id = rt.tree.by_id("save_btn").unwrap();
        let cb_id = rt.tree.by_id("agree_cb").unwrap();

        let initial = rt.a11y_initial_update(1.5);
        assert!(initial.tree.is_some());
        let btn_node = initial
            .nodes
            .iter()
            .find(|(id, _)| *id == to_a11y_id(btn_id))
            .map(|(_, n)| n)
            .expect("button must be projected");
        assert_eq!(btn_node.role(), accesskit::Role::Button);
        assert_eq!(btn_node.label(), Some("Save"));
        assert!(btn_node.supports_action(accesskit::Action::Click));

        // Idle frame emits no incremental update
        assert!(rt.a11y_incremental_update(1.5).is_none());

        // Mutating checkbox emits ONLY the changed node
        bindings.set_bool("app.agree", true);
        rt.update(0.016, Size::new(400.0, 200.0), &bindings);
        let inc = rt.a11y_incremental_update(1.5).expect("expected incremental update");
        assert!(inc.tree.is_none());
        assert_eq!(inc.nodes.len(), 1);
        assert_eq!(inc.nodes[0].0, to_a11y_id(cb_id));
        assert_eq!(inc.nodes[0].1.toggled(), Some(accesskit::Toggled::True));

        // Invoking Click action on button and checkbox triggers runtime actions
        let (ok, acts) = rt.handle_a11y_action(
            accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target: to_a11y_id(btn_id),
                data: None,
            },
            &bindings,
        );
        assert!(ok);
        assert_eq!(acts[0].name, "app.save");

        let (ok_cb, acts_cb) = rt.handle_a11y_action(
            accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target: to_a11y_id(cb_id),
                data: None,
            },
            &bindings,
        );
        assert!(ok_cb);
        assert_eq!(acts_cb[0].name, "app.set_agree");
        assert_eq!(acts_cb[0].arg_bool(0), Some(false));
    }

    #[test]
    fn focus_trap_cycles_inside_modal_and_restores_focus_on_escape() {
        let src = r#"
            window("TrapTest") {
                stack {
                    col {
                        button("Outside1") { id: "o1", w: 100, h: 30 }
                        button("Outside2") { id: "o2", w: 100, h: 30 }
                    }
                    dialog("Confirm") {
                        id: "dlg"
                        open: app.open
                        on_close: app.close_dlg()
                        row {
                            button("Cancel") { id: "m1", w: 80, h: 30 }
                            button("OK") { id: "m2", w: 80, h: 30 }
                        }
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        b.set_bool("app.open", false);
        rt.update(0.016, Size::new(600.0, 400.0), &b);

        // Tab to Outside1
        rt.on_key(Key::Tab, KeyState::Pressed, &b);
        let o1 = rt.tree.by_id("o1").unwrap();
        let m1 = rt.tree.by_id("m1").unwrap();
        let m2 = rt.tree.by_id("m2").unwrap();
        assert_eq!(rt.focused_node(), Some(o1));

        // Open dialog -> focus moves into modal and traps Tab between m1 and m2
        b.set_bool("app.open", true);
        rt.update(0.016, Size::new(600.0, 400.0), &b);
        assert_eq!(rt.focused_node(), Some(m1));

        rt.on_key(Key::Tab, KeyState::Pressed, &b);
        assert_eq!(rt.focused_node(), Some(m2));
        rt.on_key(Key::Tab, KeyState::Pressed, &b);
        assert_eq!(rt.focused_node(), Some(m1));

        // Escape closes dialog and restores focus back to Outside1
        let (consumed, acts) = rt.on_key(Key::Escape, KeyState::Pressed, &b);
        assert!(consumed);
        assert_eq!(acts[0].name, "app.close_dlg");
        assert_eq!(rt.focused_node(), Some(o1));
    }

    #[test]
    fn roving_tabindex_arrows_for_menubar_tabs_radio_select_tree_table_navrail() {
        let src = r#"
            window("RovingTest") {
                col {
                    menu_bar {
                        id: "mb"
                        items: app.menus
                        on_change: app.set_menu(value)
                    }
                    tabs(app.tab) {
                        id: "tb"
                        items: app.tabs
                        on_change: app.set_tab(value)
                    }
                    row {
                        radio(app.r1) { id: "r1", label: "A", on_change: app.sel_r(1) }
                        radio(app.r2) { id: "r2", label: "B", on_change: app.sel_r(2) }
                    }
                    select(app.sel) {
                        id: "sel"
                        options: app.opts
                        on_change: app.set_sel(value)
                    }
                    tree_view(app.t_sel) {
                        id: "tv"
                        items: app.tree
                        on_change: app.set_tree(value)
                        on_toggle: app.tog_tree(value)
                    }
                    table {
                        id: "tbl"
                        columns: app.cols
                        rows: app.rows
                        on_change: app.set_row(value)
                    }
                    nav_rail(app.nav) {
                        id: "nr"
                        items: app.navs
                        on_change: app.set_nav(value)
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        let mut m1 = std::collections::HashMap::new();
        m1.insert("label".into(), UiValue::String("File".into()));
        let mut m2 = std::collections::HashMap::new();
        m2.insert("label".into(), UiValue::String("Edit".into()));
        b.set_list("app.menus", vec![m1, m2]);

        let mut tab1 = std::collections::HashMap::new();
        tab1.insert("id".into(), UiValue::String("t1".into()));
        tab1.insert("label".into(), UiValue::String("One".into()));
        let mut tab2 = std::collections::HashMap::new();
        tab2.insert("id".into(), UiValue::String("t2".into()));
        tab2.insert("label".into(), UiValue::String("Two".into()));
        b.set_list("app.tabs", vec![tab1, tab2]);
        b.set_str("app.tab", "t1");

        b.set_bool("app.r1", true);
        b.set_bool("app.r2", false);
        b.set_str("app.sel", "a");
        let mut o1 = std::collections::HashMap::new();
        o1.insert("label".into(), UiValue::String("A".into()));
        o1.insert("value".into(), UiValue::String("a".into()));
        b.set_list("app.opts", vec![o1]);

        let mut d1 = std::collections::HashMap::new();
        d1.insert("id".into(), UiValue::String("dir1".into()));
        d1.insert("label".into(), UiValue::String("dir1".into()));
        d1.insert("is_dir".into(), UiValue::Bool(true));
        d1.insert("expanded".into(), UiValue::Bool(false));
        let mut d2 = std::collections::HashMap::new();
        d2.insert("id".into(), UiValue::String("file1".into()));
        d2.insert("label".into(), UiValue::String("file1".into()));
        b.set_list("app.tree", vec![d1, d2]);
        b.set_str("app.t_sel", "dir1");

        let mut c1 = std::collections::HashMap::new();
        c1.insert("key".into(), UiValue::String("name".into()));
        c1.insert("label".into(), UiValue::String("Name".into()));
        b.set_list("app.cols", vec![c1]);
        let mut rw1 = std::collections::HashMap::new();
        rw1.insert("id".into(), UiValue::String("r1".into()));
        rw1.insert("name".into(), UiValue::String("One".into()));
        rw1.insert("selected".into(), UiValue::Bool(true));
        let mut rw2 = std::collections::HashMap::new();
        rw2.insert("id".into(), UiValue::String("r2".into()));
        rw2.insert("name".into(), UiValue::String("Two".into()));
        b.set_list("app.rows", vec![rw1, rw2]);

        let mut n1 = std::collections::HashMap::new();
        n1.insert("id".into(), UiValue::String("home".into()));
        n1.insert("label".into(), UiValue::String("Home".into()));
        let mut n2 = std::collections::HashMap::new();
        n2.insert("id".into(), UiValue::String("settings".into()));
        n2.insert("label".into(), UiValue::String("Settings".into()));
        b.set_list("app.navs", vec![n1, n2]);
        b.set_str("app.nav", "home");

        rt.update(0.016, Size::new(800.0, 600.0), &b);

        // 1. MenuBar ArrowRight
        rt.set_focus(rt.tree.by_id("mb"));
        let (_, a) = rt.on_key(Key::ArrowRight, KeyState::Pressed, &b);
        assert_eq!(a[0].name, "app.set_menu");
        assert_eq!(a[0].arg_str(0), Some("File"));

        // 2. Tabs ArrowRight
        rt.set_focus(rt.tree.by_id("tb"));
        let (_, a) = rt.on_key(Key::ArrowRight, KeyState::Pressed, &b);
        assert_eq!(a[0].name, "app.set_tab");
        assert_eq!(a[0].arg_str(0), Some("t2"));

        // 3. Radio sibling ArrowRight moves focus to r2
        let r2 = rt.tree.by_id("r2").unwrap();
        rt.set_focus(rt.tree.by_id("r1"));
        let (_, a) = rt.on_key(Key::ArrowRight, KeyState::Pressed, &b);
        assert_eq!(rt.focused_node(), Some(r2));
        assert_eq!(a[0].name, "app.sel_r");

        // 4. Select ArrowDown opens popup, Escape closes it
        rt.set_focus(rt.tree.by_id("sel"));
        let (ok, _) = rt.on_key(Key::ArrowDown, KeyState::Pressed, &b);
        assert!(ok);
        let (ok, _) = rt.on_key(Key::Escape, KeyState::Pressed, &b);
        assert!(ok);

        // 5. TreeView ArrowRight expands dir1, ArrowDown moves to file1
        rt.set_focus(rt.tree.by_id("tv"));
        let (_, a) = rt.on_key(Key::ArrowRight, KeyState::Pressed, &b);
        assert_eq!(a[0].name, "app.tog_tree");
        let (_, a) = rt.on_key(Key::ArrowDown, KeyState::Pressed, &b);
        assert_eq!(a[0].arg_str(0), Some("file1"));

        // 6. Table ArrowDown moves to r2
        rt.set_focus(rt.tree.by_id("tbl"));
        let (_, a) = rt.on_key(Key::ArrowDown, KeyState::Pressed, &b);
        assert_eq!(a[0].arg_str(0), Some("r2"));

        // 7. NavRail ArrowDown moves to settings
        rt.set_focus(rt.tree.by_id("nr"));
        let (_, a) = rt.on_key(Key::ArrowDown, KeyState::Pressed, &b);
        assert_eq!(a[0].arg_str(0), Some("settings"));
    }

    #[test]
    fn rich_text_selection_clipboard_undo_redo_and_ime_preedit() {
        let src = r#"
            window("RichText") {
                col {
                    input(app.line) {
                        id: "inp"
                        w: 240, h: 34
                        on_change: app.set_line(value)
                    }
                    code_view(app.code) {
                        id: "cv"
                        w: 300, h: 120
                        editable: true
                        on_change: app.set_code(value)
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        b.set_str("app.line", "hello world");
        b.set_str("app.code", "let x = 1;");
        rt.update(0.016, Size::new(500.0, 300.0), &b);

        let inp = rt.tree.by_id("inp").unwrap();
        rt.set_focus(Some(inp));

        // Double-click word selection via TextEditState
        if let Some(n) = rt.tree.get_mut(inp) {
            if let WidgetKind::TextInput(s) = &mut n.widget {
                s.edit.select_word_at(&s.value, 1);
                assert_eq!(s.edit.selected_text(&s.value).as_deref(), Some("hello"));
            }
        }

        // Ctrl+C copies "hello" to clipboard, then Ctrl+X cuts it
        rt.on_modifiers(Modifiers {
            ctrl: true,
            ..Default::default()
        });
        rt.on_key(Key::Character("c".into()), KeyState::Pressed, &b);
        assert_eq!(rt.clipboard().get_text().as_deref(), Some("hello"));

        let (_, a) = rt.on_key(Key::Character("x".into()), KeyState::Pressed, &b);
        assert_eq!(a[0].arg_str(0), Some(" world"));

        // Ctrl+V pastes "hello" back -> "hello world"
        let (_, a) = rt.on_key(Key::Character("v".into()), KeyState::Pressed, &b);
        assert_eq!(a[0].arg_str(0), Some("hello world"));

        // Ctrl+Z undoes paste -> " world"; Ctrl+Y redoes -> "hello world"
        let (_, a) = rt.on_key(Key::Character("z".into()), KeyState::Pressed, &b);
        assert_eq!(a[0].arg_str(0), Some(" world"));
        let (_, a) = rt.on_key(Key::Character("y".into()), KeyState::Pressed, &b);
        assert_eq!(a[0].arg_str(0), Some("hello world"));

        // IME pre-edit composition (Turkish dead key / CJK) + Commit on editable CodeView
        rt.on_modifiers(Modifiers::default());
        let cv = rt.tree.by_id("cv").unwrap();
        rt.set_focus(Some(cv));
        let (ok, _) = rt.on_ime(ImeEvent::Preedit("日本語".into(), Some((0, 6))), &b);
        assert!(ok);
        if let Some(n) = rt.tree.get(cv) {
            if let WidgetKind::CodeView(s) = &n.widget {
                let (disp, pe, pc) = s.edit.display_with_preedit(&s.value);
                assert!(disp.starts_with("日本語"));
                assert_eq!(pe, Some((0, 3)));
                assert_eq!(pc, Some((0, 2)));
            }
        }
        let (_, a) = rt.on_ime(ImeEvent::Commit("ğüşiöç".into()), &b);
        assert_eq!(a[0].arg_str(0), Some("ğüşiöçlet x = 1;"));
    }

    #[test]
    fn virtual_window_handles_10000_items_without_spawning_nodes() {
        let total = 10_000usize;
        let vw = VirtualWindow::new(total, 28.0, 280.0, 0.0).with_overscan(2);
        let vr0 = vw.compute();
        assert_eq!(vr0.range, 0..12);
        assert_eq!(vr0.total_height, 280_000.0);
        assert_eq!(vw.hit_index(10.0), Some(0));
        assert_eq!(vw.hit_index(28.5), Some(1));

        let mid_scroll = vw.ensure_visible_scroll(5_000);
        let vw_mid = VirtualWindow::new(total, 28.0, 280.0, mid_scroll).with_overscan(2);
        let vr_mid = vw_mid.compute();
        assert!(vr_mid.range.len() <= 16, "visible range must stay bounded: {:?}", vr_mid.range);
        assert!(vr_mid.range.contains(&5_000));
        assert_eq!(vw_mid.hit_index(260.0), Some(5_000));

        // Verify Table with 10,000 rows keeps UiNode count constant (no 10k node slots)
        let src = r#"
            window("BigTable") {
                table {
                    id: "tbl"
                    w: 600, h: 300
                    columns: app.cols
                    rows: app.rows
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        let mut c1 = std::collections::HashMap::new();
        c1.insert("key".into(), UiValue::String("k".into()));
        c1.insert("label".into(), UiValue::String("Key".into()));
        b.set_list("app.cols", vec![c1]);
        let rows: Vec<_> = (0..10_000)
            .map(|i| {
                let mut m = std::collections::HashMap::new();
                m.insert("id".into(), UiValue::String(format!("r{i}")));
                m.insert("k".into(), UiValue::String(format!("Item {i}")));
                m
            })
            .collect();
        b.set_list("app.rows", rows);
        rt.update(0.016, Size::new(640.0, 360.0), &b);
        assert!(
            rt.tree.live_node_count() < 10,
            "10k-row Table must not spawn 10k UiNodes, got {}",
            rt.tree.live_node_count()
        );
    }

    #[test]
    fn internal_drag_and_drop_and_external_file_drop() {
        let src = r#"
            window("DnDTest") {
                row {
                    button("Source") { id: "src", w: 100, h: 40 }
                    surface {
                        id: "dst"
                        w: 200, h: 80
                        drop_accept: "files,text"
                        on_drop: app.handle_drop(value)
                    }
                    surface {
                        id: "reject"
                        w: 120, h: 80
                        drop_accept: "image"
                        on_drop: app.handle_img(value)
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let b = Bindings::new();
        rt.update(0.016, Size::new(600.0, 200.0), &b);

        let src_id = rt.tree.by_id("src").unwrap();
        let dst_id = rt.tree.by_id("dst").unwrap();
        let dst_r = rt.tree.get(dst_id).unwrap().rect;
        let rej_r = rt.tree.get(rt.tree.by_id("reject").unwrap()).unwrap().rect;

        // 1. Internal drag -> over rejecting target (not accepted) -> over accepting target (accepted & dropped)
        rt.begin_drag(Some(src_id), DragPayload::Text("layer_1".into()), Point::new(50.0, 20.0), "Layer 1");
        rt.on_pointer(PointerEvent::Moved(rej_r.center()), &b);
        assert!(!rt.drag_drop_state().unwrap().accepted);

        rt.on_pointer(PointerEvent::Moved(dst_r.center()), &b);
        assert_eq!(rt.drag_drop_state().unwrap().active_target, Some(dst_id));
        assert!(rt.drag_drop_state().unwrap().accepted);

        let (ok, acts) = rt.on_pointer(
            PointerEvent::Released {
                button: MouseButton::Left,
                position: dst_r.center(),
            },
            &b,
        );
        assert!(ok);
        assert!(rt.drag_drop_state().is_none());
        assert_eq!(acts[0].name, "app.handle_drop");
        assert_eq!(acts[0].arg_str(0), Some("layer_1"));

        // 2. OS external file drop
        rt.on_pointer(PointerEvent::Moved(dst_r.center()), &b);
        let (_, _) = rt.on_file_drop(
            tessera_core::FileDropEvent::Hovered(std::path::PathBuf::from("sprite.png")),
            &b,
        );
        assert!(rt.drag_drop_state().is_some());
        let (ok, acts) = rt.on_file_drop(
            tessera_core::FileDropEvent::Dropped(std::path::PathBuf::from("sprite.png")),
            &b,
        );
        assert!(ok);
        assert!(rt.drag_drop_state().is_none());
        assert_eq!(acts[0].name, "app.handle_drop");
    }

    #[test]
    fn marquee_selection_intersects_expected_items() {
        let items = vec![
            Rect::new(10.0, 10.0, 40.0, 40.0),
            Rect::new(60.0, 10.0, 40.0, 40.0),
            Rect::new(120.0, 10.0, 40.0, 40.0),
            Rect::new(10.0, 80.0, 40.0, 40.0),
        ];
        let mut rt = TessRuntime::from_source("window(\"Marquee\") { col {} }").unwrap();
        rt.begin_marquee(Point::new(105.0, 55.0));
        // Drag backwards (bottom-right -> top-left) to test normalization
        let b = Bindings::new();
        rt.on_pointer(PointerEvent::Moved(Point::new(20.0, 20.0)), &b);
        assert_eq!(rt.marquee_state().intersects_indices(&items), vec![0, 1]);
        let done = rt.finish_marquee();
        assert!(done.is_some());
        assert!(!rt.marquee_state().active);
    }

    #[test]
    fn dock_space_split_zones_reorder_and_collapse() {
        let mut ds = DockSpaceState::new(vec![
            DockTab::new("scene", "Scene"),
            DockTab::new("inspector", "Inspector"),
            DockTab::new("console", "Console"),
        ]);
        let root_r = Rect::new(0.0, 0.0, 1000.0, 600.0);

        // 1. Drop zone classification (Left/Right/Top/Bottom/Center)
        assert_eq!(hit_test_dock_drop_zone(root_r, Point::new(100.0, 300.0)), Some(DockDropZone::Left));
        assert_eq!(hit_test_dock_drop_zone(root_r, Point::new(900.0, 300.0)), Some(DockDropZone::Right));
        assert_eq!(hit_test_dock_drop_zone(root_r, Point::new(500.0, 60.0)), Some(DockDropZone::Top));
        assert_eq!(hit_test_dock_drop_zone(root_r, Point::new(500.0, 540.0)), Some(DockDropZone::Bottom));
        assert_eq!(hit_test_dock_drop_zone(root_r, Point::new(500.0, 300.0)), Some(DockDropZone::Center));

        // 2. Preview rect matches expected halves
        assert_eq!(preview_rect_for_zone(root_r, DockDropZone::Right).x, 500.0);
        assert_eq!(preview_rect_for_zone(root_r, DockDropZone::Bottom).height, 300.0);

        // 3. Move "inspector" to Right -> creates horizontal split (2 leaves)
        assert!(move_tab_to_zone(&mut ds, 1, "inspector", 1, DockDropZone::Right));
        assert_eq!(ds.leaf_count(), 2);
        let lay = layout_dock_tree(ds.root.as_ref().unwrap(), root_r);
        assert_eq!(lay.leaves.len(), 2);
        assert_eq!(lay.dividers.len(), 1);
        let right_leaf = lay.leaves[1].node_id;

        // 4. Move "console" to Center of right leaf -> reorders across splits (still 2 leaves)
        assert!(move_tab_to_zone(&mut ds, 1, "console", right_leaf, DockDropZone::Center));
        assert_eq!(ds.leaf_count(), 2);
        assert_eq!(ds.tab_count(), 3);

        // 5. Close last tab in left leaf ("scene") -> collapses empty leaf back to 1
        assert!(close_tab(&mut ds, 1, "scene").is_some());
        assert_eq!(ds.leaf_count(), 1);
        assert_eq!(ds.tab_count(), 2);

        // 6. Verify WidgetKind::DockSpace stays compact in UiTree & parses from .tess
        let src = r#"
            window("DockTest") {
                dock_space {
                    id: "dock"
                    grow: 1
                    items: app.tabs
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        let mut t1 = std::collections::HashMap::new();
        t1.insert("id".into(), UiValue::String("a".into()));
        t1.insert("title".into(), UiValue::String("Editor".into()));
        let mut t2 = std::collections::HashMap::new();
        t2.insert("id".into(), UiValue::String("b".into()));
        t2.insert("title".into(), UiValue::String("Output".into()));
        b.set_list("app.tabs", vec![t1, t2]);
        rt.update(0.016, Size::new(900.0, 600.0), &b);
        assert!(std::mem::size_of::<WidgetKind>() <= 64);
        assert!(rt.tree.by_id("dock").is_some());
    }

    #[test]
    fn batch_a_all_form_and_selection_widgets_work() {
        // 1. UnitInput arithmetic expression evaluator
        assert_eq!(widgets_form::eval_math_expr("100 + 50 * 2"), Some(200.0));
        assert_eq!(widgets_form::eval_math_expr("(100px + 20px) / 2"), Some(60.0));
        assert_eq!(widgets_form::eval_math_expr("45deg + 45deg"), Some(90.0));

        // 2. Date calendar helpers
        assert_eq!(widgets_form::days_in_month(2024, 2), 29);
        assert_eq!(widgets_form::days_in_month(2026, 2), 28);
        assert_eq!(widgets_form::parse_ymd("2026-12-28"), Some((2026, 12, 28)));
        assert_eq!(widgets_form::parse_hm("14:35"), Some((14, 35)));

        let src = r#"
            window("BatchA") {
                col {
                    range_slider {
                        id: "rs"
                        w: 240, h: 44
                        min: 0, max: 100, min_val: 20, max_val: 80
                        on_change: app.set_range(value)
                    }
                    date_picker(app.date) {
                        id: "dp"
                        w: 200, h: 36
                        on_change: app.set_date(value)
                    }
                    time_picker(app.time) {
                        id: "tp"
                        w: 160, h: 36
                        on_change: app.set_time(value)
                    }
                    multi_select(app.tags) {
                        id: "ms"
                        w: 280, h: 38
                        allow_custom: true
                        options: app.opts
                        on_change: app.set_tags(value)
                    }
                    color_wheel(app.col) {
                        id: "cw"
                        w: 200, h: 212
                        on_change: app.set_col(value)
                    }
                    unit_input(app.w) {
                        id: "ui"
                        w: 180, h: 34
                        unit: "px"
                        on_change: app.set_w(value)
                    }
                    hotkey_input(app.hk) {
                        id: "hk"
                        w: 200, h: 36
                        on_change: app.set_hk(value)
                        on_clear: app.clear_hk()
                    }
                    search_filter_bar(app.q) {
                        id: "sfb"
                        w: 360, h: 38
                        filters: app.filters
                        on_change: app.set_q(value)
                        on_toggle: app.tog_filter(value)
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        b.set_str("app.date", "2026-12-28");
        b.set_str("app.time", "09:00");
        b.set_str("app.q", "");
        b.set_list("app.opts", vec![]);
        b.set(
            "app.filters",
            UiValue::Tuple(vec![UiValue::String("Rust".into()), UiValue::String("UI".into())]),
        );
        rt.update(0.016, Size::new(800.0, 900.0), &b);
        assert!(std::mem::size_of::<WidgetKind>() <= 64);

        // UnitInput: type "100 + 50 * 2" + Enter -> 200
        let ui = rt.tree.by_id("ui").unwrap();
        rt.set_focus(Some(ui));
        for ch in "100+50*2".chars() {
            rt.on_key(Key::Character(ch.to_string()), KeyState::Pressed, &b);
        }
        let (_, a) = rt.on_key(Key::Enter, KeyState::Pressed, &b);
        assert_eq!(a[0].name, "app.set_w");
        assert_eq!(a[0].arg_f32(0), Some(200.0));

        // HotkeyInput: enter recording mode, press Ctrl+Shift+S
        let hk = rt.tree.by_id("hk").unwrap();
        if let Some(n) = rt.tree.get_mut(hk) {
            if let WidgetKind::HotkeyInput(s) = &mut n.widget {
                s.recording = true;
            }
        }
        rt.set_focus(Some(hk));
        rt.on_modifiers(Modifiers { ctrl: true, shift: true, ..Default::default() });
        let (_, a) = rt.on_key(Key::Character("s".into()), KeyState::Pressed, &b);
        rt.on_modifiers(Modifiers::default());
        assert_eq!(a[0].name, "app.set_hk");
        assert_eq!(a[0].arg_str(0), Some("Ctrl+Shift+S"));

        // MultiSelect: allow_custom Enter adds "custom"
        let ms = rt.tree.by_id("ms").unwrap();
        rt.set_focus(Some(ms));
        for ch in "custom".chars() {
            rt.on_key(Key::Character(ch.to_string()), KeyState::Pressed, &b);
        }
        let (_, a) = rt.on_key(Key::Enter, KeyState::Pressed, &b);
        assert_eq!(a[0].name, "app.set_tags");
        rt.on_key(Key::Escape, KeyState::Pressed, &b);

        // SearchFilterBar: type "abc" -> on_change("abc")
        let sfb = rt.tree.by_id("sfb").unwrap();
        rt.set_focus(Some(sfb));
        let (_, a) = rt.on_key(Key::Character("a".into()), KeyState::Pressed, &b);
        assert_eq!(a[0].name, "app.set_q");
        assert_eq!(a[0].arg_str(0), Some("a"));

        // RangeSlider: drag right edge -> updates max_val near 100
        let rs = rt.tree.by_id("rs").unwrap();
        let rs_r = rt.tree.get(rs).unwrap().rect;
        let (_, a) = rt.on_pointer(
            PointerEvent::pressed(MouseButton::Left, Point::new(rs_r.right() - 12.0, rs_r.center().y)),
            &b,
        );
        assert_eq!(a[0].name, "app.set_range");
    }

    #[test]
    fn batch_b_panels_overlays_menus_and_navigation_work() {
        let src = r#"
            window("BatchB") {
                stack {
                    col {
                        pagination {
                            id: "pg"
                            w: 320, h: 36
                            page: 1, total_pages: 5
                            on_change: app.set_page(value)
                        }
                        wizard_steps {
                            id: "wz"
                            w: 400, h: 60
                            steps: app.steps
                            active_step: 0
                            on_change: app.set_step(value)
                        }
                        path_bar(app.path) {
                            id: "pb"
                            w: 300, h: 36
                            on_change: app.set_path(value)
                        }
                        drawer_panel("Tools") {
                            id: "dp"
                            side: "left"
                            on_toggle: app.tog_dp(value)
                        }
                        drop_zone("Drop here") {
                            id: "dz"
                            w: 240, h: 120
                            accept: "files"
                            on_drop: app.got_file(value)
                        }
                    }
                    alert_dialog("Delete?") {
                        id: "ad"
                        open: app.alert
                        on_confirm: app.confirm_del()
                        on_cancel: app.cancel_del()
                    }
                    radial_menu {
                        id: "rm"
                        open: app.radial
                        items: app.radial_items
                        on_change: app.pick_rad(value)
                        on_close: app.close_rad()
                    }
                    floating_panel("Mini") {
                        id: "fp"
                        open: app.float_open
                        x: 100, y: 100, w: 220, h: 160
                        on_move: app.move_fp(value)
                        on_close: app.close_fp()
                    }
                    notification_stack {
                        id: "ns"
                        items: app.notes
                        on_close: app.close_note(value)
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        b.set_bool("app.alert", false);
        b.set_bool("app.radial", false);
        b.set_bool("app.float_open", true);
        b.set_str("app.path", "src/ui/main.tess");
        b.set("app.steps", UiValue::Tuple(vec![UiValue::String("A".into()), UiValue::String("B".into()), UiValue::String("C".into())]));
        let mut r1 = std::collections::HashMap::new();
        r1.insert("id".into(), UiValue::String("copy".into()));
        r1.insert("label".into(), UiValue::String("Copy".into()));
        let mut r2 = std::collections::HashMap::new();
        r2.insert("id".into(), UiValue::String("paste".into()));
        r2.insert("label".into(), UiValue::String("Paste".into()));
        b.set_list("app.radial_items", vec![r1, r2]);
        let mut n1 = std::collections::HashMap::new();
        n1.insert("id".into(), UiValue::String("n1".into()));
        n1.insert("message".into(), UiValue::String("Saved".into()));
        n1.insert("ttl".into(), UiValue::Number(0.5));
        b.set_list("app.notes", vec![n1]);

        rt.update(0.016, Size::new(900.0, 700.0), &b);
        assert!(std::mem::size_of::<WidgetKind>() <= 64);

        // NotificationStack auto-dismisses after ttl=0.5s
        rt.update(0.6, Size::new(900.0, 700.0), &b);
        if let WidgetKind::NotificationStack(s) = &rt.tree.get(rt.tree.by_id("ns").unwrap()).unwrap().widget {
            assert!(s.items.is_empty(), "notification should auto-dismiss after TTL");
        }

        // AlertDialog confirm click
        b.set_bool("app.alert", true);
        rt.update(0.016, Size::new(900.0, 700.0), &b);
        let (_, conf_r, _) = widgets_overlay::alert_dialog_rects(Size::new(900.0, 700.0), 1.0);
        let (_, a) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, conf_r.center()), &b);
        assert_eq!(a[0].name, "app.confirm_del");
        b.set_bool("app.alert", false);
        rt.update(0.016, Size::new(900.0, 700.0), &b);

        // RadialMenu angle hit-test
        let rm = rt.tree.by_id("rm").unwrap();
        if let Some(n) = rt.tree.get_mut(rm) {
            if let WidgetKind::RadialMenu(s) = &mut n.widget {
                s.open = true;
                s.anchor_pos = Some(Point::new(400.0, 300.0));
                assert_eq!(widgets_overlay::radial_menu_hit_index(s, Point::new(480.0, 300.0)), Some(0));
                assert_eq!(widgets_overlay::radial_menu_hit_index(s, Point::new(320.0, 300.0)), Some(1));
                s.open = false;
            }
        }

        // PathBar edit mode + Enter commit
        let pb = rt.tree.by_id("pb").unwrap();
        rt.set_focus(Some(pb));
        if let Some(n) = rt.tree.get_mut(pb) {
            if let WidgetKind::PathBar(s) = &mut n.widget { s.editing = true; }
        }
        let (_, a) = rt.on_key(Key::Enter, KeyState::Pressed, &b);
        assert_eq!(a[0].name, "app.set_path");
    }

    #[test]
    fn batch_c_virtual_grid_curve_sparkline_node_graph_and_history_work() {
        let src = r#"
            window("BatchC") {
                col {
                    virtual_grid {
                        id: "vg"
                        w: 380, h: 220
                        item_w: 112, item_h: 96
                        items: app.grid_items
                        on_change: app.sel_grid(value)
                    }
                    curve_editor {
                        id: "ce"
                        w: 240, h: 180
                        snap: 0.05
                        grid: true
                        on_change: app.set_curve(value)
                    }
                    sparkline {
                        id: "sp"
                        w: 220, h: 56
                        mode: "area"
                        data: app.series
                    }
                    node_graph {
                        id: "ng"
                        w: 400, h: 220
                        on_connect: app.connected(value)
                    }
                    history_list {
                        id: "hl"
                        w: 240, h: 160
                        items: app.history
                        active_index: 1
                        on_change: app.jump_hist(value)
                    }
                }
            }
        "#;
        let mut rt = TessRuntime::from_source(src).unwrap();
        let mut b = Bindings::new();
        let gitems: Vec<_> = (0..10_000)
            .map(|i| {
                let mut m = std::collections::HashMap::new();
                m.insert("id".into(), UiValue::String(format!("g{i}")));
                m.insert("label".into(), UiValue::String(format!("Tile {i}")));
                m
            })
            .collect();
        b.set_list("app.grid_items", gitems);
        b.set(
            "app.series",
            UiValue::Tuple(vec![UiValue::Number(1.0), UiValue::Number(4.0), UiValue::Number(2.0), UiValue::Number(7.0)]),
        );
        let hitems: Vec<_> = (0..5)
            .map(|i| {
                let mut m = std::collections::HashMap::new();
                m.insert("label".into(), UiValue::String(format!("Step {i}")));
                m
            })
            .collect();
        b.set_list("app.history", hitems);
        rt.update(0.016, Size::new(800.0, 900.0), &b);

        // 1. 10,000-item VirtualGrid spawns constant UiNode count
        assert!(rt.tree.live_node_count() < 12, "VirtualGrid must not spawn 10k UiNodes");
        assert!(std::mem::size_of::<WidgetKind>() <= 64);

        // 2. VirtualGrid hit-test item 0
        let vg = rt.tree.by_id("vg").unwrap();
        let vg_r = rt.tree.get(vg).unwrap().rect;
        let (_, a) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, Point::new(vg_r.x + 24.0, vg_r.y + 24.0)), &b);
        assert_eq!(a[0].name, "app.sel_grid");
        assert_eq!(a[0].arg_str(0), Some("g0"));

        // 3. HistoryList jump to index 0
        let hl = rt.tree.by_id("hl").unwrap();
        let hl_r = rt.tree.get(hl).unwrap().rect;
        let (_, a) = rt.on_pointer(PointerEvent::pressed(MouseButton::Left, Point::new(hl_r.x + 40.0, hl_r.y + 12.0)), &b);
        assert_eq!(a[0].name, "app.jump_hist");
        assert_eq!(a[0].arg_f32(0), Some(0.0));

        // 4. NodeGraph pin connect & delete selected
        let ng = rt.tree.by_id("ng").unwrap();
        if let Some(n) = rt.tree.get_mut(ng) {
            if let WidgetKind::NodeGraph(s) = &mut n.widget {
                s.nodes = vec![
                    GraphNode { id: "a".into(), title: "A".into(), x: 20.0, y: 20.0, w: 120.0, h: 64.0, inputs: vec![], outputs: vec!["out".into()], selected: true },
                    GraphNode { id: "b".into(), title: "B".into(), x: 200.0, y: 20.0, w: 120.0, h: 64.0, inputs: vec!["in".into()], outputs: vec![], selected: false },
                ];
                s.edges.push(GraphEdge { from_node: "a".into(), from_pin: 0, to_node: "b".into(), to_pin: 0 });
            }
        }
        rt.set_focus(Some(ng));
        let (ok, _) = rt.on_key(Key::Delete, KeyState::Pressed, &b);
        assert!(ok);
        if let WidgetKind::NodeGraph(s) = &rt.tree.get(ng).unwrap().widget {
            assert_eq!(s.nodes.len(), 1);
            assert!(s.edges.is_empty());
        }

        // 5. CurveEditor screen<->curve roundtrip
        let ce = rt.tree.by_id("ce").unwrap();
        let ce_r = rt.tree.get(ce).unwrap().rect;
        if let WidgetKind::CurveEditor(s) = &rt.tree.get(ce).unwrap().widget {
            let p = widgets_data::curve_to_screen(ce_r, s, 0.5, 0.5);
            let (cx, cy) = widgets_data::screen_to_curve(ce_r, s, p);
            assert!((cx - 0.5).abs() < 0.06 && (cy - 0.5).abs() < 0.06);
        }
    }

    #[test]
    fn numeric_edit_uses_pointer_click_count() {
        let mut ne = NumericEditState::default();
        assert!(!ne.handle_press("pos_x", 12.5, 1));
        assert!(!ne.is_editing("pos_x"));
        assert!(ne.handle_press("pos_x", 12.5, 2));
        assert!(ne.is_editing("pos_x"));
    }

    #[test]
    fn immediate_mode_spring_animation_states_step_and_settle() {
        let mut btn = ButtonAnimState::new();
        assert!(btn.step(true, false, 0.016));
        for _ in 0..120 {
            btn.step(true, false, 0.016);
        }
        assert!(btn.hover_t() > 0.99);

        let mut seg = SegmentedAnimState::new();
        let seg_r = Rect::new(0.0, 0.0, 300.0, 32.0);
        let _ = seg.step(seg_r, 3, 0, 0.016);
        assert!(seg.step(seg_r, 3, 2, 0.016));
        let (l0, r0) = seg.span().unwrap();
        for _ in 0..120 {
            seg.step(seg_r, 3, 2, 0.016);
        }
        let (l1, r1) = seg.span().unwrap();
        assert!(l1 > l0 && r1 > r0);

        let tabs = vec![
            VerticalIconTab {
                id: "obj".into(),
                icon: "cube".into(),
                tooltip: "Object".into(),
            },
            VerticalIconTab {
                id: "mat".into(),
                icon: "palette".into(),
                tooltip: "Material".into(),
            },
        ];
        let mut vtabs = VerticalTabsAnimState::new();
        let vrect = Rect::new(0.0, 0.0, 42.0, 200.0);
        let _ = vtabs.step(vrect, &tabs, "obj", 0.016);
        assert!(vtabs.step(vrect, &tabs, "mat", 0.016));
        for _ in 0..120 {
            vtabs.step(vrect, &tabs, "mat", 0.016);
        }
        assert!(vtabs.span().unwrap().0 > vrect.y + 30.0);

        let mut acc = AccordionAnimState::new(false);
        assert_eq!(acc.animated_height(100.0), widgets_kit::ACCORDION_HEADER_H);
        assert!(acc.step(true, true, 0.016));
        for _ in 0..120 {
            acc.step(true, true, 0.016);
        }
        assert!(acc.expand_t() > 0.99);
        assert!(acc.animated_height(100.0) > widgets_kit::ACCORDION_HEADER_H + 99.0);

        let dock_root = DockNode::Leaf {
            id: 1,
            tabs: vec![DockTab::new("a", "Viewport"), DockTab::new("b", "Timeline")],
            active: 0,
        };
        let mut dock_anim = DockAnimState::new();
        let dock_rect = Rect::new(0.0, 0.0, 800.0, 500.0);
        assert!(!dock_anim.step(&dock_root, dock_rect, None, 0.016));
        assert!(dock_anim.step(&dock_root, dock_rect, Some((1, DockDropZone::Right)), 0.016));
        assert!(dock_anim.preview_alpha.value > 0.0);
    }

    #[test]
    fn timeline_layout_round_trip_and_interactions() {
        let rect = Rect::new(10.0, 20.0, 900.0, 220.0);
        let dur = 120.0;
        let lo = timeline_layout(rect, dur, 0.0, dur, 3);
        for f in [0.0f32, 15.0, 30.0, 60.0, 95.0, 120.0] {
            let x = lo.frame_to_x(f);
            let round = lo.x_to_frame(x);
            assert!((round - f).abs() < 1e-3, "expected {f}, got {round}");
        }

        let mut tracks = vec![
            TimelineTrack::new(
                "Pos",
                Color::hex(0x6D7AF2),
                vec![
                    tree::KeyframePoint {
                        frame: 10.0,
                        kind: tree::KeyframeKind::Diamond,
                    },
                    tree::KeyframePoint {
                        frame: 50.0,
                        kind: tree::KeyframeKind::Circle,
                    },
                ],
            ),
            TimelineTrack::new(
                "Rot",
                Color::hex(0x2FA378),
                vec![tree::KeyframePoint {
                    frame: 30.0,
                    kind: tree::KeyframeKind::Triangle,
                }],
            ),
        ];

        let mut view = TimelineViewState::new(dur);
        // Transport buttons
        assert_eq!(
            timeline_hit_test_interactive(rect, dur, &tracks, &view, lo.first_btn.center()),
            Some(TimelineHit::JumpFirst)
        );
        assert_eq!(
            timeline_hit_test_interactive(rect, dur, &tracks, &view, lo.prev_key_btn.center()),
            Some(TimelineHit::JumpPrevKey)
        );
        assert_eq!(
            timeline_hit_test_interactive(rect, dur, &tracks, &view, lo.play_btn.center()),
            Some(TimelineHit::TogglePlay)
        );
        assert_eq!(
            timeline_hit_test_interactive(rect, dur, &tracks, &view, lo.next_key_btn.center()),
            Some(TimelineHit::JumpNextKey)
        );
        assert_eq!(
            timeline_hit_test_interactive(rect, dur, &tracks, &view, lo.last_btn.center()),
            Some(TimelineHit::JumpLast)
        );
        assert_eq!(
            timeline_hit_test_interactive(rect, dur, &tracks, &view, lo.auto_key_btn.center()),
            Some(TimelineHit::ToggleAutoKey)
        );

        // Prev / Next keyframe jump
        assert_eq!(view.prev_keyframe(&tracks, 45.0), Some(30.0));
        assert_eq!(view.next_keyframe(&tracks, 12.0), Some(30.0));

        // Zoom & pan
        view.zoom_around(60.0, 0.5, dur);
        assert!((view.view_end - view.view_start - 60.0).abs() < 1e-2);
        view.pan_frames(10.0, dur);
        assert!((view.view_start - 40.0).abs() < 1e-2);

        // Track mute/lock/collapse hit-test
        let icon_y = lo.body_y + (lo.lane_h - 16.0) * 0.5;
        assert_eq!(
            timeline_hit_test_interactive(
                rect,
                dur,
                &tracks,
                &TimelineViewState::new(dur),
                Point::new(lo.track_x - 30.0, icon_y + 8.0),
            ),
            Some(TimelineHit::ToggleTrackMute(0))
        );
        assert_eq!(
            timeline_hit_test_interactive(
                rect,
                dur,
                &tracks,
                &TimelineViewState::new(dur),
                Point::new(lo.track_x - 12.0, icon_y + 8.0),
            ),
            Some(TimelineHit::ToggleTrackLock(0))
        );
        assert_eq!(
            timeline_hit_test_interactive(
                rect,
                dur,
                &tracks,
                &TimelineViewState::new(dur),
                Point::new(lo.inner.x + 10.0, icon_y + 8.0),
            ),
            Some(TimelineHit::ToggleTrackCollapse(0))
        );

        // Keyframe move & delete
        let mut full_view = TimelineViewState::new(dur);
        full_view.selected_keyframes.push((0, 0));
        full_view.move_selected_keyframes(&mut tracks, 5.0, dur);
        assert_eq!(tracks[0].keyframes[0].frame, 15.0);
        let removed = full_view.delete_selected_keyframes(&mut tracks);
        assert_eq!(removed, 1);
        assert_eq!(tracks[0].keyframes.len(), 1);
    }

    #[test]
    fn curve_editor_multichannel_tangents_and_drag_helper() {
        let rect = Rect::new(0.0, 0.0, 320.0, 200.0);
        let mut state = CurveEditorState {
            points: Vec::new(),
            min_x: 0.0,
            max_x: 1.0,
            min_y: 0.0,
            max_y: 1.0,
            snap: 0.0,
            grid: true,
            selected_point: None,
            channels: vec![
                CurveChannel::new(
                    "x",
                    "X",
                    Color::hex(0xE05A5A),
                    vec![CurvePoint::new(0.0, 0.0), CurvePoint::new(1.0, 1.0)],
                ),
                CurveChannel::new(
                    "y",
                    "Y",
                    Color::hex(0x4CB97A),
                    vec![CurvePoint::new(0.0, 1.0), CurvePoint::new(1.0, 0.0)],
                ),
            ],
            active_channel: 0,
            playhead: Some(0.5),
        };

        let mut helper = CurveEditorDragHelper::new();
        // Double-click empty area inserts a point into active channel X
        let mid = curve_to_screen(rect, &state, 0.5, 0.5);
        assert!(helper.on_pointer_down(rect, &mut state, mid, 2));
        assert_eq!(state.channels[0].points.len(), 3);
        assert_eq!(state.selected_point, Some(1));

        // Verify tangent modes
        curve_editor_apply_tangent_mode(&mut state.channels[0].points, 1, TangentMode::Vector);
        assert!((state.channels[0].points[1].in_dx - (-0.5 / 3.0)).abs() < 1e-4);
        curve_editor_apply_tangent_mode(&mut state.channels[0].points, 1, TangentMode::Aligned);
        let pt = state.channels[0].points[1];
        // Aligned handles point in opposite directions
        let dot = pt.in_dx * pt.out_dx + pt.in_dy * pt.out_dy;
        assert!(dot < 0.0);

        // Hit-test channel Y point
        let y0 = curve_to_screen(rect, &state, 0.0, 1.0);
        assert_eq!(
            curve_editor_hit_test(rect, &state, y0),
            Some(CurveHit::ChannelPoint {
                channel: 1,
                point: 0
            })
        );

        // Delete removes selected point from channel X
        assert!(helper.on_key(&mut state, &Key::Delete));
        assert_eq!(state.channels[0].points.len(), 2);
    }

    #[test]
    fn native_menu_bar_submenu_checkmark_and_keyboard_nav() {
        let mut menu = NativeMenuBarState::new(vec![
            MenuBarMenu::new(
                "File",
                vec![
                    MenuItem::action("New", "file.new"),
                    MenuItem::separator(),
                    MenuItem::toggle("Auto Save", "file.autosave", true),
                    MenuItem::submenu(
                        "Export",
                        vec![
                            MenuItem::action(".obj", "export.obj"),
                            MenuItem::action(".glb", "export.glb"),
                        ],
                    ),
                ],
            ),
            MenuBarMenu::new("Edit", vec![MenuItem::action("Undo", "edit.undo")]),
        ]);

        menu.open_menu = Some(0);
        // ArrowDown enters item 0 ("New"), skips separator to item 2 ("Auto Save"), then item 3 ("Export")
        assert_eq!(menu_bar_on_key(&mut menu, &Key::ArrowDown), None);
        assert_eq!(menu.open_path, vec![0]);
        assert_eq!(menu_bar_on_key(&mut menu, &Key::ArrowDown), None);
        assert_eq!(menu.open_path, vec![2]);
        assert_eq!(menu_bar_on_key(&mut menu, &Key::ArrowDown), None);
        assert_eq!(menu.open_path, vec![3]);
        // ArrowRight opens submenu "Export" -> first child ".obj"
        assert_eq!(menu_bar_on_key(&mut menu, &Key::ArrowRight), None);
        assert_eq!(menu.open_path, vec![3, 0]);
        // ArrowDown selects ".glb"
        assert_eq!(menu_bar_on_key(&mut menu, &Key::ArrowDown), None);
        assert_eq!(menu.open_path, vec![3, 1]);
        // Enter activates ".glb" and closes menu
        assert_eq!(
            menu_bar_on_key(&mut menu, &Key::Enter),
            Some("export.glb".to_string())
        );
        assert_eq!(menu.open_menu, None);
    }

    #[test]
    fn dock_tear_off_and_reattach() {
        let mut state = DockSpaceState::new(vec![
            DockTab::new("vp", "Viewport"),
            DockTab::new("ng", "Node Graph"),
        ]);
        let dock_rect = Rect::new(0.0, 0.0, 800.0, 600.0);
        let layout = layout_dock_tree(state.root.as_ref().unwrap(), dock_rect.inset(1.0));
        let ng_tab_center = layout.leaves[0].tab_rects[1].1.center();

        assert_eq!(
            dock_drag_tab_with_tear_off(
                &mut state,
                &layout,
                dock_rect,
                DockDragEvent::Begin(ng_tab_center),
            ),
            DockDragOutcome::Handled
        );

        let detached = match dock_drag_tab_with_tear_off(
            &mut state,
            &layout,
            dock_rect,
            DockDragEvent::Drop(Point::new(1000.0, 50.0)),
        ) {
            DockDragOutcome::TearOff { tab, .. } => tab,
            other => panic!("expected TearOff, got {other:?}"),
        };
        assert_eq!(detached.id, "ng");

        assert!(reattach_tab(&mut state, detached, 1, DockDropZone::Right));
        assert!(matches!(state.root, Some(DockNode::Split { .. })));
    }
}
