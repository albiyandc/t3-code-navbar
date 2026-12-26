pub mod quota;
pub mod tasks;

use crate::config::{ProviderId, Settings};
use chrono::{Duration as ChronoDuration, Local, Utc};
use quota::{
    CostSnapshot, ProviderQuota, QuotaProvider, QuotaSnapshot, QuotaSource, QuotaWindow,
    T3CliQuotaProvider,
};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tasks::{retry_task, SqliteTaskStatusSource, TaskItem, TaskSnapshot, TaskState, TaskStatusSource};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_DATA_UPDATED: u32 = WM_APP + 101;

#[derive(Debug, Clone)]
pub struct AppData {
    pub quota: QuotaSnapshot,
    pub tasks: TaskSnapshot,
    pub last_retry_error: Option<String>,
}

impl AppData {
    pub fn initial_syncing() -> Self {
        Self {
            quota: QuotaSnapshot::initial_syncing(),
            tasks: TaskSnapshot::empty_available(),
            last_retry_error: None,
        }
    }
}

pub enum WorkerCommand {
    RefreshNow,
    RetryTask(String),
    UpdateSettings(Settings),
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoState {
    RunningHealthy,
    FailLow,
    Idle,
    Syncing,
    Offline,
}

pub struct DataWorker {
    tx: Sender<WorkerCommand>,
    shared: Arc<Mutex<AppData>>,
}

impl DataWorker {
    pub fn start(notify_hwnd: HWND, initial_settings: Settings, demo_state: Option<DemoState>) -> Self {
        let initial = match demo_state {
            Some(state) => demo_app_data(state),
            None => AppData::initial_syncing(),
        };
        let shared = Arc::new(Mutex::new(initial));
        let (tx, rx) = mpsc::channel();
        let hwnd_raw = notify_hwnd.0 as isize;
        let shared_bg = Arc::clone(&shared);

        if let Some(state) = demo_state {
            thread::spawn(move || demo_loop(rx, shared_bg, hwnd_raw, state));
        } else {
            thread::spawn(move || live_loop(rx, shared_bg, hwnd_raw, initial_settings));
        }

        Self { tx, shared }
    }

    pub fn snapshot(&self) -> AppData {
        self.shared.lock().unwrap().clone()
    }

    pub fn send(&self, cmd: WorkerCommand) {
        let _ = self.tx.send(cmd);
    }
}

impl Drop for DataWorker {
    fn drop(&mut self) {
        let _ = self.tx.send(WorkerCommand::Shutdown);
    }
}

fn post_updated(hwnd_raw: isize) {
    unsafe {
        let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_APP_DATA_UPDATED, WPARAM(0), LPARAM(0));
    }
}

fn demo_loop(rx: Receiver<WorkerCommand>, shared: Arc<Mutex<AppData>>, hwnd_raw: isize, base: DemoState) {
    loop {
        match rx.recv() {
            Ok(WorkerCommand::RefreshNow) => {
                if let Ok(mut d) = shared.lock() {
                    *d = demo_app_data(base);
                }
                post_updated(hwnd_raw);
            }
            Ok(WorkerCommand::RetryTask(tid)) => {
                if let Ok(mut d) = shared.lock() {
                    d.tasks.failed.retain(|t| t.thread_id != tid);
                    d.last_retry_error = None;
                }
                post_updated(hwnd_raw);
            }
            Ok(WorkerCommand::UpdateSettings(_)) => {}
            Ok(WorkerCommand::Shutdown) | Err(_) => break,
        }
    }
}

