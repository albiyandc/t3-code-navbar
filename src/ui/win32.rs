use crate::config::{GlassSurface, TaskbarPosition};
use crate::theme::Rgba;
use std::ffi::c_void;
use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_BORDER_COLOR,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, Shell_NotifyIconW, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA, NIF_ICON,
    NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, DestroyIcon, DestroyMenu,
    FindWindowExW, FindWindowW, GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowRect,
    IsWindowVisible, SetForegroundWindow, TrackPopupMenu, HICON, LR_DEFAULTCOLOR, MF_SEPARATOR,
    MF_STRING, SM_CXSMICON, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP,
};

pub const WM_APP_TRAY: u32 = WM_APP + 201;
pub const TRAY_CMD_TOGGLE: usize = 1001;
pub const TRAY_CMD_REFRESH: usize = 1002;
pub const TRAY_CMD_SETTINGS: usize = 1003;
pub const TRAY_CMD_QUIT: usize = 1004;

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> i32;

pub fn enable_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn window_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

fn call_swca(hwnd: HWND, accent_state: u32, accent_flags: u32, gradient_color: u32) {
    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else {
            return;
        };
        let Some(proc_addr) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else {
            return;
        };
        let func: SetWindowCompositionAttributeFn = std::mem::transmute(proc_addr);
        let mut policy = AccentPolicy {
            accent_state,
            accent_flags,
            gradient_color,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: WCA_ACCENT_POLICY,
            pv_data: &mut policy as *mut _ as *mut c_void,
            cb_data: std::mem::size_of::<AccentPolicy>(),
        };
        let _ = func(hwnd, &mut data);
    }
}

pub fn apply_acrylic(hwnd: HWND, tint: Rgba, glass: GlassSurface, is_light: bool) {
    unsafe {
        let dark_val: i32 = if is_light { 0 } else { 1 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_val as *const _ as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const c_void,
            std::mem::size_of_val(&pref) as u32,
        );
        let no_border = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &no_border as *const _ as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }

    if tint.a == 0xFF || matches!(glass, GlassSurface::Off) {
        call_swca(hwnd, ACCENT_DISABLED, 0, 0);
    } else {
        let color = tint.acrylic_tint(glass);
        call_swca(hwnd, ACCENT_ENABLE_ACRYLICBLURBEHIND, 2, color);
    }
}

/// Applies native Windows 11 rounded corners and shadow with blur explicitly disabled.
pub fn apply_solid_rounded_shell(hwnd: HWND, is_light: bool) {
    unsafe {
        let dark_val: i32 = if is_light { 0 } else { 1 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_val as *const _ as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const c_void,
            std::mem::size_of_val(&pref) as u32,
        );
        let no_border = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &no_border as *const _ as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let margins = MARGINS {
            cxLeftWidth: 0,
            cxRightWidth: 0,
            cyTopHeight: 0,
            cyBottomHeight: 0,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
    call_swca(hwnd, ACCENT_DISABLED, 0, 0);
}

#[derive(Debug, Clone, Copy)]
pub struct AnchorRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    pub hidden: bool,
    pub tray_top: i32,
    pub monitor_work: RECT,
}

pub fn find_primary_taskbar() -> Option<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).ok().filter(|h| !h.0.is_null()) }
}

