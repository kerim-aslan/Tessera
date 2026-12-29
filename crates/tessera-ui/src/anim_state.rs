//! Sparse per-node physics spring animation state.
//!
//! Static nodes (`text`, `spacer`, `divider`, plain containers) allocate ZERO springs.
//! Visual transitions (`VisualAnim`) and widget-specific springs (`ControlAnim`) are allocated
//! on demand only for nodes that actually animate.

use std::collections::HashMap;

use tessera_anim::{Spring, SpringConfig};
use tessera_core::Color;

#[derive(Debug, Clone, Copy)]
pub struct ColorSpring {
    r: Spring,
    g: Spring,
    b: Spring,
    a: Spring,
    initialized: bool,
}

impl ColorSpring {
    pub fn new(config: SpringConfig) -> Self {
        Self {
            r: Spring::new(0.0, config),
            g: Spring::new(0.0, config),
            b: Spring::new(0.0, config),
            a: Spring::new(0.0, config),
            initialized: false,
        }
    }

    pub fn set_config(&mut self, config: SpringConfig) {
        self.r.config = config;
        self.g.config = config;
        self.b.config = config;
        self.a.config = config;
    }

    /// Pure read-only getter for the current interpolated color (falls back before initialization).
    #[inline]
    pub fn current(&self, fallback: Color) -> Color {
        if !self.initialized {
            return fallback;
        }
        Color::rgba(
            self.r.value.clamp(0.0, 1.0),
            self.g.value.clamp(0.0, 1.0),
            self.b.value.clamp(0.0, 1.0),
            self.a.value.clamp(0.0, 1.0),
        )
    }

    pub fn drive(&mut self, target: Color, dt: f32) -> (Color, bool) {
        if !self.initialized {
            self.r.snap(target.r);
            self.g.snap(target.g);
            self.b.snap(target.b);
            self.a.snap(target.a);
            self.initialized = true;
            return (target, false);
        }
        self.r.set_target(target.r);
        self.g.set_target(target.g);
        self.b.set_target(target.b);
        self.a.set_target(target.a);

        let mut moving = false;
        moving |= self.r.step(dt);
        moving |= self.g.step(dt);
        moving |= self.b.step(dt);
        moving |= self.a.step(dt);
        (self.current(target), moving)
    }
}

/// Common visual transition springs — allocated lazily ONLY for interactive/animated nodes.
#[derive(Debug, Clone)]
pub struct VisualAnim {
    pub bg: ColorSpring,
    pub border: ColorSpring,
    pub fg: ColorSpring,
    pub scale: Spring,
    pub offset_y: Spring,
    pub hover_t: Spring,
    pub focus_t: Spring,
    pub enter_x: Spring,
    pub enter_y: Spring,
    pub enter_scale: Spring,
    pub enter_alpha: Spring,
}

impl VisualAnim {
    pub fn new(config: SpringConfig) -> Self {
        Self {
            bg: ColorSpring::new(config),
            border: ColorSpring::new(config),
            fg: ColorSpring::new(config),
            scale: Spring::new(1.0, config),
            offset_y: Spring::new(0.0, config),
            hover_t: Spring::new(0.0, config),
            focus_t: Spring::new(0.0, SpringConfig::new(360.0, 26.0, 1.0)),
            enter_x: Spring::new(34.0, SpringConfig::new(280.0, 22.0, 1.0)),
            enter_y: Spring::new(14.0, SpringConfig::new(280.0, 24.0, 1.0)),
            enter_scale: Spring::new(0.94, SpringConfig::new(300.0, 23.0, 1.0)),
            enter_alpha: Spring::new(0.0, SpringConfig::new(280.0, 24.0, 1.0)),
        }
    }

    pub fn set_config(&mut self, config: SpringConfig) {
        self.bg.set_config(config);
        self.border.set_config(config);
        self.fg.set_config(config);
        self.scale.config = config;
        self.offset_y.config = config;
        self.hover_t.config = config;
    }
}

