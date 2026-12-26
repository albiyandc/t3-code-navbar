use crate::config::{LayoutMode, ProviderId, QuotaFormat, QuotaWindows, Settings};
use crate::data::quota::{ProviderQuota, QuotaWindow};
use crate::data::AppData;
use crate::theme::{Rgba, ThemePalette};
use crate::ui::d2d::{Canvas, GfxContext, RectF};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};

pub const TASKBAR_HEIGHT: f32 = 42.0;
const OUTER_PAD: f32 = 5.0;
const SEG_H: f32 = 32.0;
const SEG_GAP: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskbarHit {
    None,
    ToggleFlyout,
    RetryOffline,
    SwitchProvider(ProviderId),
}

#[derive(Debug, Clone)]
pub struct TaskbarHitRegion {
    pub rect: RectF,
    pub hit: TaskbarHit,
}

#[derive(Debug, Clone)]
pub struct TaskbarLayout {
    pub width: f32,
    pub height: f32,
    pub hits: Vec<TaskbarHitRegion>,
}

pub fn format_pct(win: &QuotaWindow, format: QuotaFormat) -> (String, f64) {
    let val = match format {
        QuotaFormat::Remaining => win.remaining_pct,
        QuotaFormat::Used => win.used_pct,
    };
    let rounded = val.round().clamp(0.0, 100.0);
    (format!("{}%", rounded as i32), rounded)
}

pub fn is_low_window(win: &QuotaWindow) -> bool {
    win.remaining_pct <= 20.0
}

fn bar_color(win: &QuotaWindow, _is_primary_5h: bool, pal: &ThemePalette) -> Rgba {
    if is_low_window(win) {
        pal.coral
    } else {
        pal.neutral_bar
    }
}

fn status_segment_width(settings: &Settings, run: usize, fail: usize) -> (f32, bool) {
    let show_fail = fail > 0 || !settings.hide_zero_fail_badge;
    if !show_fail {
        let extra = if run >= 10 { 7.0 } else { 0.0 };
        (36.0 + extra, false)
    } else {
        let extra = (if run >= 10 { 7.0 } else { 0.0 }) + (if fail >= 10 { 7.0 } else { 0.0 });
        (60.0 + extra, true)
    }
}

fn primary_metric_window(pq: &ProviderQuota, want_5h: bool) -> Option<&QuotaWindow> {
    if want_5h {
        pq.window_5h.as_ref().or(pq.window_7d.as_ref())
    } else {
        pq.window_7d.as_ref().or(pq.window_5h.as_ref())
    }
}

fn dual_providers(settings: &Settings) -> Vec<ProviderId> {
    let enabled = settings.enabled_providers();
    if enabled.len() >= 2 {
        enabled.into_iter().take(2).collect()
    } else if enabled.len() == 1 {
        let first = enabled[0];
        let second = if first == ProviderId::Codex {
            ProviderId::Antigravity
        } else {
            ProviderId::Codex
        };
        vec![first, second]
    } else {
        vec![ProviderId::Antigravity, ProviderId::Codex]
    }
}

fn stacked_providers(settings: &Settings) -> Vec<ProviderId> {
    let enabled = settings.enabled_providers();
    if enabled.is_empty() {
        vec![ProviderId::Antigravity]
    } else {
        enabled
    }
}

