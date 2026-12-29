//! Win32 & DWM native integration for Windows 10/11 custom window chrome.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tessera_core::{Color, HitTestRegion, Point, Size};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmGetColorizationColor, DwmSetWindowAttribute,
    DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DWMWCP_DONOTROUND, DWMWCP_ROUND,
    DWMWCP_ROUNDSMALL,
};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowPlacement, GetWindowRect, IsIconic, IsZoomed, PostMessageW,
    SetWindowPos, ShowWindow, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTCLOSE,
    HTLEFT, HTMAXBUTTON, HTMINBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, NCCALCSIZE_PARAMS,
    SM_CXFRAME, SM_CXPADDEDBORDER, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
    SWP_NOSIZE, SWP_NOZORDER, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, WINDOWPLACEMENT, WM_CLOSE,
    WM_ERASEBKGND, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
};
use winit::window::Window;

use crate::config::{ChromeMode, NativeBorder, SystemBackdrop, WindowConfig, WindowCorners};
use crate::HitTestCallback;

const SUBCLASS_ID: usize = 0x5445_5353; // "TESS"
const DWMWA_COLOR_NONE: u32 = 0xFFFFFFFE;
const DWMWA_COLOR_DEFAULT: u32 = 0xFFFFFFFF;

const DWMSBT_NONE: u32 = 1;
const DWMSBT_MAINWINDOW: u32 = 2; // Mica
const DWMSBT_TRANSIENTWINDOW: u32 = 3; // Acrylic
const DWMSBT_TABBEDWINDOW: u32 = 4; // Mica Alt

const WM_SETTINGCHANGE_MSG: u32 = 0x001A;
const WM_DWMCOLORIZATIONCOLORCHANGED_MSG: u32 = 0x0320;

struct SubclassState {
    hit_test: Arc<RwLock<HitTestCallback>>,
    appearance_version: Arc<AtomicU64>,
}

/// Queries the current Windows 10/11 accent color (`DwmGetColorizationColor`) and
/// Light/Dark app preference (`HKCU\...\Personalize\AppsUseLightTheme`).
pub fn query_system_appearance() -> crate::SystemAppearance {
    let mut accent = Color::hex(0x5B6BBF);
    unsafe {
        let mut colorization: u32 = 0;
        let mut opaque: i32 = 0;
        if DwmGetColorizationColor(&mut colorization, &mut opaque) == 0 {
            let r = ((colorization >> 16) & 0xFF) as u8;
            let g = ((colorization >> 8) & 0xFF) as u8;
            let b = (colorization & 0xFF) as u8;
            accent = Color::from_rgb8(r, g, b);
        }
    }

    let is_dark = read_reg_dword(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
        "AppsUseLightTheme",
    )
    .map(|v| v == 0)
    .unwrap_or(false);

    crate::SystemAppearance { accent, is_dark }
}

fn read_reg_dword(subkey: &str, value: &str) -> Option<u32> {
    let subkey_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let value_w: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            value_w.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut data as *mut u32).cast::<c_void>(),
            &mut size,
        )
    };
    if status == ERROR_SUCCESS {
        Some(data)
    } else {
        None
    }
}

fn hwnd_from_window(window: &Window) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

pub fn attach_window(
    window: &Window,
    config: &WindowConfig,
    hit_test: Arc<RwLock<HitTestCallback>>,
    appearance_version: Arc<AtomicU64>,
) {
    let Some(hwnd) = hwnd_from_window(window) else {
        return;
    };

    set_dark_mode(window, config.dark_mode);
    set_window_corners(window, config.corners);
    set_native_border(window, config.native_border);
    set_system_backdrop(window, config.backdrop, config.chrome);

    if config.chrome == ChromeMode::CustomBorderless {
        unsafe {
            // Keep 1px DWM shadow extension unless backdrop already extended to -1.
            if config.backdrop == SystemBackdrop::None {
                let margins = MARGINS {
                    cxLeftWidth: 1,
                    cxRightWidth: 1,
                    cyTopHeight: 1,
                    cyBottomHeight: 1,
                };
                let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            }

            let state = Box::new(SubclassState {
                hit_test,
                appearance_version,
            });
            let state_ptr = Box::into_raw(state) as usize;
            SetWindowSubclass(hwnd, Some(tessera_subclass_proc), SUBCLASS_ID, state_ptr);

            // Force Windows to trigger WM_NCCALCSIZE immediately.
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

pub fn set_dark_mode(window: &Window, dark: bool) {
    let Some(hwnd) = hwnd_from_window(window) else {
        return;
    };
    let val: i32 = if dark { 1 } else { 0 };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&val as *const i32).cast::<c_void>(),
            std::mem::size_of::<i32>() as u32,
        );
    }
}

