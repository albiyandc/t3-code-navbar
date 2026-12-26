use crate::config::{ProviderId, Settings};
use chrono::{DateTime, Local, Utc};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaSource {
    DirectCli,
    T3Cached,
    Demo,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaPace {
    UnderPace,
    OnPace,
    AheadPace,
}

impl QuotaPace {
    pub fn label(self) -> &'static str {
        match self {
            Self::UnderPace => "Under pace",
            Self::OnPace => "On pace",
            Self::AheadPace => "Ahead of pace",
        }
    }
}

#[derive(Debug, Clone)]
pub struct QuotaWindow {
    pub label: String,
    pub short_tag: String,
    pub remaining_pct: f64,
    pub used_pct: f64,
    pub resets_at: Option<DateTime<Utc>>,
    pub window_duration_mins: Option<f64>,
}

pub fn elapsed_fraction(win: &QuotaWindow, now: DateTime<Utc>) -> Option<f64> {
    let total_mins = win.window_duration_mins.filter(|&m| m > 0.0)?;
    let resets_at = win.resets_at?;
    let duration_ms = total_mins * 60_000.0;
    let rem_ms = (resets_at - now).num_milliseconds() as f64;
    Some(((duration_ms - rem_ms) / duration_ms).clamp(0.0, 1.0))
}

pub fn pace_remaining_pct(win: &QuotaWindow, now: DateTime<Utc>) -> Option<f64> {
    elapsed_fraction(win, now).map(|e| ((1.0 - e) * 100.0).round())
}

// Matches T3 Code's pace classifier: +/-5% deadzone against clamped elapsed window time.
pub fn compute_pace(win: &QuotaWindow, now: DateTime<Utc>) -> Option<QuotaPace> {
    let elapsed = elapsed_fraction(win, now)?;
    let delta = win.used_pct - elapsed * 100.0;
    if delta > 5.0 {
        Some(QuotaPace::AheadPace)
    } else if delta < -5.0 {
        Some(QuotaPace::UnderPace)
    } else {
        Some(QuotaPace::OnPace)
    }
}

#[derive(Debug, Clone)]
pub struct ProviderQuota {
    #[allow(dead_code)]
    pub id: ProviderId,
    #[allow(dead_code)]
    pub display_name: String,
    pub connected: bool,
    pub status_label: String,
    pub source: QuotaSource,
    pub window_5h: Option<QuotaWindow>,
    pub window_7d: Option<QuotaWindow>,
    pub third_party_7d: Option<QuotaWindow>,
    pub checked_at: Option<DateTime<Local>>,
    pub note: Option<String>,
}