pub fn compute_layout(settings: &Settings, data: &AppData) -> TaskbarLayout {
    if data.quota.syncing && data.quota.providers.is_empty() {
        return TaskbarLayout {
            width: 168.0,
            height: TASKBAR_HEIGHT,
            hits: vec![TaskbarHitRegion {
                rect: RectF::new(0.0, 0.0, 168.0, TASKBAR_HEIGHT),
                hit: TaskbarHit::ToggleFlyout,
            }],
        };
    }
    if data.quota.error.is_some() && !has_any_connected(&data.quota.providers) {
        return TaskbarLayout {
            width: 152.0,
            height: TASKBAR_HEIGHT,
            hits: vec![TaskbarHitRegion {
                rect: RectF::new(0.0, 0.0, 152.0, TASKBAR_HEIGHT),
                hit: TaskbarHit::RetryOffline,
            }],
        };
    }

    let (status_w, _) = status_segment_width(settings, data.tasks.running.len(), data.tasks.failed.len());
    let mut hits = Vec::new();
    let cursor_x = OUTER_PAD + status_w + SEG_GAP;

    let quota_w = match settings.layout_mode {
        LayoutMode::Single => {
            let show_both = settings.quota_windows == QuotaWindows::Both;
            if show_both { 164.0 } else { 94.0 }
        }
        LayoutMode::Dual5h => {
            let list = dual_providers(settings);
            if list.len() >= 2 { 192.0 } else { 94.0 }
        }
        LayoutMode::StackedAll => {
            let count = stacked_providers(settings).len();
            let cell_w = 100.0;
            let sep_w = 16.0;
            let pad_x = 12.0 * 2.0;
            pad_x + (count as f32) * cell_w + ((count.saturating_sub(1)) as f32) * sep_w
        }
        LayoutMode::Switcher => {
            let tabs_w = 92.0;
            for (i, pid) in ProviderId::ALL.iter().enumerate() {
                hits.push(TaskbarHitRegion {
                    rect: RectF::new(cursor_x + 2.0 + (i as f32) * 30.0, OUTER_PAD + 2.0, 28.0, 28.0),
                    hit: TaskbarHit::SwitchProvider(*pid),
                });
            }
            let show_both = settings.quota_windows == QuotaWindows::Both;
            let focused_w = if show_both { 136.0 } else { 72.0 };
            tabs_w + SEG_GAP + focused_w
        }
    };

    let total_w = OUTER_PAD + status_w + SEG_GAP + quota_w + OUTER_PAD;
    hits.insert(
        0,
        TaskbarHitRegion {
            rect: RectF::new(0.0, 0.0, total_w, TASKBAR_HEIGHT),
            hit: TaskbarHit::ToggleFlyout,
        },
    );

    TaskbarLayout {
        width: total_w,
        height: TASKBAR_HEIGHT,
        hits,
    }
}

pub fn hit_test(layout: &TaskbarLayout, x: f32, y: f32) -> TaskbarHit {
    // Check specific inner controls (switcher icon tabs) before the outer toggle region.
    for region in layout.hits.iter().rev() {
        if region.rect.contains(x, y) {
            return region.hit;
        }
    }
    TaskbarHit::None
}

fn has_any_connected(providers: &std::collections::HashMap<ProviderId, ProviderQuota>) -> bool {
    providers.values().any(|p| p.connected)
}

pub fn draw_provider_icon(canvas: &Canvas, id: ProviderId, x: f32, y: f32, size: f32, is_light: bool, opacity: f32) {
    let icon = match id {
        ProviderId::Antigravity => &canvas.gfx.icon_antigravity,
        ProviderId::ClaudeCode => &canvas.gfx.icon_claude,
        ProviderId::Codex => {
            if is_light {
                &canvas.gfx.icon_openai_light
            } else {
                &canvas.gfx.icon_openai_dark
            }
        }
    };
    canvas.draw_decoded_icon(icon, x, y, size, opacity);
}

