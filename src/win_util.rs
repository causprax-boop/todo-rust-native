//! Native Windows helpers for reliable show/hide/quit of hidden tray windows
//! and single-instance wake-up (avoids eframe/winit viewport deadlock on SW_HIDE).

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, IsIconic, IsZoomed, PostMessageW, SetForegroundWindow, SetWindowPos,
        ShowWindow, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SW_HIDE,
        SW_RESTORE, SW_SHOW, WM_CLOSE,
    };

    const MUTEX_NAME: &str = "Local\\RustTodoSingleInstance\0";
    const WAKE_EVENT_NAME: &str = "Local\\RustTodoWakeEvent\0";

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    pub struct SingleInstanceGuard {
        _mutex: HANDLE,
        wake_event: HANDLE,
    }

    // Win32 handles can safely be sent to the background watcher thread.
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

    /// Returns `Some(guard)` for the primary instance, or `None` if another instance
    /// is already running (signaling it to restore its window if `signal_existing` is true).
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

    /// Resize the Win32 window immediately (unless maximized), scaled by DPI and clamped to screen.
    pub fn set_window_size(hwnd: isize, logical_w: f32, logical_h: f32, pixels_per_point: f32) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let h = hwnd as _;
            if IsZoomed(h) != 0 {
                return;
            }
            let screen_w = (GetSystemMetrics(SM_CXSCREEN) - 40).max(480);
            let screen_h = (GetSystemMetrics(SM_CYSCREEN) - 80).max(520);
            let scale = pixels_per_point.clamp(0.75, 4.0);
            let w = ((logical_w * scale).round() as i32).clamp(440, screen_w);
            let h_px = ((logical_h * scale).round() as i32).clamp(480, screen_h);
            SetWindowPos(
                h,
                std::ptr::null_mut(),
                0,
                0,
                w,
                h_px,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Registers a per-user AppUserModelID under HKCU\Software\Classes\AppUserModelId\<aumid>
    /// so Windows toast notifications display "Tasks" and our app icon instead of PowerShell.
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
}

#[cfg(not(windows))]
mod imp {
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
    pub fn set_window_size(_hwnd: isize, _w: f32, _h: f32, _ppp: f32) {}
    pub fn register_app_user_model_id(_aumid: &str, _display_name: &str, _icon_path: &str) {}
}

pub use imp::{
    acquire_single_instance, hide_to_tray, poll_wake_event, register_app_user_model_id,
    request_close, set_window_size, show_and_focus, SingleInstanceGuard,
};
