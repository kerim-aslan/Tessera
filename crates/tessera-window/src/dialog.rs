//! Native OS file and folder picker dialogs.
//!
//! Uses Win32 common dialogs on Windows and `zenity` on Linux/Unix.

use std::path::PathBuf;

/// File extension filter entry for [`open_file_dialog`] and [`save_file_dialog`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileFilter<'a> {
    pub name: &'a str,
    /// Extensions without leading dots (e.g. `&["glb", "gltf", "obj"]`).
    pub extensions: &'a [&'a str],
}

impl<'a> FileFilter<'a> {
    pub const fn new(name: &'a str, extensions: &'a [&'a str]) -> Self {
        Self { name, extensions }
    }
}

/// Opens a native single-file selection dialog. Returns `None` if cancelled or unsupported.
pub fn open_file_dialog(title: &str, filters: &[FileFilter<'_>]) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        win32_open_save_dialog(title, None, filters, false)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        zenity_file_dialog(title, None, filters, false, false)
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = (title, filters);
        None
    }
}

/// Opens a native save-file dialog pre-filled with `default_name`.
pub fn save_file_dialog(
    title: &str,
    default_name: &str,
    filters: &[FileFilter<'_>],
) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        win32_open_save_dialog(title, Some(default_name), filters, true)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        zenity_file_dialog(title, Some(default_name), filters, true, false)
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = (title, default_name, filters);
        None
    }
}

/// Opens a native folder selection dialog.
pub fn pick_folder_dialog(title: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        win32_pick_folder_dialog(title)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        zenity_file_dialog(title, None, &[], false, true)
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = title;
        None
    }
}

#[cfg(windows)]
fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn build_win32_filter(filters: &[FileFilter<'_>]) -> Vec<u16> {
    let mut out = Vec::new();
    if filters.is_empty() {
        out.extend("All Files (*.*)".encode_utf16());
        out.push(0);
        out.extend("*.*".encode_utf16());
        out.push(0);
    } else {
        for f in filters {
            let pattern = if f.extensions.is_empty() {
                "*.*".to_string()
            } else {
                f.extensions
                    .iter()
                    .map(|e| format!("*.{}", e.trim_start_matches('.')))
                    .collect::<Vec<_>>()
                    .join(";")
            };
            let label = format!("{} ({})", f.name, pattern);
            out.extend(label.encode_utf16());
            out.push(0);
            out.extend(pattern.encode_utf16());
            out.push(0);
        }
    }
    out.push(0);
    out
}

#[cfg(windows)]
#[repr(C)]
struct OpenFileNameW {
    l_struct_size: u32,
    hwnd_owner: *mut std::ffi::c_void,
    h_instance: *mut std::ffi::c_void,
    lpstr_filter: *const u16,
    lpstr_custom_filter: *mut u16,
    n_max_cust_filter: u32,
    n_filter_index: u32,
    lpstr_file: *mut u16,
    n_max_file: u32,
    lpstr_file_title: *mut u16,
    n_max_file_title: u32,
    lpstr_initial_dir: *const u16,
    lpstr_title: *const u16,
    flags: u32,
    n_file_offset: u16,
    n_file_extension: u16,
    lpstr_def_ext: *const u16,
    l_cust_data: isize,
    lpfn_hook: *mut std::ffi::c_void,
    lp_template_name: *const u16,
    pv_reserved: *mut std::ffi::c_void,
    dw_reserved: u32,
    flags_ex: u32,
}

#[cfg(windows)]
#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
    fn GetSaveFileNameW(ofn: *mut OpenFileNameW) -> i32;
}