fn live_loop(
    rx: Receiver<WorkerCommand>,
    shared: Arc<Mutex<AppData>>,
    hwnd_raw: isize,
    mut settings: Settings,
) {
    let quota_provider = T3CliQuotaProvider;
    let task_source = SqliteTaskStatusSource::new();

    let mut last_limits = Instant::now() - Duration::from_secs(300);
    let mut last_cost = Instant::now() - Duration::from_secs(300);
    let mut last_tasks = Instant::now() - Duration::from_secs(300);
    let mut pending_cmd: Option<WorkerCommand> = None;

    loop {
        let mut force_limits = false;
        let mut force_cost = false;

        loop {
            let next_cmd = if let Some(cmd) = pending_cmd.take() {
                Ok(cmd)
            } else {
                rx.try_recv()
            };
            match next_cmd {
                Ok(WorkerCommand::RefreshNow) => {
                    force_limits = true;
                    force_cost = settings.show_dollar_cost;
                    last_tasks = Instant::now() - Duration::from_secs(30);
                }
                Ok(WorkerCommand::RetryTask(tid)) => {
                    if let Ok(mut d) = shared.lock() {
                        if let Some(item) = d.tasks.failed.iter_mut().find(|t| t.thread_id == tid) {
                            item.retrying = true;
                        }
                        d.last_retry_error = None;
                    }
                    post_updated(hwnd_raw);

                    match retry_task(&tid) {
                        Ok(()) => {
                            last_tasks = Instant::now() - Duration::from_secs(30);
                        }
                        Err(e) => {
                            if let Ok(mut d) = shared.lock() {
                                if let Some(item) = d.tasks.failed.iter_mut().find(|t| t.thread_id == tid) {
                                    item.retrying = false;
                                }
                                d.last_retry_error = Some(e);
                            }
                            post_updated(hwnd_raw);
                        }
                    }
                }
                Ok(WorkerCommand::UpdateSettings(next)) => {
                    let cost_turned_on = !settings.show_dollar_cost && next.show_dollar_cost;
                    let provider_turned_on = (!settings.enable_antigravity && next.enable_antigravity)
                        || (!settings.enable_codex && next.enable_codex)
                        || (!settings.enable_claude_code && next.enable_claude_code);
                    settings = next;
                    if cost_turned_on {
                        force_cost = true;
                    }
                    if provider_turned_on {
                        force_limits = true;
                    }
                }
                Ok(WorkerCommand::Shutdown) => return,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        }

        let now = Instant::now();
        if now.duration_since(last_tasks) >= Duration::from_secs(3) {
            let tasks = task_source.fetch_tasks();
            if let Ok(mut d) = shared.lock() {
                d.tasks = tasks;
            }
            last_tasks = Instant::now();
            post_updated(hwnd_raw);
        }

        if force_limits || now.duration_since(last_limits) >= Duration::from_secs(60) {
            if let Ok(mut d) = shared.lock() {
                d.quota.syncing = true;
            }
            post_updated(hwnd_raw);

            match quota_provider.fetch_limits(&settings) {
                Ok(providers) => {
                    if let Ok(mut d) = shared.lock() {
                        d.quota.providers = providers;
                        d.quota.error = None;
                        d.quota.syncing = false;
                        d.quota.demo = false;
                        d.quota.fetched_at = Some(Local::now());
                    }
                }
                Err(err) => {
                    if let Ok(mut d) = shared.lock() {
                        d.quota.error = Some(err);
                        d.quota.syncing = false;
                        d.quota.demo = false;
                    }
                }
            }
            last_limits = Instant::now();
            post_updated(hwnd_raw);
        }

        if settings.show_dollar_cost
            && (force_cost || now.duration_since(last_cost) >= Duration::from_secs(180))
        {
            match quota_provider.fetch_cost() {
                Ok(cost) => {
                    if let Ok(mut d) = shared.lock() {
                        d.quota.cost = Some(cost);
                        d.quota.cost_error = None;
                    }
                }
                Err(err) => {
                    if let Ok(mut d) = shared.lock() {
                        d.quota.cost_error = Some(err);
                    }
                }
            }
            last_cost = Instant::now();
            post_updated(hwnd_raw);
        }

        // Wait on the channel so Refresh wakes the worker immediately.
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(cmd) => pending_cmd = Some(cmd),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

pub fn demo_app_data(state: DemoState) -> AppData {
    let now_utc = Utc::now();
    let mut providers = HashMap::new();

    if !matches!(state, DemoState::Syncing) {
        let (ag_5h, ag_7d, ag_3p) = match state {
            DemoState::FailLow => (99.0, 11.0, 11.0),
            _ => (99.0, 72.0, 11.0),
        };

        providers.insert(
            ProviderId::Antigravity,
            ProviderQuota {
                id: ProviderId::Antigravity,
                display_name: "Antigravity".to_string(),
                connected: !matches!(state, DemoState::Offline),
                status_label: if matches!(state, DemoState::Offline) {
                    "Offline".to_string()
                } else {
                    "Sample".to_string()
                },
                source: if matches!(state, DemoState::Offline) {
                    QuotaSource::Unavailable
                } else {
                    QuotaSource::Demo
                },
                window_5h: Some(QuotaWindow {
                    label: "Gemini".to_string(),
                    short_tag: "5h".to_string(),
                    remaining_pct: ag_5h,
                    used_pct: 100.0 - ag_5h,
                    resets_at: Some(now_utc + ChronoDuration::hours(3) + ChronoDuration::minutes(12)),
                    window_duration_mins: Some(300.0),
                }),
                window_7d: Some(QuotaWindow {
                    label: "Gemini".to_string(),
                    short_tag: "7d".to_string(),
                    remaining_pct: ag_7d,
                    used_pct: 100.0 - ag_7d,
                    resets_at: Some(now_utc + ChronoDuration::days(3) + ChronoDuration::hours(8)),
                    window_duration_mins: Some(10_080.0),
                }),
                third_party_7d: Some(QuotaWindow {
                    label: "3P models".to_string(),
                    short_tag: "7d".to_string(),
                    remaining_pct: ag_3p,
                    used_pct: 100.0 - ag_3p,
                    resets_at: Some(now_utc + ChronoDuration::days(1) + ChronoDuration::hours(5)),
                    window_duration_mins: Some(10_080.0),
                }),
                checked_at: Some(Local::now()),
                note: Some("Sample state".to_string()),
            },
        );

        providers.insert(
            ProviderId::ClaudeCode,
            ProviderQuota {
                id: ProviderId::ClaudeCode,
                display_name: "Claude Code".to_string(),
                connected: !matches!(state, DemoState::Offline),
                status_label: "Sample".to_string(),
                source: if matches!(state, DemoState::Offline) {
                    QuotaSource::Unavailable
                } else {
                    QuotaSource::Demo
                },
                window_5h: Some(QuotaWindow {
                    label: "Session".to_string(),
                    short_tag: "5h".to_string(),
                    remaining_pct: 80.0,
                    used_pct: 20.0,
                    resets_at: Some(now_utc + ChronoDuration::hours(3) + ChronoDuration::minutes(12)),
                    window_duration_mins: Some(300.0),
                }),
                window_7d: Some(QuotaWindow {
                    label: "Weekly".to_string(),
                    short_tag: "7d".to_string(),
                    remaining_pct: 15.0,
                    used_pct: 85.0,
                    resets_at: Some(now_utc + ChronoDuration::days(3) + ChronoDuration::hours(8)),
                    window_duration_mins: Some(10_080.0),
                }),
                third_party_7d: None,
                checked_at: Some(Local::now()),
                note: Some("Sample state".to_string()),
            },
        );

        providers.insert(
            ProviderId::Codex,
            ProviderQuota {
                id: ProviderId::Codex,
                display_name: "Codex".to_string(),
                connected: !matches!(state, DemoState::Offline),
                status_label: "Sample".to_string(),
                source: if matches!(state, DemoState::Offline) {
                    QuotaSource::Unavailable
                } else {
                    QuotaSource::Demo
                },
                window_5h: Some(QuotaWindow {
                    label: "Session".to_string(),
                    short_tag: "5h".to_string(),
                    remaining_pct: 84.0,
                    used_pct: 16.0,
                    resets_at: Some(now_utc + ChronoDuration::hours(2) + ChronoDuration::minutes(40)),
                    window_duration_mins: Some(300.0),
                }),
                window_7d: Some(QuotaWindow {
                    label: "Weekly".to_string(),
                    short_tag: "7d".to_string(),
                    remaining_pct: 61.0,
                    used_pct: 39.0,
                    resets_at: Some(now_utc + ChronoDuration::days(4) + ChronoDuration::hours(2)),
                    window_duration_mins: Some(10_080.0),
                }),
                third_party_7d: None,
                checked_at: Some(Local::now()),
                note: Some("Sample state".to_string()),
            },
        );
    }

    let (running, failed) = match state {
        DemoState::RunningHealthy => (
            vec![TaskItem {
                thread_id: "demo-1".to_string(),
                title: "Build taskbar layout".to_string(),
                status: TaskState::Running,
                retrying: false,
            }],
            Vec::new(),
        ),
        DemoState::FailLow => (
            vec![TaskItem {
                thread_id: "demo-1".to_string(),
                title: "Build taskbar layout".to_string(),
                status: TaskState::Running,
                retrying: false,
            }],
            vec![TaskItem {
                thread_id: "demo-2".to_string(),
                title: "Sync 3P quota".to_string(),
                status: TaskState::Failed,
                retrying: false,
            }],
        ),
        DemoState::Idle | DemoState::Syncing | DemoState::Offline => (Vec::new(), Vec::new()),
    };

    AppData {
        quota: QuotaSnapshot {
            providers,
            cost: Some(CostSnapshot {
                cost_usd: 8.00,
                cache_savings_usd: Some(49.37),
                since_day: "Sample".to_string(),
            }),
            cost_error: None,
            syncing: matches!(state, DemoState::Syncing),
            error: if matches!(state, DemoState::Offline) {
                Some("Offline · Sample error".to_string())
            } else {
                None
            },
            demo: true,
            fetched_at: Some(Local::now()),
        },
        tasks: TaskSnapshot {
            running,
            failed,
            source_available: true,
            error: None,
        },
        last_retry_error: None,
    }
}