pub fn compute_taskbar_anchor(
    position: TaskbarPosition,
    logical_w: f32,
    logical_h: f32,
) -> AnchorRect {
    let Some(tray) = find_primary_taskbar() else {
        return AnchorRect {
            x: 8,
            y: 1000,
            w: logical_w.round() as i32,
            h: logical_h.round() as i32,
            scale: 1.0,
            hidden: false,
            tray_top: 992,
            monitor_work: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1032,
            },
        };
    };

    unsafe {
        let scale = window_scale(tray);
        let mut tray_rect = RECT::default();
        let _ = GetWindowRect(tray, &mut tray_rect);

        let monitor = MonitorFromWindow(tray, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(monitor, &mut mi);

        let mut hidden = !IsWindowVisible(tray).as_bool();

        // Detect auto-hide taskbar tucked outside monitor bounds.
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        let state = SHAppBarMessage(ABM_GETSTATE, &mut abd) as u32;
        if (state & ABS_AUTOHIDE) != 0 && tray_rect.top >= mi.rcMonitor.bottom - 4 {
            hidden = true;
        }

        // Hide when a foreground app covers the full monitor containing the taskbar.
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && fg != tray {
            let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
            if fg_mon == monitor {
                let mut fg_rect = RECT::default();
                if GetWindowRect(fg, &mut fg_rect).is_ok()
                    && fg_rect.left <= mi.rcMonitor.left
                    && fg_rect.top <= mi.rcMonitor.top
                    && fg_rect.right >= mi.rcMonitor.right
                    && fg_rect.bottom >= mi.rcMonitor.bottom
                {
                    let mut class_buf = [0u16; 64];
                    let len = windows::Win32::UI::WindowsAndMessaging::GetClassNameW(fg, &mut class_buf);
                    let cls = String::from_utf16_lossy(&class_buf[..len.max(0) as usize]);
                    if cls != "Progman" && cls != "WorkerW" {
                        hidden = true;
                    }
                }
            }
        }

        let w = (logical_w * scale).round() as i32;
        let h = (logical_h * scale).round() as i32;
        let tray_h = (tray_rect.bottom - tray_rect.top).max(h);
        let y = tray_rect.top + (tray_h - h) / 2;
        let edge_pad = (8.0 * scale).round() as i32;

        let x = match position {
            TaskbarPosition::LeftEdge => tray_rect.left + edge_pad,
            TaskbarPosition::RightEdge => {
                let notify = FindWindowExW(tray, HWND::default(), w!("TrayNotifyWnd"), PCWSTR::null())
                    .ok()
                    .filter(|h| !h.0.is_null());
                if let Some(n) = notify {
                    let mut nr = RECT::default();
                    if GetWindowRect(n, &mut nr).is_ok() && nr.left > tray_rect.left + w {
                        nr.left - w - edge_pad
                    } else {
                        tray_rect.right - w - edge_pad
                    }
                } else {
                    tray_rect.right - w - edge_pad
                }
            }
        };

        AnchorRect {
            x,
            y,
            w,
            h,
            scale,
            hidden,
            tray_top: tray_rect.top,
            monitor_work: mi.rcWork,
        }
    }
}

pub fn create_tc_icon_sized(desired_px: i32) -> Option<HICON> {
    let data = crate::installer::APP_ICO_BYTES;
    if data.len() < 6 || &data[0..4] != &[0, 0, 1, 0] {
        return None;
    }
    let count = u16::from_le_bytes([data[4], data[5]]) as usize;
    if data.len() < 6 + count * 16 || count == 0 {
        return None;
    }

    let target = desired_px.max(1);
    let mut best_ge: Option<(i32, &[u8])> = None;
    let mut largest: Option<(i32, &[u8])> = None;

    for i in 0..count {
        let base = 6 + i * 16;
        let width = if data[base] == 0 { 256 } else { data[base] as i32 };
        let size = u32::from_le_bytes(data[base + 8..base + 12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(data[base + 12..base + 16].try_into().ok()?) as usize;
        let end = offset.checked_add(size)?;
        if end > data.len() {
            return None;
        }
        let slice = &data[offset..end];
        if width >= target && best_ge.is_none_or(|(w, _)| width < w) {
            best_ge = Some((width, slice));
        }
        if largest.is_none_or(|(w, _)| width > w) {
            largest = Some((width, slice));
        }
    }

    let (_, entry_bytes) = best_ge.or(largest)?;
    // CreateIconFromResourceEx accepts both raw DIB and PNG-in-ICO directory payloads.
    unsafe {
        CreateIconFromResourceEx(
            entry_bytes,
            true,
            0x0003_0000,
            target,
            target,
            LR_DEFAULTCOLOR,
        )
        .ok()
    }
}

pub fn create_tc_icon() -> Option<HICON> {
    let px = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    create_tc_icon_sized(px)
}

pub struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Option<Self> {
        let icon = create_tc_icon()?;
        let mut tray = Self {
            hwnd,
            icon,
            added: false,
        };
        tray.add();
        Some(tray)
    }

    pub fn add(&mut self) {
        unsafe {
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: WM_APP_TRAY,
                hIcon: self.icon,
                ..Default::default()
            };
            let tip: Vec<u16> = "T3 Code Navbar".encode_utf16().collect();
            for (i, c) in tip.iter().enumerate().take(nid.szTip.len() - 1) {
                nid.szTip[i] = *c;
            }
            self.added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        }
    }

    pub fn show_menu(&self, widget_visible: bool) -> usize {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return 0 };
            let toggle_text = if widget_visible {
                w!("Hide taskbar widget")
            } else {
                w!("Show taskbar widget")
            };
            let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_TOGGLE, toggle_text);
            let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_REFRESH, w!("Refresh quota"));
            let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_SETTINGS, w!("Settings"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_QUIT, w!("Quit"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
            cmd.0 as usize
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            if self.added {
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: self.hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            let _ = DestroyIcon(self.icon);
        }
    }
}

#[allow(dead_code)]
pub fn unused_colorref_guard(_c: COLORREF, _w: WPARAM, _l: LPARAM) {}
