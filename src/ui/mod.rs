pub mod d2d;
pub mod flyout;
pub mod settings;
pub mod taskbar;
pub mod win32;

use crate::config::{GlassSurface, LayoutMode, ProviderId, Settings, ThemeMode};
use crate::data::tasks::open_t3_code;
use crate::data::{demo_app_data, AppData, DataWorker, DemoState, WorkerCommand, WM_APP_DATA_UPDATED};
use crate::theme::ThemePalette;
use d2d::{d2d_color_clear_transparent, Canvas, DibSurface, GfxContext};
use flyout::{FlyoutAction, FlyoutLayout, FLYOUT_WIDTH};
use settings::{RowId, SettingsLayout, WinBtn, CONTENT_HEIGHT, SETTINGS_WIDTH, TITLEBAR_H};
use std::cell::RefCell;
use std::path::Path;
use std::time::Instant;
use taskbar::{TaskbarHit, TaskbarLayout, TASKBAR_HEIGHT};
use windows::core::{w, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, ScreenToClient, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_LEFT,
    VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, IsZoomed, LoadCursorW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SendMessageW, SetCursor, SetForegroundWindow, SetTimer, SetWindowPos,
    ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, HICON, HTBOTTOM, HTBOTTOMLEFT,
    HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
    HWND_TOPMOST, ICON_BIG, ICON_SMALL, IDC_ARROW, IDC_HAND, MSG, SM_CXICON, SM_CXSCREEN,
    SM_CXSMICON, SM_CYSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE,
    SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, WM_ACTIVATE, WM_CLOSE,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCPAINT, WM_PAINT, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SETFOCUS, WM_SETICON, WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME,
};
use win32::{
    apply_acrylic, apply_solid_rounded_shell, compute_taskbar_anchor, create_tc_icon_sized,
    window_scale, TrayIcon, TRAY_CMD_QUIT, TRAY_CMD_REFRESH, TRAY_CMD_SETTINGS, TRAY_CMD_TOGGLE,
    WM_APP_TRAY,
};

const TIMER_ANCHOR_ID: usize = 1;
const WM_MOUSELEAVE_FLAG: u32 = 0x02A3;

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&AppState) -> R) -> Option<R> {
    APP.with(|cell| {
        let borrow = cell.try_borrow().ok()?;
        let app = borrow.as_ref()?;
        Some(f(app))
    })
}

fn with_app_mut<R>(f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
    APP.with(|cell| {
        let mut borrow = cell.try_borrow_mut().ok()?;
        let app = borrow.as_mut()?;
        Some(f(app))
    })
}

struct AppState {
    gfx: GfxContext,
    settings: Settings,
    data: AppData,
    worker: DataWorker,
    taskbar_created_msg: u32,
    tray: Option<TrayIcon>,
    settings_icon_big: Option<HICON>,
    settings_icon_small: Option<HICON>,

    taskbar_hwnd: HWND,
    flyout_hwnd: HWND,
    settings_hwnd: HWND,

    taskbar_surface: DibSurface,
    flyout_surface: DibSurface,
    settings_surface: DibSurface,

    taskbar_layout: Option<TaskbarLayout>,
    flyout_layout: Option<FlyoutLayout>,
    settings_layout: Option<SettingsLayout>,

    taskbar_hovered: bool,
    taskbar_hover_tab: Option<ProviderId>,
    taskbar_focused: bool,
    taskbar_tracking_leave: bool,

    flyout_open: bool,
    flyout_last_closed: Option<Instant>,
    flyout_scroll: f32,
    flyout_hover_idx: Option<usize>,
    flyout_focus_idx: Option<usize>,
    flyout_tracking_leave: bool,

    settings_open: bool,
    settings_scroll: f32,
    settings_hover_row: Option<RowId>,
    settings_hover_win_btn: Option<WinBtn>,
    settings_focus_row: Option<RowId>,
    settings_dropdown: Option<(RowId, usize)>,
    settings_tracking_leave: bool,

    last_taskbar_rect: Option<(i32, i32, i32, i32, bool)>,
    last_taskbar_acrylic: Option<(u32, GlassSurface, bool)>,
}

impl AppState {
    fn palette(&self) -> ThemePalette {
        ThemePalette::resolve(self.settings.theme)
    }

    fn save_settings(&self) {
        let _ = self.settings.save();
        self.worker.send(WorkerCommand::UpdateSettings(self.settings.clone()));
    }

    fn sync_taskbar_acrylic(&mut self, tint: crate::theme::Rgba, is_light: bool) {
        let key = (tint.to_abgr(), self.settings.glass_surface, is_light);
        if self.last_taskbar_acrylic != Some(key) {
            apply_acrylic(self.taskbar_hwnd, tint, self.settings.glass_surface, is_light);
            self.last_taskbar_acrylic = Some(key);
        }
    }