impl ProviderQuota {
    pub fn unavailable(id: ProviderId, note: &str) -> Self {
        Self {
            id,
            display_name: id.display_name().to_string(),
            connected: false,
            status_label: "Unavailable".to_string(),
            source: QuotaSource::Unavailable,
            window_5h: None,
            window_7d: None,
            third_party_7d: None,
            checked_at: None,
            note: Some(note.to_string()),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_low_any(&self) -> bool {
        let low = |w: &Option<QuotaWindow>| w.as_ref().is_some_and(|x| x.remaining_pct <= 20.0);
        low(&self.window_5h) || low(&self.window_7d) || low(&self.third_party_7d)
    }
}

#[derive(Debug, Clone)]
pub struct CostSnapshot {
    pub cost_usd: f64,
    pub cache_savings_usd: Option<f64>,
    pub since_day: String,
}

#[derive(Debug, Clone)]
pub struct QuotaSnapshot {
    pub providers: HashMap<ProviderId, ProviderQuota>,
    pub cost: Option<CostSnapshot>,
    pub cost_error: Option<String>,
    pub syncing: bool,
    pub error: Option<String>,
    pub demo: bool,
    pub fetched_at: Option<DateTime<Local>>,
}

impl QuotaSnapshot {
    pub fn initial_syncing() -> Self {
        Self {
            providers: HashMap::new(),
            cost: None,
            cost_error: None,
            syncing: true,
            error: None,
            demo: false,
            fetched_at: None,
        }
    }

    pub fn provider(&self, id: ProviderId) -> Option<&ProviderQuota> {
        self.providers.get(&id)
    }
}

pub trait QuotaProvider: Send {
    fn fetch_limits(&self, settings: &Settings) -> Result<HashMap<ProviderId, ProviderQuota>, String>;
    fn fetch_cost(&self) -> Result<CostSnapshot, String>;
}

pub struct T3CliQuotaProvider;

pub fn format_age(checked_at: DateTime<Local>, now: DateTime<Local>) -> String {
    let secs = (now - checked_at).num_seconds().max(0);
    if secs < 60 {
        "just now".to_string()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else {
        format!("{}h ago", secs / 3600)
    }
}

fn find_agy_exe() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let candidate = PathBuf::from(local).join("agy").join("bin").join("agy.exe");
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from("agy")
}

fn find_codex_exe() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let candidate = PathBuf::from(local)
            .join("Programs")
            .join("OpenAI")
            .join("Codex")
            .join("bin")
            .join("codex.exe");
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from("codex")
}

pub fn parse_agy_usage_json(raw: &str, checked_at: DateTime<Local>) -> Result<ProviderQuota, String> {
    let trimmed = raw
        .find('{')
        .map(|i| &raw[i..])
        .ok_or_else(|| "No JSON object in agy usage output".to_string())?;
    let root: Value = serde_json::from_str(trimmed)
        .map_err(|e| format!("Invalid agy usage JSON: {e}"))?;
    if root.get("status").and_then(Value::as_str) != Some("SUCCESS") {
        return Err("agy usage returned non-SUCCESS status".to_string());
    }
    let groups = root
        .pointer("/command/data/groups")
        .and_then(Value::as_array)
        .ok_or_else(|| "Missing command.data.groups in agy usage output".to_string())?;

    let mut pq = ProviderQuota {
        id: ProviderId::Antigravity,
        display_name: ProviderId::Antigravity.display_name().to_string(),
        connected: false,
        status_label: "Unavailable".to_string(),
        source: QuotaSource::Unavailable,
        window_5h: None,
        window_7d: None,
        third_party_7d: None,
        checked_at: Some(checked_at),
        note: None,
    };

    for group in groups {
        let group_name = group
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let Some(buckets) = group.get("buckets").and_then(Value::as_array) else {
            continue;
        };
        for bucket in buckets {
            let Some(rem_frac) = bucket.get("remaining_fraction").and_then(Value::as_f64) else {
                continue;
            };
            if !rem_frac.is_finite() {
                continue;
            }
            let remaining_pct = (rem_frac * 100.0).clamp(0.0, 100.0);
            let used_pct = ((1.0 - rem_frac) * 100.0).clamp(0.0, 100.0);
            let id_str = bucket
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let win_str = bucket
                .get("window")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let (short_tag, window_duration_mins, default_label) = match win_str.as_str() {
                "5h" => ("5h", Some(300.0), "Session"),
                "weekly" => ("7d", Some(10_080.0), "Weekly"),
                _ => ("lim", None, "Limit"),
            };
            let label = bucket
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(default_label)
                .to_string();
            let resets_at = bucket
                .get("reset_time")
                .and_then(Value::as_str)
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc)));

            let qw = QuotaWindow {
                label,
                short_tag: short_tag.to_string(),
                remaining_pct,
                used_pct,
                resets_at,
                window_duration_mins,
            };

            let is_3p = id_str.starts_with("3p-")
                || group_name.contains("claude")
                || group_name.contains("gpt");
            if is_3p {
                if win_str == "weekly" || pq.third_party_7d.is_none() {
                    pq.third_party_7d = Some(qw);
                }
            } else if win_str == "5h" {
                pq.window_5h = Some(qw);
            } else if win_str == "weekly" {
                pq.window_7d = Some(qw);
            }
        }
    }

    if pq.window_5h.is_some() || pq.window_7d.is_some() || pq.third_party_7d.is_some() {
        pq.connected = true;
        pq.status_label = "Live".to_string();
        pq.source = QuotaSource::DirectCli;
        Ok(pq)
    } else {
        Err("agy usage returned no quota windows".to_string())
    }
}

fn probe_antigravity_direct(timeout: Duration) -> Result<ProviderQuota, String> {
    let mut child = Command::new(find_agy_exe())
        .args(["usage", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to start agy CLI: {e}"))?;

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let output = child.wait_with_output().map_err(|e| e.to_string())?;
                if !output.status.success() {
                    let err = String::from_utf8_lossy(&output.stderr);
                    let first = err
                        .lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty())
                        .unwrap_or("agy usage failed");
                    return Err(first.to_string());
                }
                let out = String::from_utf8_lossy(&output.stdout);
                return parse_agy_usage_json(&out, Local::now());
            }
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("agy usage timed out".to_string());
                }
                std::thread::sleep(Duration::from_millis(60));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn parse_codex_window(v: &Value, default_label: &str) -> Option<QuotaWindow> {
    let used = v.get("usedPercent").and_then(Value::as_f64)?;
    if !used.is_finite() {
        return None;
    }
    let used_pct = used.clamp(0.0, 100.0);
    let remaining_pct = (100.0 - used_pct).clamp(0.0, 100.0);
    let mins = v.get("windowDurationMins").and_then(Value::as_f64);
    let short_tag = if let Some(m) = mins {
        if m <= 360.0 {
            "5h".to_string()
        } else if m <= 10_800.0 {
            "7d".to_string()
        } else {
            format!("{}d", (m / 1440.0).round() as i64)
        }
    } else {
        "lim".to_string()
    };
    let resets_at = v.get("resetsAt").and_then(|rv| {
        rv.as_i64()
            .or_else(|| rv.as_f64().map(|f| f.round() as i64))
            .and_then(|secs| DateTime::from_timestamp(secs, 0))
    });
    Some(QuotaWindow {
        label: default_label.to_string(),
        short_tag,
        remaining_pct,
        used_pct,
        resets_at,
        window_duration_mins: mins,
    })
}

