//! Native Windows helpers for reliable tray show/hide/quit, single-instance wake,
//! taskbar AUMID identity, always-on-top mini mode, window sizing, and Ctrl+Shift+Space hotkey.

#[cfg(windows)]
mod imp {
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
    };
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    };
    use windows_sys::Win32::UI::Shell::{SetCurrentProcessExplicitAppUserModelID, ShellExecuteW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, IsIconic, IsWindowVisible, PeekMessageW, PostMessageW,
        SetForegroundWindow, SetWindowPos, ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST, MSG,
        PM_REMOVE, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, WM_CLOSE, WM_HOTKEY,
    };

    const MUTEX_NAME: &str = "Local\\RustTodoSingleInstance\0";
    const WAKE_EVENT_NAME: &str = "Local\\RustTodoWakeEvent\0";
    const HOTKEY_ID: i32 = 1;
    const VK_SPACE: u32 = 0x20;

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    pub struct SingleInstanceGuard {
        _mutex: HANDLE,
        wake_event: HANDLE,
    }

    unsafe impl Send for SingleInstanceGuard {}

    impl SingleInstanceGuard {
        pub fn wake_event_raw(&self) -> isize {
            self.wake_event as isize
        }
    }

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            unsafe {
                if !self.wake_event.is_null() {
                    CloseHandle(self.wake_event);
                }
                if !self._mutex.is_null() {
                    CloseHandle(self._mutex);
                }
            }
        }
    }

    pub fn acquire_single_instance(signal_existing: bool) -> Option<SingleInstanceGuard> {
        let mutex_w = to_wide(MUTEX_NAME);
        let event_w = to_wide(WAKE_EVENT_NAME);
        unsafe {
            let mutex = CreateMutexW(std::ptr::null(), 0, mutex_w.as_ptr());
            let already_running = !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS;
            if already_running {
                CloseHandle(mutex);
                if signal_existing {
                    let ev = OpenEventW(EVENT_MODIFY_STATE, 0, event_w.as_ptr());
                    if !ev.is_null() {
                        SetEvent(ev);
                        CloseHandle(ev);
                    }
                }
                return None;
            }
            let wake_event = CreateEventW(std::ptr::null(), 0, 0, event_w.as_ptr());
            Some(SingleInstanceGuard {
                _mutex: mutex,
                wake_event,
            })
        }
    }

    pub fn poll_wake_event(wake_event_raw: isize) -> bool {
        if wake_event_raw == 0 {
            return false;
        }
        unsafe { WaitForSingleObject(wake_event_raw as HANDLE, 0) == 0 }
    }

    pub fn show_and_focus(hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let h = hwnd as _;
            ShowWindow(h, SW_SHOW);
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            SetForegroundWindow(h);
        }
    }

    pub fn hide_to_tray(hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            ShowWindow(hwnd as _, SW_HIDE);
        }
    }

    pub fn request_close(hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            PostMessageW(hwnd as _, WM_CLOSE, 0, 0);
        }
    }

    pub fn request_close_wake(hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let h = hwnd as _;
            if IsWindowVisible(h) == 0 {
                ShowWindow(h, SW_SHOWNOACTIVATE);
            }
            PostMessageW(h, WM_CLOSE, 0, 0);
        }
    }

    pub fn set_window_size(hwnd: isize, logical_w: f32, logical_h: f32, pixels_per_point: f32) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let screen_w = (GetSystemMetrics(SM_CXSCREEN) - 40).max(320);
            let screen_h = (GetSystemMetrics(SM_CYSCREEN) - 80).max(260);
            let scale = pixels_per_point.clamp(0.75, 4.0);
            let w = ((logical_w * scale).round() as i32).clamp(280, screen_w);
            let h_px = ((logical_h * scale).round() as i32).clamp(220, screen_h);
            SetWindowPos(
                hwnd as _,
                std::ptr::null_mut(),
                0,
                0,
                w,
                h_px,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    pub fn set_always_on_top(hwnd: isize, on_top: bool) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let insert_after = if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
            SetWindowPos(
                hwnd as _,
                insert_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn set_process_app_id(aumid: &str) {
        let w = to_wide(&format!("{aumid}\0"));
        unsafe {
            let _ = SetCurrentProcessExplicitAppUserModelID(w.as_ptr());
        }
    }

    pub fn register_app_user_model_id(aumid: &str, display_name: &str, icon_path: &str) {
        let subkey_w = to_wide(&format!("Software\\Classes\\AppUserModelId\\{aumid}\0"));
        let mut hkey: HKEY = std::ptr::null_mut();
        unsafe {
            let status = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                std::ptr::null_mut(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut hkey,
                std::ptr::null_mut(),
            );
            if status != 0 || hkey.is_null() {
                return;
            }

            let set_sz = |name: &str, value: &str| {
                let name_w = to_wide(&format!("{name}\0"));
                let val_w = to_wide(&format!("{value}\0"));
                RegSetValueExW(
                    hkey,
                    name_w.as_ptr(),
                    0,
                    REG_SZ,
                    val_w.as_ptr() as *const u8,
                    (val_w.len() * 2) as u32,
                );
            };

            set_sz("DisplayName", display_name);
            if !icon_path.is_empty() {
                set_sz("IconUri", icon_path);
            }
            set_sz("IconBackgroundColor", "FF1A73E8");

            let show_name = to_wide("ShowInSettings\0");
            let show_val: u32 = 1;
            RegSetValueExW(
                hkey,
                show_name.as_ptr(),
                0,
                REG_DWORD,
                &show_val as *const u32 as *const u8,
                std::mem::size_of::<u32>() as u32,
            );

            RegCloseKey(hkey);
        }
    }

    /// Registers global hotkey `Ctrl + Shift + Space` on a lightweight thread and invokes `on_press`.
    pub fn spawn_global_hotkey_listener(
        stop: Arc<AtomicBool>,
        on_press: impl Fn() + Send + 'static,
    ) {
        thread::spawn(move || unsafe {
            let mods = MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT;
            if RegisterHotKey(std::ptr::null_mut(), HOTKEY_ID, mods, VK_SPACE) == 0 {
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while !stop.load(Ordering::Relaxed) {
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_HOTKEY && msg.wParam as i32 == HOTKEY_ID {
                        on_press();
                    }
                }
                thread::sleep(Duration::from_millis(60));
            }
            UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
        });
    }

    pub fn open_url_or_file(target: &str) {
        let op = to_wide("open\0");
        let file = to_wide(&format!("{target}\0"));
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOW,
            );
        }
    }

    pub fn pick_image_file(owner_hwnd: isize) -> Option<PathBuf> {
        let filter = to_wide(
            "Images (*.png;*.jpg;*.jpeg;*.webp;*.gif;*.bmp)\0*.png;*.jpg;*.jpeg;*.webp;*.gif;*.bmp\0All Files (*.*)\0*.*\0\0",
        );
        let title = to_wide("Select image to attach\0");
        let mut buf: Vec<u16> = vec![0; 1024];
        unsafe {
            let mut ofn: OPENFILENAMEW = std::mem::zeroed();
            ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
            ofn.hwndOwner = owner_hwnd as _;
            ofn.lpstrFilter = filter.as_ptr();
            ofn.lpstrFile = buf.as_mut_ptr();
            ofn.nMaxFile = buf.len() as u32;
            ofn.lpstrTitle = title.as_ptr();
            ofn.Flags = OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;
            if GetOpenFileNameW(&mut ofn) != 0 {
                let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                if len > 0 {
                    return Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
                }
            }
        }
        None
    }

    /// Downloads a YouTube thumbnail quietly into cache dir using built-in `curl.exe`.
    pub fn download_file_quiet(url: &str, dest: &std::path::Path) -> bool {
        if !url.starts_with("https://") {
            return false;
        }
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = dest.with_extension("jpg.part");
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let ok = Command::new("curl.exe")
            .args(["-fsSL", "--proto", "=https", "--max-time", "8", "-o"])
            .arg(&tmp)
            .arg(url)
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .is_ok_and(|s| s.success());
        if ok && tmp.exists() {
            if std::fs::rename(&tmp, dest).is_err() {
                let _ = std::fs::remove_file(dest);
                return std::fs::rename(&tmp, dest).is_ok();
            }
            return true;
        }
        let _ = std::fs::remove_file(&tmp);
        false
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    pub struct SingleInstanceGuard;
    impl SingleInstanceGuard {
        pub fn wake_event_raw(&self) -> isize {
            0
        }
    }
    pub fn acquire_single_instance(_signal_existing: bool) -> Option<SingleInstanceGuard> {
        Some(SingleInstanceGuard)
    }
    pub fn poll_wake_event(_wake_event_raw: isize) -> bool {
        false
    }
    pub fn show_and_focus(_hwnd: isize) {}
    pub fn hide_to_tray(_hwnd: isize) {}
    pub fn request_close(_hwnd: isize) {}
    pub fn request_close_wake(_hwnd: isize) {}
    pub fn set_window_size(_hwnd: isize, _w: f32, _h: f32, _ppp: f32) {}
    pub fn set_always_on_top(_hwnd: isize, _on_top: bool) {}
    pub fn set_process_app_id(_aumid: &str) {}
    pub fn register_app_user_model_id(_aumid: &str, _display_name: &str, _icon_path: &str) {}
    pub fn spawn_global_hotkey_listener(
        _stop: Arc<AtomicBool>,
        _on_press: impl Fn() + Send + 'static,
    ) {
    }
    pub fn open_url_or_file(_target: &str) {}
    pub fn pick_image_file(_owner_hwnd: isize) -> Option<PathBuf> {
        None
    }
    pub fn download_file_quiet(_url: &str, _dest: &std::path::Path) -> bool {
        false
    }
}

pub use imp::{
    acquire_single_instance, download_file_quiet, hide_to_tray, open_url_or_file, pick_image_file,
    poll_wake_event, register_app_user_model_id, request_close, request_close_wake,
    set_always_on_top, set_process_app_id, set_window_size, show_and_focus,
    spawn_global_hotkey_listener, SingleInstanceGuard,
};