    fn sync_taskbar_geometry(&mut self, force_repaint: bool) {
        let pal = self.palette();
        let layout = taskbar::compute_layout(&self.settings, &self.data);
        let anchor = compute_taskbar_anchor(self.settings.position, layout.width, layout.height);

        let should_show = self.settings.show_taskbar_widget && !anchor.hidden;
        let next_rect = (anchor.x, anchor.y, anchor.w, anchor.h, should_show);
        if self.last_taskbar_rect != Some(next_rect) {
            if self.taskbar_surface.resize(&self.gfx, anchor.w, anchor.h, true).is_err() {
                return;
            }
            unsafe {
                let _ = SetWindowPos(
                    self.taskbar_hwnd,
                    HWND_TOPMOST,
                    anchor.x,
                    anchor.y,
                    anchor.w,
                    anchor.h,
                    SWP_NOACTIVATE,
                );
                let _ = ShowWindow(
                    self.taskbar_hwnd,
                    if should_show { SW_SHOWNOACTIVATE } else { SW_HIDE },
                );
            }
            self.last_taskbar_rect = Some(next_rect);
        } else if should_show {
            unsafe {
                let _ = SetWindowPos(
                    self.taskbar_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }

        let active = self.flyout_open || self.taskbar_hovered;
        let tint = if active { pal.taskbar_glass_active } else { pal.taskbar_glass };
        self.sync_taskbar_acrylic(tint, pal.is_light);
        if force_repaint {
            self.render_taskbar();
            unsafe {
                let _ = InvalidateRect(self.taskbar_hwnd, None, false);
            }
        }
    }

    fn render_taskbar(&mut self) {
        let scale = window_scale(self.taskbar_hwnd);
        let pal = self.palette();
        let active = self.flyout_open || self.taskbar_hovered;
        let tint = if active { pal.taskbar_glass_active } else { pal.taskbar_glass };
        self.sync_taskbar_acrylic(tint, pal.is_light);

        let rt = &self.taskbar_surface.target;
        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&d2d_color_clear_transparent()));
            rt.SetTransform(&scale_matrix(scale));
        }
        let canvas = Canvas::new(&self.gfx, rt, scale);
        let layout = taskbar::render(
            &canvas,
            &self.gfx,
            &self.settings,
            &self.data,
            &pal,
            self.taskbar_hovered,
            self.flyout_open,
            self.taskbar_focused,
            self.taskbar_hover_tab,
        );
        unsafe {
            let _ = rt.EndDraw(None, None);
        }
        self.taskbar_layout = Some(layout);
    }

    fn toggle_flyout(&mut self) {
        if self.flyout_open {
            self.close_flyout();
            return;
        }
        if let Some(t) = self.flyout_last_closed {
            if t.elapsed().as_millis() < 260 {
                return;
            }
        }
        self.open_flyout();
    }

    fn open_flyout(&mut self) {
        let layout = taskbar::compute_layout(&self.settings, &self.data);
        let anchor = compute_taskbar_anchor(self.settings.position, layout.width, layout.height);
        let scale = anchor.scale;
        let desired_h = flyout::measure_height(&self.settings, &self.data);
        let max_avail_h = ((anchor.tray_top - anchor.monitor_work.top - 16) as f32 / scale).max(200.0);
        let logical_h = desired_h.min(max_avail_h);
        let phys_w = (FLYOUT_WIDTH * scale).round() as i32;
        let phys_h = (logical_h * scale).round() as i32;
        let gap = (8.0 * scale).round() as i32;

        let mut fx = match self.settings.position {
            crate::config::TaskbarPosition::LeftEdge => anchor.x,
            crate::config::TaskbarPosition::RightEdge => anchor.x + anchor.w - phys_w,
        };
        if fx + phys_w > anchor.monitor_work.right - 8 {
            fx = anchor.monitor_work.right - phys_w - 8;
        }
        if fx < anchor.monitor_work.left + 8 {
            fx = anchor.monitor_work.left + 8;
        }
        let fy = (anchor.tray_top - phys_h - gap).max(anchor.monitor_work.top + 8);

        self.flyout_open = true;
        self.flyout_scroll = 0.0;
        self.flyout_hover_idx = None;
        self.flyout_focus_idx = None;

        let _ = self.flyout_surface.resize(&self.gfx, phys_w, phys_h, true);
        let pal = self.palette();
        apply_acrylic(self.flyout_hwnd, pal.flyout_glass, self.settings.glass_surface, pal.is_light);
        unsafe {
            let _ = SetWindowPos(self.flyout_hwnd, HWND_TOPMOST, fx, fy, phys_w, phys_h, SWP_NOACTIVATE);
            let _ = ShowWindow(self.flyout_hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.flyout_hwnd);
        }
        self.render_flyout();
        self.render_taskbar();
        unsafe {
            let _ = InvalidateRect(self.flyout_hwnd, None, false);
            let _ = InvalidateRect(self.taskbar_hwnd, None, false);
        }
    }

    fn close_flyout(&mut self) {
        if !self.flyout_open {
            return;
        }
        self.flyout_open = false;
        self.flyout_last_closed = Some(Instant::now());
        self.flyout_hover_idx = None;
        self.flyout_focus_idx = None;
        unsafe {
            let _ = ShowWindow(self.flyout_hwnd, SW_HIDE);
        }
        self.render_taskbar();
        unsafe {
            let _ = InvalidateRect(self.taskbar_hwnd, None, false);
        }
    }

    fn render_flyout(&mut self) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.flyout_hwnd, &mut rc);
        }
        let phys_w = (rc.right - rc.left).max(1);
        let phys_h = (rc.bottom - rc.top).max(1);
        let scale = window_scale(self.flyout_hwnd);
        let view_h = phys_h as f32 / scale;
        let _ = self.flyout_surface.resize(&self.gfx, phys_w, phys_h, true);

        let pal = self.palette();
        apply_acrylic(self.flyout_hwnd, pal.flyout_glass, self.settings.glass_surface, pal.is_light);

        let rt = &self.flyout_surface.target;
        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&d2d_color_clear_transparent()));
            rt.SetTransform(&scale_matrix(scale));
        }
        let canvas = Canvas::new(&self.gfx, rt, scale);
        let layout = flyout::render(
            &canvas,
            &self.settings,
            &self.data,
            &pal,
            self.flyout_scroll,
            self.flyout_hover_idx,
            self.flyout_focus_idx,
            view_h,
        );
        unsafe {
            let _ = rt.EndDraw(None, None);
        }
        let max_scroll = (layout.total_content_h - view_h).max(0.0);
        if self.flyout_scroll > max_scroll {
            self.flyout_scroll = max_scroll;
        }
        self.flyout_layout = Some(layout);
    }

    fn open_settings(&mut self) {
        self.settings.start_with_windows = crate::installer::is_autostart_enabled();
        let pal = self.palette();
        apply_solid_rounded_shell(self.settings_hwnd, pal.is_light);

        if !self.settings_open {
            let scale = window_scale(self.settings_hwnd);
            let anchor = compute_taskbar_anchor(self.settings.position, 208.0, TASKBAR_HEIGHT);
            let work_h = (anchor.monitor_work.bottom - anchor.monitor_work.top) as f32;
            let phys_w = (SETTINGS_WIDTH * scale).round() as i32;
            let desired_h = (CONTENT_HEIGHT * scale).round() as i32;
            let phys_h = desired_h.min((work_h - 48.0 * scale).round() as i32).max(460);
            let sx = anchor.monitor_work.left + ((anchor.monitor_work.right - anchor.monitor_work.left) - phys_w) / 2;
            let sy = anchor.monitor_work.top + ((anchor.monitor_work.bottom - anchor.monitor_work.top) - phys_h) / 2;
            unsafe {
                let _ = SetWindowPos(
                    self.settings_hwnd,
                    HWND::default(),
                    sx,
                    sy,
                    phys_w,
                    phys_h,
                    SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            }
        }
        self.settings_open = true;
        self.settings_dropdown = None;
        self.render_settings();
        unsafe {
            let _ = ShowWindow(self.settings_hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.settings_hwnd);
            let _ = InvalidateRect(self.settings_hwnd, None, false);
        }
    }

    fn close_settings(&mut self) {
        self.settings_open = false;
        self.settings_dropdown = None;
        unsafe {
            let _ = ShowWindow(self.settings_hwnd, SW_HIDE);
        }
    }

    fn render_settings(&mut self) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.settings_hwnd, &mut rc);
        }
        let phys_w = (rc.right - rc.left).max(1);
        let phys_h = (rc.bottom - rc.top).max(1);
        let scale = window_scale(self.settings_hwnd);
        let view_w = phys_w as f32 / scale;
        let view_h = phys_h as f32 / scale;
        let _ = self.settings_surface.resize(&self.gfx, phys_w, phys_h, false);

        let pal = self.palette();
        apply_solid_rounded_shell(self.settings_hwnd, pal.is_light);

        let rt = &self.settings_surface.target;
        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&pal.settings_base.to_d2d()));
            rt.SetTransform(&scale_matrix(scale));
        }
        let canvas = Canvas::new(&self.gfx, rt, scale);
        let layout = settings::render(
            &canvas,
            &self.settings,
            &pal,
            view_w,
            view_h,
            self.settings_scroll,
            self.settings_hover_row,
            self.settings_hover_win_btn,
            self.settings_focus_row,
            self.settings_dropdown,
        );
        unsafe {
            let _ = rt.EndDraw(None, None);
        }
        if self.settings_scroll > layout.max_scroll {
            self.settings_scroll = layout.max_scroll;
        }
        self.settings_layout = Some(layout);
    }

    fn refresh_all_windows(&mut self) {
        self.sync_taskbar_geometry(true);
        if self.flyout_open {
            let desired_h = flyout::measure_height(&self.settings, &self.data);
            let anchor = compute_taskbar_anchor(self.settings.position, 208.0, TASKBAR_HEIGHT);
            let max_avail_h = ((anchor.tray_top - anchor.monitor_work.top - 16) as f32 / anchor.scale).max(200.0);
            let phys_w = (FLYOUT_WIDTH * anchor.scale).round() as i32;
            let phys_h = (desired_h.min(max_avail_h) * anchor.scale).round() as i32;
            let gap = (8.0 * anchor.scale).round() as i32;
            let fy = (anchor.tray_top - phys_h - gap).max(anchor.monitor_work.top + 8);
            let mut fx = match self.settings.position {
                crate::config::TaskbarPosition::LeftEdge => anchor.x,
                crate::config::TaskbarPosition::RightEdge => anchor.x + anchor.w - phys_w,
            };
            fx = fx.clamp(anchor.monitor_work.left + 8, (anchor.monitor_work.right - phys_w - 8).max(anchor.monitor_work.left + 8));
            unsafe {
                let _ = SetWindowPos(self.flyout_hwnd, HWND_TOPMOST, fx, fy, phys_w, phys_h, SWP_NOACTIVATE);
            }
            self.render_flyout();
            unsafe {
                let _ = InvalidateRect(self.flyout_hwnd, None, false);
            }
        }
        if self.settings_open {
            self.render_settings();
            unsafe {
                let _ = InvalidateRect(self.settings_hwnd, None, false);
            }
        }
    }

    fn apply_flyout_action(&mut self, action: FlyoutAction) {
        match action {
            FlyoutAction::OpenSettings => self.open_settings(),
            FlyoutAction::RetryTask(tid) => {
                self.worker.send(WorkerCommand::RetryTask(tid));
            }
            FlyoutAction::OpenT3Code => {
                self.close_flyout();
                open_t3_code();
            }
            FlyoutAction::Refresh => {
                self.worker.send(WorkerCommand::RefreshNow);
            }
        }
    }
}