pub fn parse_codex_rpc_rate_limits(raw: &str, checked_at: DateTime<Local>) -> Result<ProviderQuota, String> {
    let root: Value = serde_json::from_str(raw.trim())
        .map_err(|e| format!("Invalid codex RPC response: {e}"))?;
    if root.get("error").is_some() {
        return Err("codex app-server returned an error".to_string());
    }
    let limits = root
        .pointer("/result/rateLimitsByLimitId/codex")
        .or_else(|| root.pointer("/result/rateLimits"))
        .ok_or_else(|| "Missing rateLimits in codex RPC response".to_string())?;

    let mut pq = ProviderQuota {
        id: ProviderId::Codex,
        display_name: ProviderId::Codex.display_name().to_string(),
        connected: false,
        status_label: "Unavailable".to_string(),
        source: QuotaSource::Unavailable,
        window_5h: None,
        window_7d: None,
        third_party_7d: None,
        checked_at: Some(checked_at),
        note: None,
    };

    for (key, default_label) in [("primary", "Session"), ("secondary", "Weekly")] {
        let Some(entry) = limits.get(key).filter(|v| !v.is_null()) else {
            continue;
        };
        let Some(qw) = parse_codex_window(entry, default_label) else {
            continue;
        };
        let mins = qw.window_duration_mins.unwrap_or(10_080.0);
        if mins <= 600.0 && pq.window_5h.is_none() {
            pq.window_5h = Some(qw);
        } else if pq.window_7d.is_none() {
            pq.window_7d = Some(qw);
        } else if pq.window_5h.is_none() {
            pq.window_5h = Some(qw);
        }
    }

    if pq.window_5h.is_some() || pq.window_7d.is_some() {
        pq.connected = true;
        pq.status_label = "Live".to_string();
        pq.source = QuotaSource::DirectCli;
        Ok(pq)
    } else {
        Err("codex app-server returned no rate limit windows".to_string())
    }
}

fn wait_for_rpc_id(rx: &mpsc::Receiver<String>, target_id: u64, deadline: Instant) -> Result<String, String> {
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err("codex app-server timed out".to_string());
        }
        let line = rx
            .recv_timeout(rem)
            .map_err(|_| "codex app-server closed before responding".to_string())?;
        let Ok(val) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if val.get("id").and_then(Value::as_u64) == Some(target_id) {
            return Ok(line);
        }
    }
}

fn probe_codex_direct(timeout: Duration) -> Result<ProviderQuota, String> {
    let mut child = Command::new(find_codex_exe())
        .arg("app-server")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to start codex CLI: {e}"))?;

    let result = (|| {
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Failed to capture codex stdout".to_string())?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Failed to capture codex stdin".to_string())?;

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });

        let deadline = Instant::now() + timeout;
        let init_msg = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"clientInfo\":{\"name\":\"t3-code-navbar\",\"version\":\"0.1.0\"}}}\n";
        stdin
            .write_all(init_msg.as_bytes())
            .and_then(|_| stdin.flush())
            .map_err(|e| format!("Failed writing codex init: {e}"))?;
        let _ = wait_for_rpc_id(&rx, 1, deadline)?;

        let req_msg = "{\"jsonrpc\":\"2.0\",\"method\":\"initialized\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"account/rateLimits/read\",\"params\":null}\n";
        stdin
            .write_all(req_msg.as_bytes())
            .and_then(|_| stdin.flush())
            .map_err(|e| format!("Failed writing codex rateLimits request: {e}"))?;
        let resp_line = wait_for_rpc_id(&rx, 2, deadline)?;
        parse_codex_rpc_rate_limits(&resp_line, Local::now())
    })();

    // Always tear down the temporary app-server process before returning.
    let _ = child.kill();
    let _ = child.wait();
    result
}