pub fn render(
    canvas: &Canvas,
    _gfx: &GfxContext,
    settings: &Settings,
    data: &AppData,
    pal: &ThemePalette,
    hovered: bool,
    flyout_open: bool,
    focused: bool,
    hover_tab: Option<ProviderId>,
) -> TaskbarLayout {
    let layout = compute_layout(settings, data);
    let box_rect = RectF::new(0.0, 0.0, layout.width, layout.height);
    let active = flyout_open || hovered;
    let bg = if active { pal.taskbar_glass_active } else { pal.taskbar_glass };

    canvas.fill_round_rect(box_rect, 8.0, bg);
    if focused {
        canvas.stroke_round_rect(
            RectF::new(1.5, 1.5, layout.width - 3.0, layout.height - 3.0),
            6.5,
            pal.focus_ring,
            1.6,
        );
    }

    if data.quota.syncing && data.quota.providers.is_empty() {
        let chip = RectF::new(OUTER_PAD, OUTER_PAD, layout.width - OUTER_PAD * 2.0, SEG_H);
        canvas.fill_round_rect(chip, 6.0, pal.chip_bg);
        canvas.fill_circle(chip.x + 13.0, chip.y + SEG_H * 0.5, 4.0, pal.amber);
        canvas.draw_text(
            "Syncing quota...",
            RectF::new(chip.x + 24.0, chip.y, chip.w - 30.0, SEG_H),
            11.5,
            500,
            pal.text_secondary,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        return layout;
    }

    if data.quota.error.is_some() && !has_any_connected(&data.quota.providers) {
        let chip = RectF::new(OUTER_PAD, OUTER_PAD, layout.width - OUTER_PAD * 2.0, SEG_H);
        canvas.fill_round_rect(chip, 6.0, pal.status_fail_bg);
        canvas.draw_icon_fail_triangle(chip.x + 13.0, chip.y + 11.5, 9.0, pal.coral);
        canvas.draw_text(
            "Offline · Retry",
            RectF::new(chip.x + 28.0, chip.y, chip.w - 34.0, SEG_H),
            11.5,
            600,
            pal.coral,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        return layout;
    }

    let run = data.tasks.running.len();
    let fail = data.tasks.failed.len();
    let (status_w, show_fail) = status_segment_width(settings, run, fail);
    let status_rect = RectF::new(OUTER_PAD, OUTER_PAD, status_w, SEG_H);
    let status_bg = if fail > 0 { pal.status_fail_bg } else { pal.chip_bg };
    canvas.fill_round_rect(status_rect, 6.0, status_bg);

    let dot_color = if run > 0 { pal.mint } else { pal.text_dim };
    canvas.fill_circle(status_rect.x + 12.5, status_rect.y + SEG_H * 0.5, 4.0, dot_color);
    let run_str = run.to_string();
    canvas.draw_text(
        &run_str,
        RectF::new(status_rect.x + 20.0, status_rect.y, 18.0, SEG_H),
        12.0,
        600,
        if run > 0 { pal.text_primary } else { pal.text_muted },
        DWRITE_TEXT_ALIGNMENT_LEADING,
        true,
    );

    if show_fail {
        let fx = status_rect.x + status_w - 25.0;
        let fail_color = if fail > 0 { pal.coral } else { pal.text_dim };
        canvas.draw_icon_fail_triangle(fx, status_rect.y + 11.5, 9.0, fail_color);
        let fail_str = fail.to_string();
        canvas.draw_text(
            &fail_str,
            RectF::new(fx + 12.0, status_rect.y, 16.0, SEG_H),
            12.0,
            600,
            fail_color,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
        );
    }

    let qx = OUTER_PAD + status_w + SEG_GAP;
    let qw = layout.width - qx - OUTER_PAD;

    match settings.layout_mode {
        LayoutMode::Single => {
            let seg = RectF::new(qx, OUTER_PAD, qw, SEG_H);
            canvas.fill_round_rect(seg, 6.0, pal.chip_bg);
            draw_provider_icon(canvas, ProviderId::Antigravity, seg.x + 11.0, seg.y + 8.0, 16.0, pal.is_light, 1.0);
            let pq = data.quota.provider(ProviderId::Antigravity);
            draw_single_metrics(canvas, pq, seg.x + 37.0, seg.y, seg.w - 48.0, settings, pal);
        }
        LayoutMode::Dual5h => {
            let seg = RectF::new(qx, OUTER_PAD, qw, SEG_H);
            canvas.fill_round_rect(seg, 6.0, pal.chip_bg);
            let list = dual_providers(settings);
            let mut mx = seg.x + 12.0;
            for (idx, pid) in list.iter().enumerate() {
                if idx > 0 {
                    canvas.fill_rect(RectF::new(mx + 6.0, seg.y + 7.0, 1.0, 18.0), pal.settings_divider.with_alpha(0x28));
                    mx += 18.0;
                }
                draw_provider_icon(canvas, *pid, mx, seg.y + 8.0, 16.0, pal.is_light, 1.0);
                let win = data.quota.provider(*pid).and_then(|p| primary_metric_window(p, true));
                draw_metric_pair(canvas, win, "5h", mx + 23.0, seg.y + 6.5, 48.0, true, settings.quota_format, pal);
                mx += 76.0;
            }
        }
        LayoutMode::StackedAll => {
            let seg = RectF::new(qx, OUTER_PAD, qw, SEG_H);
            canvas.fill_round_rect(seg, 6.0, pal.chip_bg);
            let list = stacked_providers(settings);
            let mut mx = seg.x + 12.0;
            for (idx, pid) in list.iter().enumerate() {
                if idx > 0 {
                    canvas.fill_rect(RectF::new(mx + 4.0, seg.y + 5.0, 1.0, 22.0), pal.settings_divider.with_alpha(0x28));
                    mx += 16.0;
                }
                draw_provider_icon(canvas, *pid, mx, seg.y + 8.0, 16.0, pal.is_light, 1.0);
                let pq = data.quota.provider(*pid);
                draw_stacked_rows(
                    canvas,
                    pq.and_then(|p| p.window_5h.as_ref()),
                    pq.and_then(|p| p.window_7d.as_ref()),
                    mx + 23.0,
                    seg.y + 3.0,
                    77.0,
                    settings.quota_format,
                    pal,
                );
                mx += 100.0;
            }
        }
        LayoutMode::Switcher => {
            let tabs_rect = RectF::new(qx, OUTER_PAD, 92.0, SEG_H);
            canvas.fill_round_rect(tabs_rect, 6.0, pal.chip_bg);
            for (i, pid) in ProviderId::ALL.iter().enumerate() {
                let tab = RectF::new(tabs_rect.x + 2.0 + (i as f32) * 30.0, tabs_rect.y + 2.0, 28.0, 28.0);
                let is_active = settings.switcher_provider == *pid;
                let is_hover = hover_tab == Some(*pid);
                if is_active {
                    canvas.fill_round_rect(tab, 5.0, pal.chip_hover);
                } else if is_hover {
                    canvas.fill_round_rect(tab, 5.0, pal.settings_input);
                }
                let opacity = if is_active { 1.0 } else if is_hover { 0.78 } else { 0.45 };
                draw_provider_icon(canvas, *pid, tab.x + 6.5, tab.y + 6.5, 15.0, pal.is_light, opacity);
            }

            let fx = qx + 92.0 + SEG_GAP;
            let fw = layout.width - fx - OUTER_PAD;
            let seg = RectF::new(fx, OUTER_PAD, fw, SEG_H);
            canvas.fill_round_rect(seg, 6.0, pal.chip_bg);
            let pq = data.quota.provider(settings.switcher_provider);
            draw_single_metrics(canvas, pq, seg.x + 12.0, seg.y, seg.w - 24.0, settings, pal);
        }
    }

    layout
}

fn draw_single_metrics(
    canvas: &Canvas,
    pq: Option<&ProviderQuota>,
    x: f32,
    seg_y: f32,
    avail_w: f32,
    settings: &Settings,
    pal: &ThemePalette,
) {
    let w5 = pq.and_then(|p| p.window_5h.as_ref());
    let w7 = pq.and_then(|p| p.window_7d.as_ref());
    match settings.quota_windows {
        QuotaWindows::Both => {
            draw_metric_pair(canvas, w5, "5h", x, seg_y + 6.5, 48.0, true, settings.quota_format, pal);
            let div_x = x + (avail_w * 0.5).round();
            canvas.fill_rect(RectF::new(div_x, seg_y + 7.0, 1.0, 18.0), pal.settings_divider.with_alpha(0x28));
            draw_metric_pair(canvas, w7, "7d", div_x + 9.0, seg_y + 6.5, 48.0, false, settings.quota_format, pal);
        }
        QuotaWindows::Only5h => {
            draw_metric_pair(canvas, w5, "5h", x, seg_y + 6.5, 52.0, true, settings.quota_format, pal);
        }
        QuotaWindows::OnlyWeekly => {
            draw_metric_pair(canvas, w7, "7d", x, seg_y + 6.5, 52.0, false, settings.quota_format, pal);
        }
    }
}

fn draw_metric_pair(
    canvas: &Canvas,
    win: Option<&QuotaWindow>,
    fallback_tag: &str,
    x: f32,
    y: f32,
    w: f32,
    is_primary_5h: bool,
    format: QuotaFormat,
    pal: &ThemePalette,
) {
    let tag = win.map(|v| v.short_tag.as_str()).unwrap_or(fallback_tag);
    canvas.draw_text(
        tag,
        RectF::new(x, y - 0.5, 20.0, 13.0),
        10.5,
        500,
        pal.text_muted,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );

    let (pct_str, pct_val, fill_color, val_color) = match win {
        Some(v) => {
            let (s, n) = format_pct(v, format);
            let low = is_low_window(v);
            (
                s,
                n,
                bar_color(v, is_primary_5h, pal),
                if low { pal.coral } else { pal.text_primary },
            )
        }
        None => ("--".to_string(), 0.0, pal.track, pal.text_dim),
    };

    canvas.draw_text(
        &pct_str,
        RectF::new(x + 15.0, y - 0.5, w - 15.0, 13.0),
        11.0,
        600,
        val_color,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        true,
    );

    let track = RectF::new(x, y + 15.0, w, 3.5);
    canvas.fill_round_rect(track, 1.75, pal.track);
    if win.is_some() && pct_val > 0.0 {
        let fill_w = (w * (pct_val as f32 / 100.0)).clamp(3.5, w);
        canvas.fill_round_rect(RectF::new(x, y + 15.0, fill_w, 3.5), 1.75, fill_color);
    }
}

fn draw_stacked_rows(
    canvas: &Canvas,
    w5: Option<&QuotaWindow>,
    w7: Option<&QuotaWindow>,
    x: f32,
    y: f32,
    w: f32,
    format: QuotaFormat,
    pal: &ThemePalette,
) {
    let rows = [(w5, "5h", true, 0.0f32), (w7, "7d", false, 13.5f32)];
    for (win, tag_fb, is_5h, dy) in rows {
        let ry = y + dy;
        let tag = win.map(|v| v.short_tag.as_str()).unwrap_or(tag_fb);
        canvas.draw_text(
            tag,
            RectF::new(x, ry, 18.0, 12.5),
            9.5,
            500,
            pal.text_muted,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        let track_x = x + 19.0;
        let track_w = 32.0;
        let track_y = ry + 4.5;
        canvas.fill_round_rect(RectF::new(track_x, track_y, track_w, 3.5), 1.75, pal.track);
        let (num_str, val_color) = match win {
            Some(v) => {
                let (s, n) = format_pct(v, format);
                let fill_w = (track_w * (n as f32 / 100.0)).clamp(3.0, track_w);
                if n > 0.0 {
                    canvas.fill_round_rect(
                        RectF::new(track_x, track_y, fill_w, 3.5),
                        1.75,
                        bar_color(v, is_5h, pal),
                    );
                }
                (s.trim_end_matches('%').to_string(), if is_low_window(v) { pal.coral } else { pal.text_primary })
            }
            None => ("--".to_string(), pal.text_dim),
        };
        canvas.draw_text(
            &num_str,
            RectF::new(track_x + track_w + 3.0, ry, w - (19.0 + track_w + 3.0), 12.5),
            10.0,
            600,
            val_color,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            true,
        );
    }
}