fn scale_matrix(scale: f32) -> Matrix3x2 {
    Matrix3x2 {
        M11: scale,
        M12: 0.0,
        M21: 0.0,
        M22: scale,
        M31: 0.0,
        M32: 0.0,
    }
}

fn lparam_xy(lparam: LPARAM, scale: f32) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
    (x / scale, y / scale)
}

fn shift_held() -> bool {
    unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 }
}

fn register_class(name: PCWSTR, proc_fn: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc_fn),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
    }
}

pub fn run(demo_state: Option<DemoState>, demo_layout: Option<LayoutMode>, open_settings_on_start: bool) -> Result<(), String> {
    win32::enable_dpi_awareness();
    let gfx = GfxContext::new()?;
    let mut settings = Settings::load();
    settings.start_with_windows = crate::installer::is_autostart_enabled();
    if let Some(lm) = demo_layout {
        settings.layout_mode = lm;
    }

    let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    register_class(w!("T3CodeNavbarTaskbar"), taskbar_wndproc);
    register_class(w!("T3CodeNavbarFlyout"), flyout_wndproc);
    register_class(w!("T3CodeNavbarSettings"), settings_wndproc);

    let taskbar_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("T3CodeNavbarTaskbar"),
            w!("T3 Code Navbar"),
            WS_POPUP,
            8,
            1000,
            208,
            38,
            None,
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("Failed creating taskbar window: {e}"))?
    };

    let flyout_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("T3CodeNavbarFlyout"),
            w!("T3 Code Navbar Flyout"),
            WS_POPUP,
            8,
            500,
            360,
            434,
            None,
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("Failed creating flyout window: {e}"))?
    };

    let settings_hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("T3CodeNavbarSettings"),
            w!("T3 Code Navbar settings"),
            WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU,
            100,
            100,
            504,
            900,
            None,
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("Failed creating settings window: {e}"))?
    };

    let settings_icon_big = create_tc_icon_sized(unsafe { GetSystemMetrics(SM_CXICON) }.max(32));
    let settings_icon_small = create_tc_icon_sized(unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16));
    unsafe {
        if let Some(icon) = settings_icon_big {
            let _ = SendMessageW(settings_hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(icon.0 as isize));
        }
        if let Some(icon) = settings_icon_small {
            let _ = SendMessageW(settings_hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(icon.0 as isize));
        }
    }

    let taskbar_surface = DibSurface::new(&gfx, 208, 38, true)?;
    let flyout_surface = DibSurface::new(&gfx, 360, 434, true)?;
    let settings_surface = DibSurface::new(&gfx, 504, 900, false)?;

    let worker = DataWorker::start(taskbar_hwnd, settings.clone(), demo_state);
    let data = worker.snapshot();
    let tray = TrayIcon::new(taskbar_hwnd);
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };

    APP.with(|cell| {
        *cell.borrow_mut() = Some(AppState {
            gfx,
            settings,
            data,
            worker,
            taskbar_created_msg,
            tray,
            settings_icon_big,
            settings_icon_small,
            taskbar_hwnd,
            flyout_hwnd,
            settings_hwnd,
            taskbar_surface,
            flyout_surface,
            settings_surface,
            taskbar_layout: None,
            flyout_layout: None,
            settings_layout: None,
            taskbar_hovered: false,
            taskbar_hover_tab: None,
            taskbar_focused: false,
            taskbar_tracking_leave: false,
            flyout_open: false,
            flyout_last_closed: None,
            flyout_scroll: 0.0,
            flyout_hover_idx: None,
            flyout_focus_idx: None,
            flyout_tracking_leave: false,
            settings_open: false,
            settings_scroll: 0.0,
            settings_hover_row: None,
            settings_hover_win_btn: None,
            settings_focus_row: None,
            settings_dropdown: None,
            settings_tracking_leave: false,
            last_taskbar_rect: None,
            last_taskbar_acrylic: None,
        });
    });

    APP.with(|cell| {
        if let Some(app) = cell.borrow_mut().as_mut() {
            app.sync_taskbar_geometry(true);
            if open_settings_on_start {
                app.open_settings();
            }
        }
    });

    unsafe {
        SetTimer(taskbar_hwnd, TIMER_ANCHOR_ID, 500, None);
        let _ = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    APP.with(|cell| {
        if let Some(app) = cell.borrow_mut().take() {
            unsafe {
                if let Some(icon) = app.settings_icon_big {
                    let _ = DestroyIcon(icon);
                }
                if let Some(icon) = app.settings_icon_small {
                    let _ = DestroyIcon(icon);
                }
            }
        }
    });
    Ok(())
}