pub fn find_t3_cmd() -> PathBuf {
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let candidate = PathBuf::from(profile).join(".t3").join("bin").join("t3.cmd");
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from("t3")
}

pub fn run_t3_command(args: &[&str], timeout: Duration) -> Result<String, String> {
    let exe = find_t3_cmd();
    let mut cmd = Command::new("cmd.exe");
    cmd.arg("/C")
        .arg(exe)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().map_err(|e| format!("Failed to start t3 CLI: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let output = child.wait_with_output().map_err(|e| e.to_string())?;
                if !output.status.success() {
                    let err = String::from_utf8_lossy(&output.stderr);
                    let first = err
                        .lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty() && *l != "ERROR")
                        .unwrap_or("Command failed");
                    return Err(first.to_string());
                }
                return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
            }
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("t3 CLI timed out".to_string());
                }
                std::thread::sleep(Duration::from_millis(60));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

impl QuotaProvider for T3CliQuotaProvider {
    fn fetch_limits(&self, settings: &Settings) -> Result<HashMap<ProviderId, ProviderQuota>, String> {
        let mut results: HashMap<ProviderId, ProviderQuota> = HashMap::new();
        let mut direct_errors: Vec<String> = Vec::new();
        let mut need_t3_fallback = false;

        if settings.enable_antigravity {
            match probe_antigravity_direct(Duration::from_secs(12)) {
                Ok(pq) => {
                    results.insert(ProviderId::Antigravity, pq);
                }
                Err(err) => {
                    direct_errors.push(err);
                    need_t3_fallback = true;
                }
            }
        }
        if settings.enable_codex {
            match probe_codex_direct(Duration::from_secs(8)) {
                Ok(pq) => {
                    results.insert(ProviderId::Codex, pq);
                }
                Err(err) => {
                    direct_errors.push(err);
                    need_t3_fallback = true;
                }
            }
        }
        if settings.enable_claude_code {
            need_t3_fallback = true;
        }
        if results.is_empty() && !settings.enable_antigravity && !settings.enable_codex && !settings.enable_claude_code {
            need_t3_fallback = true;
        }

        if need_t3_fallback {
            match run_t3_command(&["usage", "limits"], Duration::from_secs(15))
                .and_then(|out| parse_limits_json(&out))
            {
                Ok(cached_map) => {
                    for (pid, pq) in cached_map {
                        results.entry(pid).or_insert(pq);
                    }
                }
                Err(err) => {
                    if results.is_empty() {
                        if direct_errors.is_empty() {
                            return Err(err);
                        }
                        return Err(format!("{}; fallback: {err}", direct_errors.join("; ")));
                    }
                }
            }
        }

        for pid in ProviderId::ALL {
            results.entry(pid).or_insert_with(|| {
                ProviderQuota::unavailable(pid, "Not connected in standalone CLI or T3 Code")
            });
        }

        Ok(results)
    }

    fn fetch_cost(&self) -> Result<CostSnapshot, String> {
        let out = run_t3_command(&["usage", "cost"], Duration::from_secs(20))?;
        parse_cost_json(&out)
    }
}

