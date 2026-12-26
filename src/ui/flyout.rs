use crate::config::{ProviderId, QuotaFormat, QuotaWindows, Settings};
use crate::data::quota::{
    compute_pace, format_age, format_reset_in, pace_remaining_pct, ProviderQuota, QuotaPace,
    QuotaSource, QuotaWindow,
};
use crate::data::tasks::TaskState;
use crate::data::AppData;
use crate::theme::ThemePalette;
use crate::ui::d2d::{Canvas, RectF};
use crate::ui::taskbar::{draw_provider_icon, format_pct, is_low_window};
use chrono::{Local, Utc};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};

pub const FLYOUT_WIDTH: f32 = 360.0;
const PAD: f32 = 17.0;
const INNER_W: f32 = FLYOUT_WIDTH - PAD * 2.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlyoutAction {
    OpenSettings,
    RetryTask(String),
    OpenT3Code,
    Refresh,
}

#[derive(Debug, Clone)]
pub struct FlyoutButton {
    pub rect: RectF,
    pub action: FlyoutAction,
}

#[derive(Debug, Clone)]
pub struct FlyoutLayout {
    pub total_content_h: f32,
    pub buttons: Vec<FlyoutButton>,
}

pub fn render(
    canvas: &Canvas,
    settings: &Settings,
    data: &AppData,
    pal: &ThemePalette,
    scroll_y: f32,
    hover_idx: Option<usize>,
    focus_idx: Option<usize>,
    view_h: f32,
) -> FlyoutLayout {
    let mut buttons = Vec::new();
    let now_utc = Utc::now();

    canvas.fill_round_rect(RectF::new(0.5, 0.5, FLYOUT_WIDTH - 1.0, view_h - 1.0), 12.0, pal.flyout_glass);
    canvas.stroke_round_rect(RectF::new(0.5, 0.5, FLYOUT_WIDTH - 1.0, view_h - 1.0), 12.0, pal.flyout_border, 1.0);

    let mut y = PAD - scroll_y;

    canvas.draw_text(
        "T3 Code Navbar",
        RectF::new(PAD, y, INNER_W - 40.0, 17.0),
        13.0,
        600,
        pal.text_primary,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );

    let subtitle = if data.quota.demo {
        "Sample data · Antigravity".to_string()
    } else if data.quota.syncing {
        "Refreshing quota...".to_string()
    } else if data.quota.error.is_some() && !data.quota.providers.values().any(|p| p.connected) {
        "Offline · Quota source unavailable".to_string()
    } else {
        let mut has_direct = false;
        let mut has_cached = false;
        let mut newest = None;
        for pid in settings.enabled_providers() {
            if let Some(p) = data.quota.provider(pid).filter(|p| p.connected) {
                match p.source {
                    QuotaSource::DirectCli => has_direct = true,
                    QuotaSource::T3Cached => has_cached = true,
                    QuotaSource::Demo | QuotaSource::Unavailable => {}
                }
                if let Some(ts) = p.checked_at {
                    if newest.is_none_or(|cur| ts > cur) {
                        newest = Some(ts);
                    }
                }
            }
        }
        let age_opt = newest
            .or(data.quota.fetched_at)
            .map(|ts| format_age(ts, Local::now()));
        let prefix = match (has_direct, has_cached) {
            (true, true) => "Direct + T3 cache",
            (true, false) => "Live · Direct CLI",
            (false, true) => "Cached · T3 Code",
            (false, false) => "T3 Code",
        };
        match age_opt {
            Some(age) => format!("{prefix} · {age}"),
            None => prefix.to_string(),
        }
    };
    canvas.draw_text(
        &subtitle,
        RectF::new(PAD, y + 16.0, INNER_W - 40.0, 14.0),
        10.5,
        400,
        pal.text_muted,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );

    let gear_rect = RectF::new(PAD + INNER_W - 30.0, y, 30.0, 30.0);
    let gear_idx = buttons.len();
    let gear_bg = if hover_idx == Some(gear_idx) { pal.chip_hover } else { pal.chip_bg };
    canvas.fill_round_rect(gear_rect, 6.0, gear_bg);
    canvas.stroke_round_rect(gear_rect, 6.0, pal.flyout_card_border, 1.0);
    canvas.draw_icon_gear(gear_rect.x + 8.0, gear_rect.y + 8.0, 14.0, pal.text_secondary);
    if focus_idx == Some(gear_idx) {
        canvas.draw_focus_ring(gear_rect, 6.0, pal.focus_ring);
    }
    buttons.push(FlyoutButton {
        rect: gear_rect,
        action: FlyoutAction::OpenSettings,
    });

    y += 44.0;

    let enabled = settings.enabled_providers();
    if enabled.is_empty() {
        let empty = RectF::new(PAD, y, INNER_W, 54.0);
        canvas.fill_round_rect(empty, 10.0, pal.flyout_card_bg);
        canvas.stroke_round_rect(empty, 10.0, pal.flyout_card_border, 1.0);
        canvas.draw_text_wrapped(
            "No providers enabled. Open Settings to enable Antigravity, Claude Code, or Codex.",
            RectF::new(empty.x + 13.0, empty.y + 8.0, empty.w - 26.0, empty.h - 16.0),
            11.0,
            400,
            pal.text_muted,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        y += 66.0;
    } else {
        for pid in enabled {
            let pq = data.quota.provider(pid);
            let card_h = measure_provider_card_h(pid, pq, settings);
            let card = RectF::new(PAD, y, INNER_W, card_h);
            canvas.fill_round_rect(card, 10.0, pal.flyout_card_bg);
            canvas.stroke_round_rect(card, 10.0, pal.flyout_card_border, 1.0);
            draw_provider_card(canvas, pid, pq, card, settings, pal, now_utc);
            y += card_h + 12.0;
        }
    }

    if settings.show_dollar_cost {
        let cost_card = RectF::new(PAD, y, INNER_W, 44.0);
        canvas.fill_round_rect(cost_card, 10.0, pal.flyout_card_bg);
        canvas.stroke_round_rect(cost_card, 10.0, pal.flyout_card_border, 1.0);
        canvas.draw_text(
            "API-equivalent cost",
            RectF::new(cost_card.x + 13.0, cost_card.y + 7.0, 140.0, 14.0),
            11.0,
            500,
            pal.text_secondary,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        let (cost_str, meta_str) = match &data.quota.cost {
            Some(c) => {
                let savings = c
                    .cache_savings_usd
                    .map(|s| format!("Saved ${s:.2} cache · {}", c.since_day))
                    .unwrap_or_else(|| c.since_day.clone());
                (format!("${:.2}", c.cost_usd), savings)
            }
            None => ("Unavailable".to_string(), "Enable in T3 CLI or refresh".to_string()),
        };
        canvas.draw_text(
            &cost_str,
            RectF::new(cost_card.x + INNER_W - 110.0, cost_card.y + 7.0, 97.0, 14.0),
            11.5,
            600,
            pal.text_primary,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            true,
        );
        canvas.draw_text(
            &meta_str,
            RectF::new(cost_card.x + 13.0, cost_card.y + 23.0, INNER_W - 26.0, 13.0),
            9.5,
            400,
            pal.text_dim,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
        );
        y += 56.0;
    }

    canvas.draw_text(
        "Active tasks",
        RectF::new(PAD, y, 160.0, 15.0),
        11.0,
        600,
        pal.text_secondary,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 22.0;

    if !data.tasks.source_available {
        canvas.draw_text_wrapped(
            "Task status source unavailable. Run T3 Code to see active threads.",
            RectF::new(PAD, y, INNER_W, 28.0),
            10.5,
            400,
            pal.text_muted,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        y += 32.0;
    } else if data.tasks.running.is_empty() && data.tasks.failed.is_empty() {
        canvas.draw_text(
            "No active tasks. Running and failed threads appear here.",
            RectF::new(PAD, y, INNER_W, 20.0),
            10.5,
            400,
            pal.text_dim,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        y += 26.0;
    } else {
        for item in data.tasks.running.iter().take(4) {
            let row = RectF::new(PAD, y, INNER_W, 25.0);
            canvas.fill_round_rect(row, 5.0, pal.chip_bg);
            canvas.fill_circle(row.x + 10.0, row.y + 12.5, 3.5, pal.mint);
            canvas.draw_text(
                &truncate(&item.title, 34),
                RectF::new(row.x + 20.0, row.y, row.w - 82.0, 25.0),
                11.0,
                500,
                pal.text_primary,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let st_label = if item.status == TaskState::Waiting { "Waiting" } else { "Running" };
            canvas.draw_text(
                st_label,
                RectF::new(row.x + row.w - 60.0, row.y, 50.0, 25.0),
                10.0,
                600,
                pal.mint,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                false,
            );
            y += 29.0;
        }
        for item in data.tasks.failed.iter().take(4) {
            let row = RectF::new(PAD, y, INNER_W, 29.0);
            canvas.fill_round_rect(row, 5.0, pal.coral_bg);
            canvas.draw_icon_fail_triangle(row.x + 9.0, row.y + 10.0, 9.0, pal.coral);
            canvas.draw_text(
                &truncate(&item.title, 30),
                RectF::new(row.x + 23.0, row.y, row.w - 78.0, 29.0),
                11.0,
                500,
                pal.text_primary,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let retry_rect = RectF::new(row.x + row.w - 50.0, row.y + 6.0, 44.0, 17.0);
            let r_idx = buttons.len();
            let r_bg = if hover_idx == Some(r_idx) { pal.chip_hover } else { pal.chip_bg };
            canvas.fill_round_rect(retry_rect, 4.0, r_bg);
            canvas.stroke_round_rect(retry_rect, 4.0, pal.flyout_card_border, 1.0);
            canvas.draw_text(
                if item.retrying { "..." } else { "Retry" },
                retry_rect,
                9.5,
                600,
                pal.text_primary,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            if focus_idx == Some(r_idx) {
                canvas.draw_focus_ring(retry_rect, 4.0, pal.focus_ring);
            }
            buttons.push(FlyoutButton {
                rect: retry_rect,
                action: FlyoutAction::RetryTask(item.thread_id.clone()),
            });
            y += 33.0;
        }
    }

    if let Some(err) = &data.last_retry_error {
        canvas.draw_text_wrapped(
            err,
            RectF::new(PAD, y, INNER_W, 18.0),
            9.5,
            500,
            pal.coral,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        y += 20.0;
    }

    y += 8.0;
    let open_rect = RectF::new(PAD, y, INNER_W - 81.0, 34.0);
    let open_idx = buttons.len();
    canvas.fill_round_rect(open_rect, 6.0, pal.accent);
    canvas.draw_text(
        "Open T3 Code",
        open_rect,
        11.5,
        600,
        pal.on_accent,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    if focus_idx == Some(open_idx) {
        canvas.draw_focus_ring(open_rect, 6.0, pal.focus_ring);
    }
    buttons.push(FlyoutButton {
        rect: open_rect,
        action: FlyoutAction::OpenT3Code,
    });

    let ref_rect = RectF::new(PAD + INNER_W - 73.0, y, 73.0, 34.0);
    let ref_idx = buttons.len();
    let ref_bg = if hover_idx == Some(ref_idx) { pal.chip_hover } else { pal.chip_bg };
    canvas.fill_round_rect(ref_rect, 6.0, ref_bg);
    canvas.stroke_round_rect(ref_rect, 6.0, pal.flyout_card_border, 1.0);
    canvas.draw_text(
        if data.quota.syncing { "Syncing..." } else { "Refresh" },
        ref_rect,
        11.5,
        600,
        pal.text_primary,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    if focus_idx == Some(ref_idx) {
        canvas.draw_focus_ring(ref_rect, 6.0, pal.focus_ring);
    }
    buttons.push(FlyoutButton {
        rect: ref_rect,
        action: FlyoutAction::Refresh,
    });

    y += 34.0 + PAD;

    FlyoutLayout {
        total_content_h: y + scroll_y,
        buttons,
    }
}

pub fn measure_height(settings: &Settings, data: &AppData) -> f32 {
    let mut h = PAD + 44.0;
    let enabled = settings.enabled_providers();
    if enabled.is_empty() {
        h += 66.0;
    } else {
        for pid in enabled {
            h += measure_provider_card_h(pid, data.quota.provider(pid), settings) + 12.0;
        }
    }
    if settings.show_dollar_cost {
        h += 56.0;
    }
    h += 22.0;
    if !data.tasks.source_available {
        h += 32.0;
    } else if data.tasks.running.is_empty() && data.tasks.failed.is_empty() {
        h += 26.0;
    } else {
        h += (data.tasks.running.len().min(4) as f32) * 29.0;
        h += (data.tasks.failed.len().min(4) as f32) * 33.0;
    }
    if data.last_retry_error.is_some() {
        h += 20.0;
    }
    h + 8.0 + 34.0 + PAD
}

fn measure_provider_card_h(pid: ProviderId, pq: Option<&ProviderQuota>, settings: &Settings) -> f32 {
    let connected = pq.is_some_and(|p| p.connected);
    if !connected {
        return 62.0;
    }
    let mut h = 13.0 + 24.0;
    match settings.quota_windows {
        QuotaWindows::Both => h += 52.0 + 52.0,
        QuotaWindows::Only5h | QuotaWindows::OnlyWeekly => h += 52.0,
    }
    if pid == ProviderId::Antigravity && settings.show_ag_3p_quota && pq.and_then(|p| p.third_party_7d.as_ref()).is_some() {
        h += 12.0 + 48.0;
    }
    h + 13.0
}

fn draw_provider_card(
    canvas: &Canvas,
    pid: ProviderId,
    pq: Option<&ProviderQuota>,
    card: RectF,
    settings: &Settings,
    pal: &ThemePalette,
    now_utc: chrono::DateTime<Utc>,
) {
    let ix = card.x + 13.0;
    let iw = card.w - 26.0;
    let mut y = card.y + 13.0;

    draw_provider_icon(canvas, pid, ix, y, 16.0, pal.is_light, 1.0);
    canvas.draw_text(
        pid.display_name(),
        RectF::new(ix + 23.0, y, 160.0, 16.0),
        12.0,
        600,
        pal.text_primary,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );

    let (status_txt, status_fg, show_live_dot) = match pq {
        Some(p) if p.connected => match p.source {
            QuotaSource::DirectCli => ("Live", pal.text_secondary, true),
            QuotaSource::T3Cached => ("Cached", pal.text_muted, false),
            QuotaSource::Demo => ("Sample", pal.text_muted, false),
            QuotaSource::Unavailable => ("Unavailable", pal.text_dim, false),
        },
        _ => ("Unavailable", pal.text_dim, false),
    };
    let status_rect = RectF::new(ix + iw - 74.0, y, 74.0, 16.0);
    canvas.draw_text(
        status_txt,
        status_rect,
        10.0,
        500,
        status_fg,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        false,
    );
    if show_live_dot {
        canvas.fill_circle(ix + iw - 28.0, y + 8.0, 2.5, pal.mint);
    }

    y += 26.0;

    let Some(p) = pq.filter(|p| p.connected) else {
        let note = pq
            .and_then(|p| p.note.as_deref())
            .unwrap_or("Not connected in T3 Code");
        canvas.draw_text(
            note,
            RectF::new(ix, y, iw, 16.0),
            10.5,
            400,
            pal.text_dim,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        return;
    };

    let show_5h = matches!(settings.quota_windows, QuotaWindows::Both | QuotaWindows::Only5h);
    let show_7d = matches!(settings.quota_windows, QuotaWindows::Both | QuotaWindows::OnlyWeekly);

    if show_5h {
        let label = if pid == ProviderId::Antigravity { "Gemini" } else { "Session" };
            draw_quota_row(
                canvas,
                label,
                "5h",
                p.window_5h.as_ref(),
                ix,
                y,
                iw,
                true,
                settings,
                pal,
                now_utc,
                None,
            );
            y += 52.0;
        }

        if show_7d {
            let label = if pid == ProviderId::Antigravity { "Gemini" } else { "Weekly" };
            draw_quota_row(
                canvas,
                label,
                p.window_7d.as_ref().map(|w| w.short_tag.as_str()).unwrap_or("7d"),
                p.window_7d.as_ref(),
                ix,
                y,
                iw,
                false,
                settings,
                pal,
                now_utc,
                None,
            );
            y += 52.0;
        }

        if pid == ProviderId::Antigravity && settings.show_ag_3p_quota {
            if let Some(tp) = p.third_party_7d.as_ref() {
                canvas.fill_rect(RectF::new(ix, y - 2.0, iw, 1.0), pal.settings_divider);
                y += 9.0;
                draw_quota_row(
                    canvas,
                    "3P models",
                    tp.short_tag.as_str(),
                    Some(tp),
                    ix,
                    y,
                    iw,
                    false,
                    settings,
                    pal,
                    now_utc,
                    Some("Third-party quota inside AG"),
                );
            }
        }
}

#[allow(clippy::too_many_arguments)]
fn draw_quota_row(
    canvas: &Canvas,
    title: &str,
    tag: &str,
    win: Option<&QuotaWindow>,
    x: f32,
    y: f32,
    w: f32,
    _is_primary_5h: bool,
    settings: &Settings,
    pal: &ThemePalette,
    now_utc: chrono::DateTime<Utc>,
    custom_meta: Option<&str>,
) {
    let format = settings.quota_format;
    canvas.draw_text(
        title,
        RectF::new(x, y, 76.0, 16.0),
        11.0,
        500,
        pal.text_primary,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let title_w = if title == "3P models" { 62.0 } else { 46.0 };
    let tag_rect = RectF::new(x + title_w, y, 26.0, 16.0);
    canvas.fill_round_rect(tag_rect, 4.0, pal.chip_bg);
    canvas.draw_text(tag, tag_rect, 9.0, 600, pal.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER, false);

    if settings.show_pace_indicator {
        if let Some(pace) = win.and_then(|v| compute_pace(v, now_utc)) {
            let base_x = tag_rect.x + tag_rect.w + 7.0;
            let pace_x = if settings.show_pace_arrow {
                let dir = match pace {
                    QuotaPace::AheadPace => 1,
                    QuotaPace::OnPace => 0,
                    QuotaPace::UnderPace => -1,
                };
                canvas.draw_icon_pace_trend(base_x, y + 2.5, 11.0, dir, pal.text_muted);
                base_x + 15.0
            } else {
                base_x
            };
            let pace_w = (x + w - 82.0 - pace_x).max(0.0);
            canvas.draw_text(
                pace.label(),
                RectF::new(pace_x, y, pace_w, 16.0),
                9.5,
                500,
                pal.text_muted,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
        }
    }

    let (val_txt, pct_num, low, fill_col) = match win {
        Some(v) => {
            let (s, n) = format_pct(v, format);
            let suffix = match format {
                QuotaFormat::Remaining => "left",
                QuotaFormat::Used => "used",
            };
            let is_low = is_low_window(v);
            let fc = if is_low { pal.coral } else { pal.neutral_bar };
            (format!("{s} {suffix}"), n, is_low, fc)
        }
        None => ("No data".to_string(), 0.0, false, pal.track),
    };
    canvas.draw_text(
        &val_txt,
        RectF::new(x + w - 92.0, y, 92.0, 16.0),
        11.0,
        600,
        if low { pal.coral } else { pal.text_primary },
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        true,
    );

    let track = RectF::new(x, y + 21.0, w, 5.0);
    canvas.fill_round_rect(track, 2.5, pal.track);
    if win.is_some() && pct_num > 0.0 {
        let fw = (w * (pct_num as f32 / 100.0)).clamp(5.0, w);
        canvas.fill_round_rect(RectF::new(x, y + 21.0, fw, 5.0), 2.5, fill_col);
    }
    if settings.show_pace_indicator {
        if let Some(time_left) = win.and_then(|v| pace_remaining_pct(v, now_utc)) {
            let expected_pct = match format {
                QuotaFormat::Remaining => time_left,
                QuotaFormat::Used => 100.0 - time_left,
            };
            let tick_x = x + (w * (expected_pct as f32 / 100.0)).clamp(3.0, w - 3.0);
            canvas.fill_round_rect(
                RectF::new(tick_x - 0.75, y + 19.5, 1.5, 8.0),
                0.75,
                pal.text_primary.with_alpha(0xB8),
            );
        }
    }

    let left_meta = custom_meta
        .map(str::to_string)
        .or_else(|| win.and_then(|v| format_reset_in(v.resets_at, now_utc)))
        .unwrap_or_else(|| "No reset timestamp".to_string());
    canvas.draw_text(
        &left_meta,
        RectF::new(x, y + 30.0, w - 92.0, 13.0),
        9.5,
        400,
        pal.text_dim,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        true,
    );

    if low {
        canvas.draw_text(
            "Low remaining",
            RectF::new(x + w - 92.0, y + 30.0, 92.0, 13.0),
            9.5,
            600,
            pal.coral,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            false,
        );
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(3)).collect();
        out.push_str("...");
        out
    }
}