/// Returns `true` when Windows 11 DWM forces square (unrounded) corners on this window —
/// i.e. when the window is maximized OR Aero-snapped / docked to a monitor work-area edge.
pub fn is_window_snapped_or_maximized(window: &Window) -> bool {
    let Some(hwnd) = hwnd_from_window(window) else {
        return false;
    };
    unsafe {
        if IsIconic(hwnd) != 0 {
            return false;
        }
        if IsZoomed(hwnd) != 0 {
            return true;
        }

        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return false;
        }

        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() {
            return false;
        }
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            rcWork: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            dwFlags: 0,
        };
        if GetMonitorInfoW(monitor, &mut mi) == 0 {
            return false;
        }

        let work = mi.rcWork;
        let tol = 4i32;
        let touches_left = (rect.left - work.left).abs() <= tol;
        let touches_right = (rect.right - work.right).abs() <= tol;
        let touches_top = (rect.top - work.top).abs() <= tol;
        let touches_bottom = (rect.bottom - work.bottom).abs() <= tol;

        // Spanning full monitor work-area height (left/right/third snap) or full width (top/bottom snap)
        if (touches_top && touches_bottom) || (touches_left && touches_right) {
            return true;
        }

        // Aero-snapped quadrant or custom snap layout: Windows preserves the floating restore rect
        // in `rcNormalPosition` while placing the actual window rect flush against a work-area edge.
        let touches_any_edge = touches_left || touches_right || touches_top || touches_bottom;
        if touches_any_edge {
            let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
            wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(hwnd, &mut wp) != 0 {
                let dx = mi.rcWork.left - mi.rcMonitor.left;
                let dy = mi.rcWork.top - mi.rcMonitor.top;
                let norm = wp.rcNormalPosition;
                let differs = (rect.left - (norm.left + dx)).abs() > tol
                    || (rect.top - (norm.top + dy)).abs() > tol
                    || (rect.right - (norm.right + dx)).abs() > tol
                    || (rect.bottom - (norm.bottom + dy)).abs() > tol;
                if differs {
                    return true;
                }
            }
        }

        false
    }
}

pub fn set_window_corners(window: &Window, corners: WindowCorners) {
    let Some(hwnd) = hwnd_from_window(window) else {
        return;
    };
    let pref = match corners {
        WindowCorners::Default => DWMWCP_DEFAULT,
        WindowCorners::Square => DWMWCP_DONOTROUND,
        WindowCorners::Round => DWMWCP_ROUND,
        WindowCorners::RoundSmall => DWMWCP_ROUNDSMALL,
    };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&pref as *const i32).cast::<c_void>(),
            std::mem::size_of::<i32>() as u32,
        );
    }
}

