use crate::config::{
    GlassSurface, LayoutMode, QuotaFormat, QuotaWindows, Settings, TaskbarPosition, ThemeMode,
};
use crate::theme::ThemePalette;
use crate::ui::d2d::{Canvas, RectF};
use windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING;

pub const SETTINGS_WIDTH: f32 = 504.0;
pub const TITLEBAR_H: f32 = 38.0;
pub const CONTENT_HEIGHT: f32 = 1121.0;
const BODY_PAD_X: f32 = 19.0;
const GROUP_W: f32 = SETTINGS_WIDTH - BODY_PAD_X * 2.0;
const ROW_H: f32 = 59.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowId {
    ShowTaskbarWidget,
    Position,
    LayoutMode,
    QuotaWindows,
    QuotaFormat,
    HideZeroFailBadge,
    StartWithWindows,
    EnableAntigravity,
    ShowAg3pQuota,
    EnableClaudeCode,
    EnableCodex,
    ShowPaceIndicator,
    ShowPaceArrow,
    ShowDollarCost,
    Theme,
    GlassSurface,
}

impl RowId {
    pub const ALL: [Self; 16] = [
        Self::ShowTaskbarWidget,
        Self::Position,
        Self::LayoutMode,
        Self::QuotaWindows,
        Self::QuotaFormat,
        Self::HideZeroFailBadge,
        Self::StartWithWindows,
        Self::EnableAntigravity,
        Self::ShowAg3pQuota,
        Self::EnableClaudeCode,
        Self::EnableCodex,
        Self::ShowPaceIndicator,
        Self::ShowPaceArrow,
        Self::ShowDollarCost,
        Self::Theme,
        Self::GlassSurface,
    ];

    pub fn is_toggle(self) -> bool {
        matches!(
            self,
            Self::ShowTaskbarWidget
                | Self::HideZeroFailBadge
                | Self::StartWithWindows
                | Self::EnableAntigravity
                | Self::ShowAg3pQuota
                | Self::EnableClaudeCode
                | Self::EnableCodex
                | Self::ShowPaceIndicator
                | Self::ShowPaceArrow
                | Self::ShowDollarCost
        )
    }

    pub fn meta(self) -> (&'static str, &'static str) {
        match self {
            Self::ShowTaskbarWidget => ("Show taskbar widget", "Pin rectangular status box on the taskbar."),
            Self::Position => ("Position", "Anchor to the left or right empty edge."),
            Self::LayoutMode => ("Layout mode", "Choose single, dual 5h, stacked 3, or switcher."),
            Self::QuotaWindows => ("Quota windows", "Show 5h only, weekly only, or both."),
            Self::QuotaFormat => ("Quota format", "Display remaining or used percentages."),
            Self::HideZeroFailBadge => ("Hide zero fail badge", "Show fail count only when greater than 0."),
            Self::StartWithWindows => ("Start with Windows", "Launch T3 Code Navbar automatically at sign-in."),
            Self::EnableAntigravity => ("Antigravity", "Read Gemini and 3P quotas from your account."),
            Self::ShowAg3pQuota => ("Show 3P quota (AG)", "Include third-party models inside Antigravity."),
            Self::EnableClaudeCode => ("Claude Code", "Add 5h and 7d limits after subscribing."),
            Self::EnableCodex => ("Codex", "Add Codex usage to taskbar and flyout."),
            Self::ShowPaceIndicator => ("Show pace indicator", "Show Under, On, or Ahead of pace in the flyout."),
            Self::ShowPaceArrow => ("Show pace arrow", "Show trend arrow beside pace label in the flyout."),
            Self::ShowDollarCost => ("Show dollar cost", "Optional spend estimate for API or paid plans."),
            Self::Theme => ("Theme", "Follow Windows 11 or lock black or light."),
            Self::GlassSurface => ("Glass surface", "Applies blur to taskbar box and flyout only."),
        }
    }