extern "system" fn taskbar_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let is_taskbar_created = with_app(|app| msg == app.taskbar_created_msg && msg != 0).unwrap_or(false);
    if is_taskbar_created {
        with_app_mut(|app| {
            if let Some(tray) = app.tray.as_mut() {
                tray.add();
            }
            app.sync_taskbar_geometry(true);
        });
        return LRESULT(0);
    }

    match msg {
        WM_APP_DATA_UPDATED => {
            with_app_mut(|app| {
                app.data = app.worker.snapshot();
                app.refresh_all_windows();
            });
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_RBUTTONUP || event == WM_LBUTTONDBLCLK {
                if event == WM_LBUTTONDBLCLK {
                    with_app_mut(|app| app.open_settings());
                } else {
                    let cmd = with_app(|app| app.tray.as_ref().map(|t| t.show_menu(app.settings.show_taskbar_widget))).flatten();
                    if let Some(c) = cmd {
                        with_app_mut(|app| match c {
                            TRAY_CMD_TOGGLE => {
                                app.settings.show_taskbar_widget = !app.settings.show_taskbar_widget;
                                app.save_settings();
                                app.sync_taskbar_geometry(true);
                            }
                            TRAY_CMD_REFRESH => app.worker.send(WorkerCommand::RefreshNow),
                            TRAY_CMD_SETTINGS => app.open_settings(),
                            TRAY_CMD_QUIT => unsafe { PostQuitMessage(0) },
                            _ => {}
                        });
                    }
                }
            } else if event == WM_LBUTTONUP {
                with_app_mut(|app| app.toggle_flyout());
            }
            LRESULT(0)
        }
        WM_SETFOCUS => LRESULT(0),
        WM_KILLFOCUS => {
            with_app_mut(|app| {
                if app.taskbar_focused {
                    app.taskbar_focused = false;
                    app.render_taskbar();
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            with_app_mut(|app| {
                if !app.taskbar_focused {
                    app.taskbar_focused = true;
                    app.render_taskbar();
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                }
                if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                    let offline = app.data.quota.error.is_some()
                        && !app.data.quota.providers.values().any(|p| p.connected);
                    if offline {
                        app.worker.send(WorkerCommand::RefreshNow);
                    } else {
                        app.toggle_flyout();
                    }
                } else if app.settings.layout_mode == LayoutMode::Switcher
                    && (vk == VK_LEFT.0 || vk == VK_RIGHT.0)
                {
                    let all = ProviderId::ALL;
                    let idx = all
                        .iter()
                        .position(|p| *p == app.settings.switcher_provider)
                        .unwrap_or(0);
                    let next = if vk == VK_LEFT.0 {
                        (idx + all.len() - 1) % all.len()
                    } else {
                        (idx + 1) % all.len()
                    };
                    app.settings.switcher_provider = all[next];
                    app.save_settings();
                    app.render_taskbar();
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_ANCHOR_ID => {
            with_app_mut(|app| app.sync_taskbar_geometry(false));
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            with_app_mut(|app| {
                if app.settings.theme == ThemeMode::System {
                    app.refresh_all_windows();
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            with_app_mut(|app| {
                if !app.taskbar_tracking_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe { let _ = TrackMouseEvent(&mut tme); }
                    app.taskbar_tracking_leave = true;
                }
                let (lx, ly) = lparam_xy(lparam, window_scale(hwnd));
                let next_tab = app.taskbar_layout.as_ref().and_then(|l| match taskbar::hit_test(l, lx, ly) {
                    TaskbarHit::SwitchProvider(pid) => Some(pid),
                    _ => None,
                });
                if !app.taskbar_hovered || app.taskbar_hover_tab != next_tab {
                    app.taskbar_hovered = true;
                    app.taskbar_hover_tab = next_tab;
                    app.render_taskbar();
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE_FLAG => {
            with_app_mut(|app| {
                app.taskbar_tracking_leave = false;
                app.taskbar_hovered = false;
                app.taskbar_hover_tab = None;
                app.render_taskbar();
                unsafe { let _ = InvalidateRect(hwnd, None, false); }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            unsafe {
                if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(cur);
                }
            }
            LRESULT(1)
        }
        WM_LBUTTONUP => {
            with_app_mut(|app| {
                app.taskbar_focused = false;
                let (lx, ly) = lparam_xy(lparam, window_scale(hwnd));
                let hit = app
                    .taskbar_layout
                    .as_ref()
                    .map(|l| taskbar::hit_test(l, lx, ly))
                    .unwrap_or(TaskbarHit::ToggleFlyout);
                match hit {
                    TaskbarHit::SwitchProvider(pid) => {
                        app.settings.switcher_provider = pid;
                        app.save_settings();
                        app.render_taskbar();
                        unsafe { let _ = InvalidateRect(hwnd, None, false); }
                    }
                    TaskbarHit::RetryOffline => {
                        app.worker.send(WorkerCommand::RefreshNow);
                    }
                    TaskbarHit::ToggleFlyout => app.toggle_flyout(),
                    TaskbarHit::None => {}
                }
            });
            LRESULT(0)
        }
        WM_PAINT => {
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                with_app(|app| app.taskbar_surface.blit_to(hdc));
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

extern "system" fn flyout_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == 0 {
                let next_hwnd = HWND(lparam.0 as *mut _);
                with_app_mut(|app| {
                    // Keep the flyout open when interacting with Settings so changes preview live.
                    let to_settings = !next_hwnd.0.is_null() && next_hwnd == app.settings_hwnd;
                    let to_taskbar = !next_hwnd.0.is_null() && next_hwnd == app.taskbar_hwnd;
                    if !to_settings && !to_taskbar && !app.settings_open {
                        app.close_flyout();
                    }
                });
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            with_app_mut(|app| {
                if vk == VK_ESCAPE.0 {
                    app.close_flyout();
                    return;
                }
                let count = app.flyout_layout.as_ref().map(|l| l.buttons.len()).unwrap_or(0);
                if count == 0 {
                    return;
                }
                if vk == VK_TAB.0 {
                    let next = match app.flyout_focus_idx {
                        None => if shift_held() { count - 1 } else { 0 },
                        Some(i) => {
                            if shift_held() {
                                (i + count - 1) % count
                            } else {
                                (i + 1) % count
                            }
                        }
                    };
                    app.flyout_focus_idx = Some(next);
                    app.render_flyout();
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                    let act = app
                        .flyout_focus_idx
                        .and_then(|i| app.flyout_layout.as_ref()?.buttons.get(i).map(|b| b.action.clone()));
                    if let Some(a) = act {
                        app.apply_flyout_action(a);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16 as i16) as f32;
            with_app_mut(|app| {
                app.flyout_scroll = (app.flyout_scroll - delta * 0.3).max(0.0);
                app.render_flyout();
                unsafe { let _ = InvalidateRect(hwnd, None, false); }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            with_app_mut(|app| {
                if !app.flyout_tracking_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe { let _ = TrackMouseEvent(&mut tme); }
                    app.flyout_tracking_leave = true;
                }
                let (lx, ly) = lparam_xy(lparam, window_scale(hwnd));
                let next = app
                    .flyout_layout
                    .as_ref()
                    .and_then(|l| l.buttons.iter().position(|b| b.rect.contains(lx, ly)));
                if app.flyout_hover_idx != next {
                    app.flyout_hover_idx = next;
                    app.render_flyout();
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE_FLAG => {
            with_app_mut(|app| {
                app.flyout_tracking_leave = false;
                app.flyout_hover_idx = None;
                app.render_flyout();
                unsafe { let _ = InvalidateRect(hwnd, None, false); }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let over_btn = with_app(|a| a.flyout_hover_idx.is_some()).unwrap_or(false);
            unsafe {
                let id = if over_btn { IDC_HAND } else { IDC_ARROW };
                if let Ok(cur) = LoadCursorW(None, id) {
                    SetCursor(cur);
                }
            }
            LRESULT(1)
        }
        WM_LBUTTONUP => {
            let act = with_app(|a| {
                let (lx, ly) = lparam_xy(lparam, window_scale(hwnd));
                a.flyout_layout
                    .as_ref()?
                    .buttons
                    .iter()
                    .find(|b| b.rect.contains(lx, ly))
                    .map(|b| b.action.clone())
            })
            .flatten();
            if let Some(action) = act {
                with_app_mut(|app| app.apply_flyout_action(action));
            }
            LRESULT(0)
        }
        WM_PAINT => {
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                with_app(|app| app.flyout_surface.blit_to(hdc));
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

extern "system" fn settings_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCCALCSIZE => {
            if wparam.0 != 0 {
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_NCACTIVATE => LRESULT(1),
        WM_NCPAINT => LRESULT(0),
        WM_NCHITTEST => {
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as u16 as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32,
            };
            let mut rc = RECT::default();
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
                let _ = GetClientRect(hwnd, &mut rc);
            }
            let scale = window_scale(hwnd);
            let lx = pt.x as f32 / scale;
            let ly = pt.y as f32 / scale;
            let w = (rc.right - rc.left) as f32 / scale;
            let h = (rc.bottom - rc.top) as f32 / scale;

            let border = 6.0;
            let on_left = lx < border;
            let on_right = lx > w - border;
            let on_top = ly < border;
            let on_bot = ly > h - border;
            if on_top && on_left { return LRESULT(HTTOPLEFT as isize); }
            if on_top && on_right { return LRESULT(HTTOPRIGHT as isize); }
            if on_bot && on_left { return LRESULT(HTBOTTOMLEFT as isize); }
            if on_bot && on_right { return LRESULT(HTBOTTOMRIGHT as isize); }
            if on_left { return LRESULT(HTLEFT as isize); }
            if on_right { return LRESULT(HTRIGHT as isize); }
            if on_top { return LRESULT(HTTOP as isize); }
            if on_bot { return LRESULT(HTBOTTOM as isize); }

            if ly <= TITLEBAR_H && lx < w - 120.0 {
                return LRESULT(HTCAPTION as isize);
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_CLOSE => {
            with_app_mut(|app| app.close_settings());
            LRESULT(0)
        }
        WM_SIZE => {
            with_app_mut(|app| {
                if app.settings_open {
                    app.render_settings();
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16 as i16) as f32;
            with_app_mut(|app| {
                if app.settings_dropdown.is_none() {
                    app.settings_scroll = (app.settings_scroll - delta * 0.35).max(0.0);
                    app.render_settings();
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            with_app_mut(|app| {
                if !app.settings_tracking_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe { let _ = TrackMouseEvent(&mut tme); }
                    app.settings_tracking_leave = true;
                }
                let (lx, ly) = lparam_xy(lparam, window_scale(hwnd));
                let mut changed = false;

                if let Some(pop) = app.settings_layout.as_ref().and_then(|l| l.popup.as_ref()) {
                    if let Some(idx) = pop.item_rects.iter().position(|r| r.contains(lx, ly)) {
                        if let Some((_, hi)) = app.settings_dropdown.as_mut() {
                            if *hi != idx {
                                *hi = idx;
                                changed = true;
                            }
                        }
                    }
                } else if let Some(layout) = app.settings_layout.as_ref() {
                    let next_wb = if layout.min_btn.contains(lx, ly) {
                        Some(WinBtn::Minimize)
                    } else if layout.max_btn.contains(lx, ly) {
                        Some(WinBtn::Maximize)
                    } else if layout.close_btn.contains(lx, ly) {
                        Some(WinBtn::Close)
                    } else {
                        None
                    };
                    let next_row = layout.controls.iter().find(|(_, r)| r.contains(lx, ly)).map(|(id, _)| *id);
                    if app.settings_hover_win_btn != next_wb || app.settings_hover_row != next_row {
                        app.settings_hover_win_btn = next_wb;
                        app.settings_hover_row = next_row;
                        changed = true;
                    }
                }

                if changed {
                    app.render_settings();
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE_FLAG => {
            with_app_mut(|app| {
                app.settings_tracking_leave = false;
                app.settings_hover_row = None;
                app.settings_hover_win_btn = None;
                app.render_settings();
                unsafe { let _ = InvalidateRect(hwnd, None, false); }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let over = with_app(|a| {
                a.settings_hover_row.is_some()
                    || a.settings_hover_win_btn.is_some()
                    || a.settings_dropdown.is_some()
            })
            .unwrap_or(false);
            if over {
                unsafe {
                    if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(cur);
                    }
                }
                return LRESULT(1);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_LBUTTONDOWN => {
            with_app_mut(|app| {
                let (lx, ly) = lparam_xy(lparam, window_scale(hwnd));
                if let Some(pop) = app.settings_layout.as_ref().and_then(|l| l.popup.clone()) {
                    if let Some(idx) = pop.item_rects.iter().position(|r| r.contains(lx, ly)) {
                        pop.row.set_option_index(&mut app.settings, idx);
                        app.settings_dropdown = None;
                        app.save_settings();
                        app.refresh_all_windows();
                        return;
                    }
                    app.settings_dropdown = None;
                    app.render_settings();
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                    return;
                }

                if let Some(layout) = app.settings_layout.clone() {
                    if layout.close_btn.contains(lx, ly) {
                        app.close_settings();
                        return;
                    }
                    if layout.min_btn.contains(lx, ly) {
                        unsafe { let _ = ShowWindow(hwnd, SW_MINIMIZE); }
                        return;
                    }
                    if layout.max_btn.contains(lx, ly) {
                        unsafe {
                            let cmd = if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE };
                            let _ = ShowWindow(hwnd, cmd);
                        }
                        return;
                    }
                    if let Some((row_id, _)) = layout.controls.iter().find(|(_, r)| r.contains(lx, ly)) {
                        let row = *row_id;
                        app.settings_focus_row = Some(row);
                        if row.is_toggle() {
                            row.toggle_value(&mut app.settings);
                            if row == RowId::StartWithWindows {
                                let _ = crate::installer::set_autostart(app.settings.start_with_windows);
                            }
                            app.save_settings();
                            app.refresh_all_windows();
                        } else {
                            let sel = row.selected_index(&app.settings);
                            app.settings_dropdown = Some((row, sel));
                            app.render_settings();
                            unsafe { let _ = InvalidateRect(hwnd, None, false); }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            with_app_mut(|app| {
                if let Some((row, hi)) = app.settings_dropdown {
                    let len = row.options().len();
                    if vk == VK_ESCAPE.0 {
                        app.settings_dropdown = None;
                    } else if vk == VK_DOWN.0 && len > 0 {
                        app.settings_dropdown = Some((row, (hi + 1) % len));
                    } else if vk == VK_UP.0 && len > 0 {
                        app.settings_dropdown = Some((row, (hi + len - 1) % len));
                    } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                        row.set_option_index(&mut app.settings, hi);
                        app.settings_dropdown = None;
                        app.save_settings();
                        app.refresh_all_windows();
                        return;
                    }
                    app.render_settings();
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                    return;
                }

                if vk == VK_ESCAPE.0 {
                    app.close_settings();
                } else if vk == VK_TAB.0 {
                    let all = RowId::ALL;
                    let idx = app.settings_focus_row.and_then(|r| all.iter().position(|x| *x == r));
                    let next_idx = match idx {
                        None => if shift_held() { all.len() - 1 } else { 0 },
                        Some(i) => {
                            if shift_held() {
                                (i + all.len() - 1) % all.len()
                            } else {
                                (i + 1) % all.len()
                            }
                        }
                    };
                    app.settings_focus_row = Some(all[next_idx]);
                    let row_y = TITLEBAR_H + 42.0 + (next_idx as f32) * 59.0;
                    if row_y - app.settings_scroll > 720.0 {
                        app.settings_scroll = (row_y - 500.0).max(0.0);
                    } else if row_y < app.settings_scroll + TITLEBAR_H + 20.0 {
                        app.settings_scroll = (row_y - TITLEBAR_H - 42.0).max(0.0);
                    }
                    app.render_settings();
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                    if let Some(row) = app.settings_focus_row {
                        if row.is_toggle() {
                            row.toggle_value(&mut app.settings);
                            if row == RowId::StartWithWindows {
                                let _ = crate::installer::set_autostart(app.settings.start_with_windows);
                            }
                            app.save_settings();
                            app.refresh_all_windows();
                        } else {
                            let sel = row.selected_index(&app.settings);
                            app.settings_dropdown = Some((row, sel));
                            app.render_settings();
                            unsafe { let _ = InvalidateRect(hwnd, None, false); }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                with_app(|app| app.settings_surface.blit_to(hdc));
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub fn render_previews(out_dir: &Path) -> Result<(), String> {
    win32::enable_dpi_awareness();
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let gfx = GfxContext::new()?;
    let scale = 2.0f32;

    let save_taskbar = |name: &str, settings: &Settings, data: &AppData, pal: &ThemePalette, backdrop: D2D1_COLOR_F| -> Result<(), String> {
        let layout = taskbar::compute_layout(settings, data);
        let pad = 16.0f32;
        let w = ((layout.width + pad * 2.0) * scale).round() as i32;
        let h = ((layout.height + pad * 2.0) * scale).round() as i32;
        let surf = DibSurface::new(&gfx, w, h, false)?;
        unsafe {
            surf.target.BeginDraw();
            surf.target.Clear(Some(&backdrop));
            surf.target.SetTransform(&Matrix3x2 {
                M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: pad * scale, M32: pad * scale,
            });
        }
        let canvas = Canvas::new(&gfx, &surf.target, scale);
        taskbar::render(&canvas, &gfx, settings, data, pal, false, false, false, None);
        unsafe { surf.target.EndDraw(None, None).map_err(|e| e.to_string())?; }
        surf.save_png(&gfx, &out_dir.join(name))
    };

    let pal_black = ThemePalette::black();
    let pal_dark = ThemePalette::dark();
    let pal_light = ThemePalette::light();
    let tb_backdrop = crate::theme::Rgba::hex(0x0B0B0D, 0xFF).to_d2d();

    let mut s_a = Settings::default();
    s_a.layout_mode = LayoutMode::Single;
    save_taskbar("taskbar_option_a.png", &s_a, &demo_app_data(DemoState::FailLow), &pal_black, tb_backdrop)?;

    let mut s_b = Settings::default();
    s_b.layout_mode = LayoutMode::Dual5h;
    s_b.enable_codex = true;
    save_taskbar("taskbar_option_b.png", &s_b, &demo_app_data(DemoState::FailLow), &pal_black, tb_backdrop)?;

    let mut s_c = Settings::default();
    s_c.layout_mode = LayoutMode::StackedAll;
    s_c.enable_claude_code = true;
    s_c.enable_codex = true;
    save_taskbar("taskbar_option_c.png", &s_c, &demo_app_data(DemoState::FailLow), &pal_black, tb_backdrop)?;

    let mut s_d = Settings::default();
    s_d.layout_mode = LayoutMode::Switcher;
    save_taskbar("taskbar_option_d.png", &s_d, &demo_app_data(DemoState::RunningHealthy), &pal_black, tb_backdrop)?;

    save_taskbar("taskbar_state_running.png", &s_a, &demo_app_data(DemoState::RunningHealthy), &pal_black, tb_backdrop)?;
    save_taskbar("taskbar_state_fail_low.png", &s_a, &demo_app_data(DemoState::FailLow), &pal_black, tb_backdrop)?;
    save_taskbar("taskbar_state_idle.png", &s_a, &demo_app_data(DemoState::Idle), &pal_black, tb_backdrop)?;
    save_taskbar("taskbar_state_syncing.png", &s_a, &demo_app_data(DemoState::Syncing), &pal_black, tb_backdrop)?;
    save_taskbar("taskbar_state_offline.png", &s_a, &demo_app_data(DemoState::Offline), &pal_black, tb_backdrop)?;

    let save_flyout = |name: &str, settings: &Settings, data: &AppData, pal: &ThemePalette, backdrop: D2D1_COLOR_F| -> Result<(), String> {
        let logical_h = flyout::measure_height(settings, data);
        let pad = 14.0f32;
        let w = ((FLYOUT_WIDTH + pad * 2.0) * scale).round() as i32;
        let h = ((logical_h + pad * 2.0) * scale).round() as i32;
        let surf = DibSurface::new(&gfx, w, h, false)?;
        unsafe {
            surf.target.BeginDraw();
            surf.target.Clear(Some(&backdrop));
            surf.target.SetTransform(&Matrix3x2 {
                M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: pad * scale, M32: pad * scale,
            });
        }
        let canvas = Canvas::new(&gfx, &surf.target, scale);
        flyout::render(&canvas, settings, data, pal, 0.0, None, None, logical_h);
        unsafe { surf.target.EndDraw(None, None).map_err(|e| e.to_string())?; }
        surf.save_png(&gfx, &out_dir.join(name))
    };

    save_flyout("flyout_black.png", &s_a, &demo_app_data(DemoState::FailLow), &pal_black, tb_backdrop)?;
    let mut s_all = s_c.clone();
    s_all.show_dollar_cost = true;
    save_flyout("flyout_all_providers.png", &s_all, &demo_app_data(DemoState::FailLow), &pal_black, tb_backdrop)?;
    save_flyout(
        "flyout_light.png",
        &s_a,
        &demo_app_data(DemoState::FailLow),
        &pal_light,
        crate::theme::Rgba::hex(0xE2E2E8, 0xFF).to_d2d(),
    )?;

    let save_settings = |name: &str, settings: &Settings, pal: &ThemePalette, focus: Option<RowId>, dd: Option<(RowId, usize)>| -> Result<(), String> {
        let w = (SETTINGS_WIDTH * scale).round() as i32;
        let h = (CONTENT_HEIGHT * scale).round() as i32;
        let surf = DibSurface::new(&gfx, w, h, false)?;
        unsafe {
            surf.target.BeginDraw();
            surf.target.Clear(Some(&pal.settings_base.to_d2d()));
            surf.target.SetTransform(&scale_matrix(scale));
        }
        let canvas = Canvas::new(&gfx, &surf.target, scale);
        settings::render(&canvas, settings, pal, SETTINGS_WIDTH, CONTENT_HEIGHT, 0.0, None, None, focus, dd);
        unsafe { surf.target.EndDraw(None, None).map_err(|e| e.to_string())?; }
        surf.save_png(&gfx, &out_dir.join(name))
    };

    save_settings("settings_black.png", &Settings::default(), &pal_black, None, None)?;
    save_settings(
        "settings_dark.png",
        &Settings { theme: ThemeMode::Dark, ..Settings::default() },
        &pal_dark,
        Some(RowId::LayoutMode),
        Some((RowId::LayoutMode, 0)),
    )?;
    save_settings(
        "settings_light.png",
        &Settings { theme: ThemeMode::Light, ..Settings::default() },
        &pal_light,
        Some(RowId::LayoutMode),
        None,
    )?;

    Ok(())
}
