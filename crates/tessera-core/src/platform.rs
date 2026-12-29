//! Platform abstraction traits so `tessera-ui` stays free of Win32 / OS windowing types.

use std::sync::{Arc, Mutex};

use crate::{CursorIcon, Size};

/// Platform-agnostic clipboard access (UTF-8 text).
///
/// Production builds use `tessera_window::SystemClipboard`; headless tests and
/// non-Windows targets can use `MemoryClipboard`.
pub trait ClipboardProvider: Send + Sync {
    fn get_text(&self) -> Option<String>;
    fn set_text(&self, text: &str);
}

/// In-memory clipboard implementation for tests, sandboxes, and fallback targets.
#[derive(Debug, Default)]
pub struct MemoryClipboard {
    text: Mutex<String>,
}

impl MemoryClipboard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_text(text: impl Into<String>) -> Self {
        Self {
            text: Mutex::new(text.into()),
        }
    }
}

impl ClipboardProvider for MemoryClipboard {
    fn get_text(&self) -> Option<String> {
        let guard = self.text.lock().ok()?;
        if guard.is_empty() {
            None
        } else {
            Some(guard.clone())
        }
    }

    fn set_text(&self, text: &str) {
        if let Ok(mut guard) = self.text.lock() {
            guard.clear();
            guard.push_str(text);
        }
    }
}

/// Clean platform window boundary implemented by `tessera_window::WindowController`.
///
/// Prevents OS-specific window handles or Win32 types from leaking into `tessera-ui`.
pub trait PlatformWindow: Send + Sync {
    fn set_cursor(&self, cursor: CursorIcon);
    fn set_title(&self, title: &str);
    fn minimize(&self);
    fn is_maximized(&self) -> bool;
    fn set_maximized(&self, maximized: bool);
    fn toggle_maximize(&self) {
        self.set_maximized(!self.is_maximized());
    }
    fn start_drag(&self);
    fn scale_factor(&self) -> f32;
    fn logical_size(&self) -> Size;
    fn request_redraw(&self);
    fn clipboard(&self) -> Arc<dyn ClipboardProvider>;
}