/// Widget-specific spring state — stored ONLY on widgets that actually need it.
#[derive(Debug, Clone, Default)]
pub enum ControlAnim {
    #[default]
    None,
    Scalar {
        value: Spring,
        init: bool,
    },
    RangeScalar {
        min_val: Spring,
        max_val: Spring,
        init: bool,
    },
    PanelSize {
        size: Spring,
        init: bool,
    },
    Bool {
        toggle: Spring,
        pulse: Spring,
        prev_on: bool,
        init: bool,
    },
    Segmented {
        tab_left: Spring,
        tab_right: Spring,
        init: bool,
    },
    NavRail {
        tab_left: Spring,
        tab_right: Spring,
        width: Spring,
        init: bool,
    },
    Scroll {
        scroll_y: Spring,
    },
    SmoothHeight {
        height: Spring,
        init: bool,
    },
    Overlay {
        progress: Spring,
        init: bool,
    },
    /// Per-row spring Y positions keyed by item ID for smooth drag/swap reordering (`layer_list`).
    LayerOrder {
        y_springs: HashMap<String, Spring>,
    },
}

impl ControlAnim {
    pub fn scalar() -> Self {
        Self::Scalar {
            value: Spring::new(0.0, SpringConfig::new(340.0, 26.0, 1.0)),
            init: false,
        }
    }

    pub fn range_scalar() -> Self {
        Self::RangeScalar {
            min_val: Spring::new(0.25, SpringConfig::new(340.0, 26.0, 1.0)),
            max_val: Spring::new(0.75, SpringConfig::new(340.0, 26.0, 1.0)),
            init: false,
        }
    }

    pub fn panel_size(initial: f32) -> Self {
        Self::PanelSize {
            size: Spring::new(initial, SpringConfig::new(300.0, 26.0, 1.0)),
            init: false,
        }
    }

    pub fn boolean() -> Self {
        Self::Bool {
            toggle: Spring::new(0.0, SpringConfig::new(380.0, 24.0, 1.0)),
            pulse: Spring::new(0.0, SpringConfig::new(180.0, 18.0, 1.0)),
            prev_on: false,
            init: false,
        }
    }

    pub fn segmented() -> Self {
        Self::Segmented {
            tab_left: Spring::new(0.0, SpringConfig::new(300.0, 25.0, 1.0)),
            tab_right: Spring::new(0.0, SpringConfig::new(300.0, 25.0, 1.0)),
            init: false,
        }
    }

    pub fn nav_rail() -> Self {
        Self::NavRail {
            tab_left: Spring::new(0.0, SpringConfig::new(300.0, 25.0, 1.0)),
            tab_right: Spring::new(0.0, SpringConfig::new(300.0, 25.0, 1.0)),
            width: Spring::new(216.0, SpringConfig::new(320.0, 26.0, 1.0)),
            init: false,
        }
    }

    pub fn scroll() -> Self {
        Self::Scroll {
            scroll_y: Spring::new(0.0, SpringConfig::new(240.0, 26.0, 1.0)),
        }
    }

    pub fn smooth_height() -> Self {
        Self::SmoothHeight {
            height: Spring::new(0.0, SpringConfig::new(240.0, 24.0, 1.0)),
            init: false,
        }
    }

    pub fn overlay() -> Self {
        Self::Overlay {
            progress: Spring::new(0.0, SpringConfig::new(340.0, 26.0, 1.0)),
            init: false,
        }
    }

    pub fn layer_order() -> Self {
        Self::LayerOrder {
            y_springs: HashMap::new(),
        }
    }

    /// Drives the container-local tab indicator with fluid elastic lead/trail stretch.
    pub fn drive_tab_indicator(&mut self, target_left: f32, target_right: f32, dt: f32) -> bool {
        let (tab_left, tab_right, init) = match self {
            Self::Segmented {
                tab_left,
                tab_right,
                init,
            }
            | Self::NavRail {
                tab_left,
                tab_right,
                init,
                ..
            } => (tab_left, tab_right, init),
            _ => return false,
        };
        if !*init {
            tab_left.snap(target_left);
            tab_right.snap(target_right);
            *init = true;
            return false;
        }
        let moving_right = target_left > tab_left.value + 0.5;
        let moving_left = target_left < tab_left.value - 0.5;
        let lead_cfg = SpringConfig::new(300.0, 25.0, 1.0);
        let trail_cfg = SpringConfig::new(185.0, 21.0, 1.0);
        if moving_right {
            tab_right.config = lead_cfg;
            tab_left.config = trail_cfg;
        } else if moving_left {
            tab_left.config = lead_cfg;
            tab_right.config = trail_cfg;
        }
        tab_left.set_target(target_left);
        tab_right.set_target(target_right);
        let m1 = tab_left.step(dt);
        let m2 = tab_right.step(dt);
        m1 | m2
    }
}