pub fn parse_limits_json(raw: &str) -> Result<HashMap<ProviderId, ProviderQuota>, String> {
    let trimmed = raw
        .find('{')
        .map(|i| &raw[i..])
        .ok_or_else(|| "No JSON object in t3 usage limits output".to_string())?;
    let root: Value = serde_json::from_str(trimmed)
        .map_err(|e| format!("Invalid usage limits JSON: {e}"))?;

    let mut result = HashMap::new();

    if let Some(accounts) = root.get("accounts").and_then(Value::as_array) {
        for account in accounts {
            let driver = account
                .get("driver")
                .or_else(|| account.get("provider"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let Some(pid) = classify_provider(driver) else {
                continue;
            };
            let checked_at = account
                .get("limits")
                .and_then(|l| l.get("checkedAt"))
                .and_then(Value::as_str)
                .and_then(parse_datetime_local);

            let mut pq = ProviderQuota {
                id: pid,
                display_name: pid.display_name().to_string(),
                connected: false,
                status_label: "Unavailable".to_string(),
                source: QuotaSource::Unavailable,
                window_5h: None,
                window_7d: None,
                third_party_7d: None,
                checked_at,
                note: None,
            };

            if let Some(windows) = account
                .get("limits")
                .and_then(|l| l.get("windows"))
                .and_then(Value::as_array)
            {
                for w in windows {
                    let Some(qw) = parse_window(w) else { continue };
                    let id_str = w
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let label_str = qw.label.to_ascii_lowercase();
                    let kind_str = w
                        .get("kind")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let mins = w.get("windowDurationMins").and_then(Value::as_f64);

                    if pid == ProviderId::Antigravity
                        && (id_str.contains("3p")
                            || label_str.contains("claude")
                            || label_str.contains("gpt"))
                    {
                        if id_str.contains("weekly") || kind_str == "weekly" || pq.third_party_7d.is_none() {
                            pq.third_party_7d = Some(qw);
                        }
                        continue;
                    }

                    let is_session = id_str.contains("5h")
                        || kind_str == "session"
                        || label_str.contains("session")
                        || mins.is_some_and(|m| m <= 600.0);
                    let is_weekly = id_str.contains("week")
                        || kind_str == "weekly"
                        || label_str.contains("week")
                        || mins.is_some_and(|m| (700.0..=15000.0).contains(&m));

                    if is_session && pq.window_5h.is_none() {
                        pq.window_5h = Some(qw);
                    } else if is_weekly && pq.window_7d.is_none() {
                        pq.window_7d = Some(qw);
                    } else if pq.window_7d.is_none() {
                        pq.window_7d = Some(qw);
                    } else if pq.window_5h.is_none() {
                        pq.window_5h = Some(qw);
                    }
                }
            }

            if pq.window_5h.is_some() || pq.window_7d.is_some() || pq.third_party_7d.is_some() {
                pq.connected = true;
                pq.status_label = "Cached".to_string();
                pq.source = QuotaSource::T3Cached;
            } else {
                pq.note = Some("No quota windows reported".to_string());
            }

            result.insert(pid, pq);
        }
    } else {
        // Fallback tree walk for alternate CLI schemas, matching LimitsModel.cs behavior.
        walk_fallback(&root, None, &mut result);
    }

    if result.is_empty() {
        return Err("No Antigravity, Claude, or Codex limits found".to_string());
    }

    for pid in ProviderId::ALL {
        result.entry(pid).or_insert_with(|| {
            ProviderQuota::unavailable(pid, "Not connected in T3 Code")
        });
    }

    Ok(result)
}

pub fn parse_cost_json(raw: &str) -> Result<CostSnapshot, String> {
    let trimmed = raw
        .find('{')
        .map(|i| &raw[i..])
        .ok_or_else(|| "No JSON object in t3 usage cost output".to_string())?;
    let root: Value = serde_json::from_str(trimmed)
        .map_err(|e| format!("Invalid usage cost JSON: {e}"))?;
    let cost_usd = root
        .get("costUsd")
        .and_then(Value::as_f64)
        .ok_or_else(|| "Missing costUsd field".to_string())?;
    let cache_savings_usd = root.get("cacheSavingsUsd").and_then(Value::as_f64);
    let since_day = root
        .get("sinceDay")
        .and_then(Value::as_str)
        .unwrap_or("today")
        .to_string();
    Ok(CostSnapshot {
        cost_usd,
        cache_savings_usd,
        since_day,
    })
}

fn classify_provider(name: &str) -> Option<ProviderId> {
    let t = name.to_ascii_lowercase();
    if t.contains("antigravity") || t.contains("gemini") || t == "agy" {
        Some(ProviderId::Antigravity)
    } else if t.contains("claude") {
        Some(ProviderId::ClaudeCode)
    } else if t.contains("codex") {
        Some(ProviderId::Codex)
    } else {
        None
    }
}

fn parse_window(v: &Value) -> Option<QuotaWindow> {
    let rem = get_num(
        v,
        &["remainingpercent", "percentremaining", "percentleft", "leftpercent", "remainingpct"],
    );
    let used = get_num(v, &["usedpercent", "percentused", "usedpct"]);
    if rem.is_none() && used.is_none() {
        return None;
    }
    let remaining_pct = rem
        .unwrap_or_else(|| 100.0 - used.unwrap_or(0.0))
        .clamp(0.0, 100.0);
    let used_pct = used
        .unwrap_or_else(|| 100.0 - remaining_pct)
        .clamp(0.0, 100.0);

    let label = get_str(v, &["label", "name", "title", "id", "kind"])
        .unwrap_or_else(|| "Limit".to_string());
    let kind = get_str(v, &["kind"]).unwrap_or_default().to_ascii_lowercase();
    let mins = v.get("windowDurationMins").and_then(Value::as_f64);

    let short_tag = if let Some(m) = mins {
        if m <= 360.0 {
            "5h".to_string()
        } else if m <= 10800.0 {
            "7d".to_string()
        } else {
            let days = (m / 1440.0).round() as i64;
            format!("{days}d")
        }
    } else if kind == "session" || label.to_ascii_lowercase().contains("5h") {
        "5h".to_string()
    } else if kind == "weekly" || label.to_ascii_lowercase().contains("week") {
        "7d".to_string()
    } else if kind == "monthly" || label.to_ascii_lowercase().contains("month") {
        "30d".to_string()
    } else {
        "lim".to_string()
    };

    let resets_at = get_str(v, &["resetsat", "resetat", "resettime", "resetsatiso", "resets_at"])
        .and_then(|s| DateTime::parse_from_rfc3339(&s).ok().map(|d| d.with_timezone(&Utc)));

    let window_duration_mins = mins.or_else(|| match short_tag.as_str() {
        "5h" => Some(300.0),
        "7d" => Some(10_080.0),
        "30d" => Some(43_200.0),
        _ => None,
    });

    Some(QuotaWindow {
        label,
        short_tag,
        remaining_pct,
        used_pct,
        resets_at,
        window_duration_mins,
    })
}

fn walk_fallback(node: &Value, current: Option<ProviderId>, out: &mut HashMap<ProviderId, ProviderQuota>) {
    match node {
        Value::Object(map) => {
            let mut next = current;
            for key in ["provider", "providerId", "driver", "providerName"] {
                if let Some(s) = map.get(key).and_then(Value::as_str) {
                    if let Some(pid) = classify_provider(s) {
                        next = Some(pid);
                    }
                }
            }
            if let Some(pid) = next {
                if let Some(qw) = parse_window(node) {
                    let entry = out.entry(pid).or_insert_with(|| ProviderQuota {
                        id: pid,
                        display_name: pid.display_name().to_string(),
                        connected: true,
                        status_label: "Cached".to_string(),
                        source: QuotaSource::T3Cached,
                        window_5h: None,
                        window_7d: None,
                        third_party_7d: None,
                        checked_at: None,
                        note: None,
                    });
                    if qw.short_tag == "5h" && entry.window_5h.is_none() {
                        entry.window_5h = Some(qw);
                    } else if entry.window_7d.is_none() {
                        entry.window_7d = Some(qw);
                    }
                    return;
                }
            }
            for (k, v) in map {
                let p = classify_provider(k).or(next);
                walk_fallback(v, p, out);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                walk_fallback(item, current, out);
            }
        }
        _ => {}
    }
}

fn get_str(v: &Value, keys: &[&str]) -> Option<String> {
    let map = v.as_object()?;
    for (k, val) in map {
        if keys.contains(&k.to_ascii_lowercase().as_str()) {
            if let Some(s) = val.as_str() {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn get_num(v: &Value, keys: &[&str]) -> Option<f64> {
    let map = v.as_object()?;
    for (k, val) in map {
        if keys.contains(&k.to_ascii_lowercase().as_str()) {
            if let Some(n) = val.as_f64() {
                return Some(n);
            }
        }
    }
    None
}

fn parse_datetime_local(raw: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|d| d.with_timezone(&Local))
}

pub fn format_reset_in(resets_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Option<String> {
    let target = resets_at?;
    let secs = (target - now).num_seconds();
    if secs <= 0 {
        return Some("Resets soon".to_string());
    }
    let total_mins = secs / 60;
    let days = total_mins / 1440;
    let hours = (total_mins % 1440) / 60;
    let mins = total_mins % 60;
    if days > 0 {
        Some(format!("Resets in {days}d{hours}h"))
    } else if hours > 0 {
        Some(format!("Resets in {hours}h{mins}m"))
    } else {
        Some(format!("Resets in {mins}m"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn parses_nightly_limits_schema() {
        let sample = r#"{
            "readAt":"2026-12-25T21:26:08.298Z",
            "cached":true,
            "accounts":[
                {
                    "id":"env:codex",
                    "driver":"codex",
                    "displayName":"Codex",
                    "limits":{
                        "checkedAt":"2026-12-25T21:25:07.401Z",
                        "windows":[{"id":"primary","kind":"monthly","label":"Monthly","usedPercent":1,"resetsAt":"2027-01-23T12:58:42.000Z","windowDurationMins":43200,"remainingPercent":99}]
                    }
                },
                {
                    "id":"env:antigravity",
                    "driver":"antigravity",
                    "displayName":"Antigravity",
                    "limits":{
                        "checkedAt":"2026-12-25T21:25:09.311Z",
                        "windows":[
                            {"id":"gemini-5h","kind":"session","label":"Session","usedPercent":1.0,"resetsAt":"2026-12-26T02:16:52.000Z","windowDurationMins":300,"remainingPercent":99},
                            {"id":"gemini-weekly","kind":"weekly","label":"Weekly","usedPercent":4.0,"resetsAt":"2027-01-01T07:24:25.000Z","windowDurationMins":10080,"remainingPercent":96},
                            {"id":"3p-weekly","kind":"weekly","label":"Claude and GPT weekly","usedPercent":89.3,"resetsAt":"2026-12-27T02:36:08.000Z","windowDurationMins":10080,"remainingPercent":11}
                        ]
                    }
                }
            ]
        }"#;

        let map = parse_limits_json(sample).unwrap();
        let ag = map.get(&ProviderId::Antigravity).unwrap();
        assert!(ag.connected);
        assert_eq!(ag.window_5h.as_ref().unwrap().remaining_pct, 99.0);
        assert_eq!(ag.window_7d.as_ref().unwrap().remaining_pct, 96.0);
        assert_eq!(ag.third_party_7d.as_ref().unwrap().remaining_pct, 11.0);
        assert!(ag.is_low_any());

        let cx = map.get(&ProviderId::Codex).unwrap();
        assert!(cx.connected);
        assert_eq!(cx.window_7d.as_ref().unwrap().short_tag, "30d");

        let cc = map.get(&ProviderId::ClaudeCode).unwrap();
        assert!(!cc.connected);
        assert_eq!(cc.status_label, "Unavailable");
    }

    #[test]
    fn parses_cost_and_formats_reset_countdown() {
        let cost = parse_cost_json(r#"{"costUsd":8.002,"cacheSavingsUsd":49.37,"sinceDay":"2026-12-25"}"#).unwrap();
        assert!((cost.cost_usd - 8.002).abs() < 1e-6);
        assert_eq!(cost.since_day, "2026-12-25");

        let now = Utc.with_ymd_and_hms(2026, 12, 26, 0, 0, 0).unwrap();
        let in_3h12m = Utc.with_ymd_and_hms(2026, 12, 26, 3, 12, 0).unwrap();
        let in_3d8h = Utc.with_ymd_and_hms(2026, 12, 29, 8, 5, 0).unwrap();
        assert_eq!(format_reset_in(Some(in_3h12m), now).as_deref(), Some("Resets in 3h12m"));
        assert_eq!(format_reset_in(Some(in_3d8h), now).as_deref(), Some("Resets in 3d8h"));
    }

    #[test]
    fn computes_quota_pace_accurately() {
        let now = Utc.with_ymd_and_hms(2026, 12, 26, 0, 0, 0).unwrap();
        let make = |used: f64, rem_mins: i64, total: Option<f64>| QuotaWindow {
            label: "Session".to_string(),
            short_tag: "5h".to_string(),
            remaining_pct: 100.0 - used,
            used_pct: used,
            resets_at: Some(now + chrono::Duration::minutes(rem_mins)),
            window_duration_mins: total,
        };
        let make_exact = |used: f64, elapsed_frac: f64, total_mins: f64| {
            let rem_ms = (total_mins * 60_000.0 * (1.0 - elapsed_frac)).round() as i64;
            QuotaWindow {
                label: "Window".to_string(),
                short_tag: "5h".to_string(),
                remaining_pct: 100.0 - used,
                used_pct: used,
                resets_at: Some(now + chrono::Duration::milliseconds(rem_ms)),
                window_duration_mins: Some(total_mins),
            }
        };

        // Exact +/-5.0 boundary checks around 50% elapsed.
        assert_eq!(compute_pace(&make(55.01, 150, Some(300.0)), now), Some(QuotaPace::AheadPace));
        assert_eq!(compute_pace(&make(55.0, 150, Some(300.0)), now), Some(QuotaPace::OnPace));
        assert_eq!(compute_pace(&make(45.0, 150, Some(300.0)), now), Some(QuotaPace::OnPace));
        assert_eq!(compute_pace(&make(44.99, 150, Some(300.0)), now), Some(QuotaPace::UnderPace));

        // Live T3 Code regression cases (all exceed +5.0).
        assert_eq!(compute_pace(&make_exact(47.72, 0.427, 300.0), now), Some(QuotaPace::AheadPace));
        assert_eq!(compute_pace(&make_exact(16.07, 0.0953, 10_080.0), now), Some(QuotaPace::AheadPace));
        assert_eq!(compute_pace(&make_exact(89.28, 0.838, 10_080.0), now), Some(QuotaPace::AheadPace));

        // Clamping when reset is past (elapsed=1.0) or beyond duration (elapsed=0.0).
        assert_eq!(compute_pace(&make(50.0, -5, Some(300.0)), now), Some(QuotaPace::UnderPace));
        assert_eq!(compute_pace(&make(100.0, -5, Some(300.0)), now), Some(QuotaPace::OnPace));
        assert_eq!(compute_pace(&make(10.0, 400, Some(300.0)), now), Some(QuotaPace::AheadPace));
        assert_eq!(compute_pace(&make(0.0, 400, Some(300.0)), now), Some(QuotaPace::OnPace));

        // Missing inputs return None.
        assert_eq!(compute_pace(&make(50.0, 150, None), now), None);
        let no_reset = QuotaWindow {
            resets_at: None,
            ..make(50.0, 150, Some(300.0))
        };
        assert_eq!(compute_pace(&no_reset, now), None);

        assert_eq!(pace_remaining_pct(&make(50.0, 150, Some(300.0)), now), Some(50.0));
    }

    #[test]
    fn parses_agy_usage_json_schema() {
        let raw = r#"{
            "status":"SUCCESS",
            "command":{
                "name":"usage",
                "data":{
                    "groups":[
                        {
                            "name":"Gemini models",
                            "buckets":[
                                {"id":"gemini-5h","window":"5h","name":"Session","remaining_fraction":0.52,"reset_time":"2026-12-26T02:16:52Z"},
                                {"id":"gemini-weekly","window":"weekly","name":"Weekly","remaining_fraction":0.84,"reset_time":"2027-01-01T07:24:25Z"}
                            ]
                        },
                        {
                            "name":"Claude and GPT models",
                            "buckets":[
                                {"id":"3p-5h","window":"5h","name":"Session","remaining_fraction":1.0},
                                {"id":"3p-weekly","window":"weekly","name":"Weekly","remaining_fraction":0.11,"reset_time":"2026-12-27T02:36:08Z"}
                            ]
                        }
                    ]
                }
            }
        }"#;
        let now = Local::now();
        let pq = parse_agy_usage_json(raw, now).unwrap();
        assert!(pq.connected);
        assert_eq!(pq.source, QuotaSource::DirectCli);
        assert_eq!(pq.status_label, "Live");
        assert!((pq.window_5h.as_ref().unwrap().remaining_pct - 52.0).abs() < 1e-6);
        assert!((pq.window_7d.as_ref().unwrap().remaining_pct - 84.0).abs() < 1e-6);
        assert!((pq.third_party_7d.as_ref().unwrap().remaining_pct - 11.0).abs() < 1e-6);
    }

    #[test]
    fn parses_codex_rpc_rate_limits_free_and_plus() {
        let now = Local::now();
        let free_raw = r#"{
            "id":2,
            "result":{
                "rateLimitsByLimitId":{
                    "codex":{
                        "primary":{"usedPercent":1,"windowDurationMins":43200,"resetsAt":1800709122},
                        "secondary":null
                    }
                }
            }
        }"#;
        let free_pq = parse_codex_rpc_rate_limits(free_raw, now).unwrap();
        assert!(free_pq.connected);
        assert_eq!(free_pq.source, QuotaSource::DirectCli);
        assert_eq!(free_pq.status_label, "Live");
        assert!(free_pq.window_5h.is_none());
        let w = free_pq.window_7d.as_ref().unwrap();
        assert_eq!(w.short_tag, "30d");
        assert!((w.remaining_pct - 99.0).abs() < 1e-6);
        assert!(w.resets_at.is_some());

        let plus_raw = r#"{
            "id":2,
            "result":{
                "rateLimits":{
                    "primary":{"usedPercent":16,"windowDurationMins":300,"resetsAt":1800709122},
                    "secondary":{"usedPercent":39,"windowDurationMins":10080,"resetsAt":1801000000}
                }
            }
        }"#;
        let plus_pq = parse_codex_rpc_rate_limits(plus_raw, now).unwrap();
        assert_eq!(plus_pq.window_5h.as_ref().unwrap().short_tag, "5h");
        assert!((plus_pq.window_5h.as_ref().unwrap().remaining_pct - 84.0).abs() < 1e-6);
        assert_eq!(plus_pq.window_7d.as_ref().unwrap().short_tag, "7d");
        assert!((plus_pq.window_7d.as_ref().unwrap().remaining_pct - 61.0).abs() < 1e-6);
    }

    #[test]
    fn formats_checked_age() {
        let now = Local::now();
        assert_eq!(format_age(now - chrono::Duration::seconds(20), now), "just now");
        assert_eq!(format_age(now - chrono::Duration::minutes(5), now), "5m ago");
        assert_eq!(format_age(now - chrono::Duration::hours(2), now), "2h ago");
    }
}