pub fn set_native_border(window: &Window, border: NativeBorder) {
    let Some(hwnd) = hwnd_from_window(window) else {
        return;
    };
    let val: u32 = match border {
        NativeBorder::Hidden => DWMWA_COLOR_NONE,
        NativeBorder::SystemDefault => DWMWA_COLOR_DEFAULT,
        NativeBorder::Color(c) => c.to_win32_colorref(),
    };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            (&val as *const u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

pub fn set_system_backdrop(window: &Window, backdrop: SystemBackdrop, chrome: ChromeMode) {
    let Some(hwnd) = hwnd_from_window(window) else {
        return;
    };
    let val: u32 = match backdrop {
        SystemBackdrop::None => DWMSBT_NONE,
        SystemBackdrop::Mica => DWMSBT_MAINWINDOW,
        SystemBackdrop::Acrylic => DWMSBT_TRANSIENTWINDOW,
        SystemBackdrop::MicaAlt => DWMSBT_TABBEDWINDOW,
    };
    unsafe {
        let margins = if backdrop != SystemBackdrop::None {
            MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            }
        } else if chrome == ChromeMode::CustomBorderless {
            MARGINS {
                cxLeftWidth: 1,
                cxRightWidth: 1,
                cyTopHeight: 1,
                cyBottomHeight: 1,
            }
        } else {
            MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 0,
                cyBottomHeight: 0,
            }
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            (&val as *const u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

unsafe extern "system" fn tessera_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass_id: usize,
    ref_data: usize,
) -> LRESULT {
    match msg {
        WM_NCCALCSIZE if wparam != 0 => unsafe {
            // Strip 100% of native non-client chrome. When maximized, inset by the OS
            // frame thickness so the window aligns cleanly with the monitor work area.
            if IsZoomed(hwnd) != 0 {
                let params = &mut *(lparam as *mut NCCALCSIZE_PARAMS);
                let dpi = GetDpiForWindow(hwnd).max(96);
                let frame = GetSystemMetricsForDpi(SM_CXFRAME, dpi)
                    + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                params.rgrc[0].left += frame;
                params.rgrc[0].top += frame;
                params.rgrc[0].right -= frame;
                params.rgrc[0].bottom -= frame;
            }
            0
        },

        WM_ERASEBKGND => 1,

        WM_NCHITTEST => unsafe {
            let state = &*(ref_data as *const SubclassState);
            let screen_x = (lparam & 0xFFFF) as i16 as i32;
            let screen_y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT {
                x: screen_x,
                y: screen_y,
            };
            let _ = ScreenToClient(hwnd, &mut pt);

            let mut rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let _ = GetClientRect(hwnd, &mut rect);

            let dpi = GetDpiForWindow(hwnd).max(96) as f32;
            let scale = dpi / 96.0;
            let logical_pos = Point::new(pt.x as f32 / scale, pt.y as f32 / scale);
            let logical_size = Size::new(
                (rect.right - rect.left) as f32 / scale,
                (rect.bottom - rect.top) as f32 / scale,
            );
            let maximized = IsZoomed(hwnd) != 0;

            let region = if let Ok(cb) = state.hit_test.read() {
                cb(logical_pos, logical_size, maximized)
            } else {
                HitTestRegion::Client
            };

            match region {
                HitTestRegion::Client => HTCLIENT as LRESULT,
                HitTestRegion::Caption => HTCAPTION as LRESULT,
                HitTestRegion::MinimizeButton => HTMINBUTTON as LRESULT,
                HitTestRegion::MaximizeButton => HTMAXBUTTON as LRESULT,
                HitTestRegion::CloseButton => HTCLOSE as LRESULT,
                HitTestRegion::ResizeNorth => HTTOP as LRESULT,
                HitTestRegion::ResizeSouth => HTBOTTOM as LRESULT,
                HitTestRegion::ResizeEast => HTRIGHT as LRESULT,
                HitTestRegion::ResizeWest => HTLEFT as LRESULT,
                HitTestRegion::ResizeNorthWest => HTTOPLEFT as LRESULT,
                HitTestRegion::ResizeNorthEast => HTTOPRIGHT as LRESULT,
                HitTestRegion::ResizeSouthWest => HTBOTTOMLEFT as LRESULT,
                HitTestRegion::ResizeSouthEast => HTBOTTOMRIGHT as LRESULT,
            }
        },

        // Prevent DefWindowProc from painting legacy classic caption buttons on press.
        WM_NCLBUTTONDOWN
            if wparam == HTMINBUTTON as WPARAM
                || wparam == HTMAXBUTTON as WPARAM
                || wparam == HTCLOSE as WPARAM =>
        {
            0
        }

        WM_NCLBUTTONUP => unsafe {
            if wparam == HTMINBUTTON as WPARAM {
                ShowWindow(hwnd, SW_MINIMIZE);
                return 0;
            } else if wparam == HTMAXBUTTON as WPARAM {
                if IsZoomed(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                } else {
                    ShowWindow(hwnd, SW_MAXIMIZE);
                }
                return 0;
            } else if wparam == HTCLOSE as WPARAM {
                let _ = PostMessageW(hwnd, WM_CLOSE, 0, 0);
                return 0;
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        },

        WM_DWMCOLORIZATIONCOLORCHANGED_MSG | WM_SETTINGCHANGE_MSG => unsafe {
            let state = &*(ref_data as *const SubclassState);
            state.appearance_version.fetch_add(1, Ordering::Relaxed);
            DefSubclassProc(hwnd, msg, wparam, lparam)
        },

        WM_NCDESTROY => unsafe {
            let _ = RemoveWindowSubclass(hwnd, Some(tessera_subclass_proc), subclass_id);
            if ref_data != 0 {
                let _ = Box::from_raw(ref_data as *mut SubclassState);
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        },

        _ => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
    }
}

const CF_UNICODETEXT_FMT: u32 = 13;

/// Reads UTF-8 text from the Windows clipboard (`CF_UNICODETEXT`).
pub fn get_clipboard_text() -> Option<String> {
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let handle = GetClipboardData(CF_UNICODETEXT_FMT);
        let result = if handle.is_null() {
            None
        } else {
            let ptr = GlobalLock(handle) as *const u16;
            if ptr.is_null() {
                None
            } else {
                let mut len = 0usize;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                let text = String::from_utf16_lossy(slice);
                GlobalUnlock(handle);
                Some(text)
            }
        };
        CloseClipboard();
        result
    }
}

/// Writes UTF-8 text to the Windows clipboard (`CF_UNICODETEXT`).
pub fn set_clipboard_text(text: &str) {
    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = utf16.len() * std::mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return;
        }
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if !mem.is_null() {
            let dst = GlobalLock(mem) as *mut u16;
            if !dst.is_null() {
                std::ptr::copy_nonoverlapping(utf16.as_ptr(), dst, utf16.len());
                GlobalUnlock(mem);
                if SetClipboardData(CF_UNICODETEXT_FMT, mem).is_null() {
                    // Ownership not transferred; nothing safe to call without GlobalFree feature
                }
            }
        }
        CloseClipboard();
    }
}