    pub fn options(self) -> Vec<&'static str> {
        match self {
            Self::Position => TaskbarPosition::ALL.iter().map(|v| v.label()).collect(),
            Self::LayoutMode => LayoutMode::ALL.iter().map(|v| v.label()).collect(),
            Self::QuotaWindows => QuotaWindows::ALL.iter().map(|v| v.label()).collect(),
            Self::QuotaFormat => QuotaFormat::ALL.iter().map(|v| v.label()).collect(),
            Self::Theme => ThemeMode::ALL.iter().map(|v| v.label()).collect(),
            Self::GlassSurface => GlassSurface::ALL.iter().map(|v| v.label()).collect(),
            _ => Vec::new(),
        }
    }

    pub fn selected_index(self, s: &Settings) -> usize {
        match self {
            Self::Position => TaskbarPosition::ALL.iter().position(|v| *v == s.position).unwrap_or(0),
            Self::LayoutMode => LayoutMode::ALL.iter().position(|v| *v == s.layout_mode).unwrap_or(0),
            Self::QuotaWindows => QuotaWindows::ALL.iter().position(|v| *v == s.quota_windows).unwrap_or(0),
            Self::QuotaFormat => QuotaFormat::ALL.iter().position(|v| *v == s.quota_format).unwrap_or(0),
            Self::Theme => ThemeMode::ALL.iter().position(|v| *v == s.theme).unwrap_or(0),
            Self::GlassSurface => GlassSurface::ALL.iter().position(|v| *v == s.glass_surface).unwrap_or(0),
            _ => 0,
        }
    }

    pub fn toggle_value(self, s: &mut Settings) {
        match self {
            Self::ShowTaskbarWidget => s.show_taskbar_widget = !s.show_taskbar_widget,
            Self::HideZeroFailBadge => s.hide_zero_fail_badge = !s.hide_zero_fail_badge,
            Self::StartWithWindows => s.start_with_windows = !s.start_with_windows,
            Self::EnableAntigravity => s.enable_antigravity = !s.enable_antigravity,
            Self::ShowAg3pQuota => s.show_ag_3p_quota = !s.show_ag_3p_quota,
            Self::EnableClaudeCode => s.enable_claude_code = !s.enable_claude_code,
            Self::EnableCodex => s.enable_codex = !s.enable_codex,
            Self::ShowPaceIndicator => s.show_pace_indicator = !s.show_pace_indicator,
            Self::ShowPaceArrow => s.show_pace_arrow = !s.show_pace_arrow,
            Self::ShowDollarCost => s.show_dollar_cost = !s.show_dollar_cost,
            _ => {}
        }
    }

    pub fn is_on(self, s: &Settings) -> bool {
        match self {
            Self::ShowTaskbarWidget => s.show_taskbar_widget,
            Self::HideZeroFailBadge => s.hide_zero_fail_badge,
            Self::StartWithWindows => s.start_with_windows,
            Self::EnableAntigravity => s.enable_antigravity,
            Self::ShowAg3pQuota => s.show_ag_3p_quota,
            Self::EnableClaudeCode => s.enable_claude_code,
            Self::EnableCodex => s.enable_codex,
            Self::ShowPaceIndicator => s.show_pace_indicator,
            Self::ShowPaceArrow => s.show_pace_arrow,
            Self::ShowDollarCost => s.show_dollar_cost,
            _ => false,
        }
    }

    pub fn set_option_index(self, s: &mut Settings, idx: usize) {
        match self {
            Self::Position => {
                if let Some(v) = TaskbarPosition::ALL.get(idx) { s.position = *v; }
            }
            Self::LayoutMode => {
                if let Some(v) = LayoutMode::ALL.get(idx) { s.layout_mode = *v; }
            }
            Self::QuotaWindows => {
                if let Some(v) = QuotaWindows::ALL.get(idx) { s.quota_windows = *v; }
            }
            Self::QuotaFormat => {
                if let Some(v) = QuotaFormat::ALL.get(idx) { s.quota_format = *v; }
            }
            Self::Theme => {
                if let Some(v) = ThemeMode::ALL.get(idx) { s.theme = *v; }
            }
            Self::GlassSurface => {
                if let Some(v) = GlassSurface::ALL.get(idx) { s.glass_surface = *v; }
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinBtn {
    Minimize,
    Maximize,
    Close,
}

#[derive(Debug, Clone)]
pub struct DropdownPopup {
    pub row: RowId,
    pub item_rects: Vec<RectF>,
}

#[derive(Debug, Clone)]
pub struct SettingsLayout {
    pub min_btn: RectF,
    pub max_btn: RectF,
    pub close_btn: RectF,
    pub controls: Vec<(RowId, RectF)>,
    pub popup: Option<DropdownPopup>,
    pub max_scroll: f32,
}

pub fn render(
    canvas: &Canvas,
    settings: &Settings,
    pal: &ThemePalette,
    view_w: f32,
    view_h: f32,
    scroll_y: f32,
    hover_row: Option<RowId>,
    hover_win_btn: Option<WinBtn>,
    focus_row: Option<RowId>,
    open_dropdown: Option<(RowId, usize)>,
) -> SettingsLayout {
    canvas.fill_rect(RectF::new(0.0, 0.0, view_w, view_h), pal.settings_base);

    let sections: [(&str, &[RowId]); 3] = [
        (
            "Taskbar",
            &[
                RowId::ShowTaskbarWidget,
                RowId::Position,
                RowId::LayoutMode,
                RowId::QuotaWindows,
                RowId::QuotaFormat,
                RowId::HideZeroFailBadge,
                RowId::StartWithWindows,
            ],
        ),
        (
            "Providers",
            &[
                RowId::EnableAntigravity,
                RowId::ShowAg3pQuota,
                RowId::EnableClaudeCode,
                RowId::EnableCodex,
                RowId::ShowPaceIndicator,
                RowId::ShowPaceArrow,
                RowId::ShowDollarCost,
            ],
        ),
        ("Appearance", &[RowId::Theme, RowId::GlassSurface]),
    ];

    let group_x = ((view_w - GROUP_W) * 0.5).max(BODY_PAD_X);
    let mut y = TITLEBAR_H + 18.0 - scroll_y;
    let mut controls = Vec::new();
    let mut anchor_dropdown: Option<(RowId, RectF)> = None;

    for (sec_title, rows) in sections {
        canvas.draw_text(
            sec_title,
            RectF::new(group_x, y, 200.0, 17.0),
            12.0,
            600,
            pal.text_primary,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        y += 24.0;

        let group_h = (rows.len() as f32) * ROW_H;
        let group_rect = RectF::new(group_x, y, GROUP_W, group_h);
        canvas.fill_round_rect(group_rect, 10.0, pal.settings_row_group);
        canvas.stroke_round_rect(group_rect, 10.0, pal.settings_divider, 1.0);

        for (i, row_id) in rows.iter().enumerate() {
            let ry = y + (i as f32) * ROW_H;
            let (title, desc) = row_id.meta();

            canvas.draw_text(
                title,
                RectF::new(group_x + 16.0, ry + 11.0, GROUP_W - 190.0, 17.0),
                12.5,
                500,
                pal.text_primary,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            canvas.draw_text(
                desc,
                RectF::new(group_x + 16.0, ry + 31.0, GROUP_W - 190.0, 15.0),
                10.5,
                400,
                pal.text_muted,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );

            let is_hover = hover_row == Some(*row_id);
            let is_focus = focus_row == Some(*row_id);

            if row_id.is_toggle() {
                let sw_rect = RectF::new(group_x + GROUP_W - 58.0, ry + (ROW_H - 24.0) * 0.5, 42.0, 24.0);
                let on = row_id.is_on(settings);
                let track_col = if on { pal.accent } else { pal.switch_off_bg };
                canvas.fill_round_rect(sw_rect, 12.0, track_col);
                if is_hover {
                    canvas.stroke_round_rect(sw_rect, 12.0, pal.taskbar_border_active, 1.0);
                }
                let thumb_x = if on { sw_rect.x + 21.0 } else { sw_rect.x + 3.0 };
                let thumb_col = if on { pal.on_accent } else { pal.switch_off_thumb };
                canvas.fill_circle(thumb_x + 9.0, sw_rect.y + 12.0, 9.0, thumb_col);
                if is_focus {
                    canvas.draw_focus_ring(sw_rect, 12.0, pal.focus_ring);
                }
                controls.push((*row_id, sw_rect));
            } else {
                let dd_rect = RectF::new(group_x + GROUP_W - 168.0, ry + (ROW_H - 30.0) * 0.5, 152.0, 30.0);
                let bg = if is_hover || open_dropdown.is_some_and(|(r, _)| r == *row_id) {
                    pal.settings_input_hover
                } else {
                    pal.settings_input
                };
                canvas.fill_round_rect(dd_rect, 6.0, bg);
                canvas.stroke_round_rect(dd_rect, 6.0, pal.settings_divider.with_alpha(0x28), 1.0);

                let opts = row_id.options();
                let current = opts.get(row_id.selected_index(settings)).copied().unwrap_or("");
                canvas.draw_text(
                    current,
                    RectF::new(dd_rect.x + 11.0, dd_rect.y, dd_rect.w - 32.0, dd_rect.h),
                    11.0,
                    500,
                    pal.text_primary,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                canvas.draw_chevron_down(dd_rect.x + dd_rect.w - 15.0, dd_rect.y + dd_rect.h * 0.5, 9.0, pal.text_secondary);
                if is_focus {
                    canvas.draw_focus_ring(dd_rect, 6.0, pal.focus_ring);
                }
                controls.push((*row_id, dd_rect));
                if open_dropdown.is_some_and(|(r, _)| r == *row_id) {
                    anchor_dropdown = Some((*row_id, dd_rect));
                }
            }

            if i + 1 < rows.len() {
                canvas.fill_rect(RectF::new(group_x, ry + ROW_H - 1.0, GROUP_W, 1.0), pal.settings_divider);
            }
        }

        y += group_h + 18.0;
    }

    let content_total_h = y + scroll_y;
    let max_scroll = (content_total_h - view_h).max(0.0);

    let tb = RectF::new(0.0, 0.0, view_w, TITLEBAR_H);
    canvas.fill_rect(tb, pal.settings_titlebar);
    canvas.fill_rect(RectF::new(0.0, TITLEBAR_H - 1.0, view_w, 1.0), pal.settings_divider);

    canvas.draw_text(
        "T3 Code Navbar settings",
        RectF::new(BODY_PAD_X, 0.0, 260.0, TITLEBAR_H),
        12.0,
        500,
        pal.text_primary,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );

    let close_btn = RectF::new(view_w - 40.0, 0.0, 40.0, TITLEBAR_H);
    let max_btn = RectF::new(view_w - 80.0, 0.0, 40.0, TITLEBAR_H);
    let min_btn = RectF::new(view_w - 120.0, 0.0, 40.0, TITLEBAR_H);

    if hover_win_btn == Some(WinBtn::Minimize) {
        canvas.fill_rect(min_btn, pal.chip_hover);
    }
    if hover_win_btn == Some(WinBtn::Maximize) {
        canvas.fill_rect(max_btn, pal.chip_hover);
    }
    if hover_win_btn == Some(WinBtn::Close) {
        canvas.fill_rect(close_btn, pal.coral_bg);
    }
    canvas.draw_icon_minimize(min_btn.x + 20.0, min_btn.y + TITLEBAR_H * 0.5, pal.text_secondary);
    canvas.draw_icon_maximize(max_btn.x + 20.0, max_btn.y + TITLEBAR_H * 0.5, pal.text_secondary);
    canvas.draw_icon_close(
        close_btn.x + 20.0,
        close_btn.y + TITLEBAR_H * 0.5,
        if hover_win_btn == Some(WinBtn::Close) { pal.coral } else { pal.text_secondary },
    );

    let border_col = if pal.is_light {
        pal.settings_divider.with_alpha(0x2A)
    } else {
        pal.settings_divider.with_alpha(0x2C)
    };
    canvas.stroke_round_rect(RectF::new(0.5, 0.5, view_w - 1.0, view_h - 1.0), 12.0, border_col, 1.0);
    // Draw open dropdown overlay last so it sits cleanly above neighboring rows.
    let popup = if let (Some((row_id, dd_rect)), Some((_, hi))) = (anchor_dropdown, open_dropdown) {
        let opts = row_id.options();
        let item_h = 30.0;
        let pop_h = (opts.len() as f32) * item_h + 8.0;
        let space_below = view_h - (dd_rect.y + dd_rect.h + 8.0);
        let pop_y = if space_below >= pop_h {
            dd_rect.y + dd_rect.h + 4.0
        } else {
            (dd_rect.y - pop_h - 4.0).max(TITLEBAR_H + 4.0)
        };
        let pop_rect = RectF::new(dd_rect.x, pop_y, dd_rect.w, pop_h);
        canvas.fill_round_rect(pop_rect, 8.0, pal.settings_input);
        canvas.stroke_round_rect(pop_rect, 8.0, pal.taskbar_border_active, 1.0);

        let selected = row_id.selected_index(settings);
        let mut item_rects = Vec::new();
        for (i, label) in opts.iter().enumerate() {
            let ir = RectF::new(pop_rect.x + 4.0, pop_rect.y + 4.0 + (i as f32) * item_h, pop_rect.w - 8.0, item_h);
            if i == hi {
                canvas.fill_round_rect(ir, 5.0, pal.chip_hover);
            } else if i == selected {
                canvas.fill_round_rect(ir, 5.0, pal.chip_bg);
            }
            canvas.draw_text(
                label,
                RectF::new(ir.x + 8.0, ir.y, ir.w - 16.0, ir.h),
                11.0,
                if i == selected { 600 } else { 400 },
                pal.text_primary,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            item_rects.push(ir);
        }

        Some(DropdownPopup {
            row: row_id,
            item_rects,
        })
    } else {
        None
    };

    SettingsLayout {
        min_btn,
        max_btn,
        close_btn,
        controls,
        popup,
        max_scroll,
    }
}