#[cfg(windows)]
fn win32_open_save_dialog(
    title: &str,
    default_name: Option<&str>,
    filters: &[FileFilter<'_>],
    save: bool,
) -> Option<PathBuf> {
    const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;

    let mut file_buf = vec![0u16; 32_768];
    if let Some(name) = default_name {
        let wide: Vec<u16> = name.encode_utf16().collect();
        let copy_len = wide.len().min(file_buf.len() - 1);
        file_buf[..copy_len].copy_from_slice(&wide[..copy_len]);
    }
    let title_w = to_wide_nul(title);
    let filter_w = build_win32_filter(filters);
    let def_ext_w = filters
        .first()
        .and_then(|f| f.extensions.first())
        .map(|e| to_wide_nul(e.trim_start_matches('.')));

    let mut ofn = OpenFileNameW {
        l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        hwnd_owner: std::ptr::null_mut(),
        h_instance: std::ptr::null_mut(),
        lpstr_filter: filter_w.as_ptr(),
        lpstr_custom_filter: std::ptr::null_mut(),
        n_max_cust_filter: 0,
        n_filter_index: 1,
        lpstr_file: file_buf.as_mut_ptr(),
        n_max_file: file_buf.len() as u32,
        lpstr_file_title: std::ptr::null_mut(),
        n_max_file_title: 0,
        lpstr_initial_dir: std::ptr::null(),
        lpstr_title: title_w.as_ptr(),
        flags: if save {
            OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
        } else {
            OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
        },
        n_file_offset: 0,
        n_file_extension: 0,
        lpstr_def_ext: def_ext_w
            .as_ref()
            .map(|v| v.as_ptr())
            .unwrap_or(std::ptr::null()),
        l_cust_data: 0,
        lpfn_hook: std::ptr::null_mut(),
        lp_template_name: std::ptr::null(),
        pv_reserved: std::ptr::null_mut(),
        dw_reserved: 0,
        flags_ex: 0,
    };

    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut ofn)
        } else {
            GetOpenFileNameW(&mut ofn)
        }
    };
    if ok == 0 {
        return None;
    }
    let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
    let path = String::from_utf16_lossy(&file_buf[..len]);
    (!path.is_empty()).then(|| PathBuf::from(path))
}

#[cfg(windows)]
#[repr(C)]
struct BrowseInfoW {
    hwnd_owner: *mut std::ffi::c_void,
    pidl_root: *const std::ffi::c_void,
    psz_display_name: *mut u16,
    lpsz_title: *const u16,
    ul_flags: u32,
    lpfn: *const std::ffi::c_void,
    l_param: isize,
    i_image: i32,
}

#[cfg(windows)]
#[link(name = "shell32")]
unsafe extern "system" {
    fn SHBrowseForFolderW(bi: *mut BrowseInfoW) -> *mut std::ffi::c_void;
    fn SHGetPathFromIDListW(pidl: *const std::ffi::c_void, path: *mut u16) -> i32;
}

#[cfg(windows)]
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(pv: *mut std::ffi::c_void);
}

#[cfg(windows)]
fn win32_pick_folder_dialog(title: &str) -> Option<PathBuf> {
    const BIF_RETURNONLYFSDIRS: u32 = 0x0001;
    const BIF_NEWDIALOGSTYLE: u32 = 0x0040;

    let title_w = to_wide_nul(title);
    let mut display = [0u16; 260];
    let mut bi = BrowseInfoW {
        hwnd_owner: std::ptr::null_mut(),
        pidl_root: std::ptr::null(),
        psz_display_name: display.as_mut_ptr(),
        lpsz_title: title_w.as_ptr(),
        ul_flags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        lpfn: std::ptr::null(),
        l_param: 0,
        i_image: 0,
    };
    let pidl = unsafe { SHBrowseForFolderW(&mut bi) };
    if pidl.is_null() {
        return None;
    }
    let mut path_buf = [0u16; 32_768];
    let ok = unsafe { SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) };
    unsafe { CoTaskMemFree(pidl) };
    if ok == 0 {
        return None;
    }
    let len = path_buf.iter().position(|&c| c == 0).unwrap_or(path_buf.len());
    let path = String::from_utf16_lossy(&path_buf[..len]);
    (!path.is_empty()).then(|| PathBuf::from(path))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn zenity_file_dialog(
    title: &str,
    default_name: Option<&str>,
    filters: &[FileFilter<'_>],
    save: bool,
    directory: bool,
) -> Option<PathBuf> {
    let mut cmd = std::process::Command::new("zenity");
    cmd.arg("--file-selection").arg(format!("--title={title}"));
    if directory {
        cmd.arg("--directory");
    } else if save {
        cmd.arg("--save").arg("--confirm-overwrite");
        if let Some(name) = default_name {
            cmd.arg(format!("--filename={name}"));
        }
    }
    for f in filters {
        let pats = f
            .extensions
            .iter()
            .map(|e| format!("*.{}", e.trim_start_matches('.')))
            .collect::<Vec<_>>()
            .join(" ");
        if !pats.is_empty() {
            cmd.arg(format!("--file-filter={} | {}", f.name, pats));
        }
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!path.is_empty()).then(|| PathBuf::from(path))
}
