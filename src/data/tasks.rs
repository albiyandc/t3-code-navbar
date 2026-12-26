use crate::data::quota::{find_t3_cmd, run_t3_command};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible, SetForegroundWindow,
    ShowWindow, SW_RESTORE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Running,
    Waiting,
    Failed,
}

#[derive(Debug, Clone)]
pub struct TaskItem {
    pub thread_id: String,
    pub title: String,
    pub status: TaskState,
    pub retrying: bool,
}

#[derive(Debug, Clone)]
pub struct TaskSnapshot {
    pub running: Vec<TaskItem>,
    pub failed: Vec<TaskItem>,
    pub source_available: bool,
    #[allow(dead_code)]
    pub error: Option<String>,
}

impl TaskSnapshot {
    pub fn empty_available() -> Self {
        Self {
            running: Vec::new(),
            failed: Vec::new(),
            source_available: true,
            error: None,
        }
    }

    pub fn unavailable(err: String) -> Self {
        Self {
            running: Vec::new(),
            failed: Vec::new(),
            source_available: false,
            error: Some(err),
        }
    }
}

pub trait TaskStatusSource: Send {
    fn fetch_tasks(&self) -> TaskSnapshot;
}

pub struct SqliteTaskStatusSource {
    db_path: PathBuf,
}

impl SqliteTaskStatusSource {
    pub fn new() -> Self {
        let db_path = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".t3")
            .join("userdata")
            .join("statev2.sqlite");
        Self { db_path }
    }

    fn read_sqlite(&self) -> Result<TaskSnapshot, String> {
        let conn = Connection::open_with_flags(
            &self.db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| format!("Cannot open statev2.sqlite: {e}"))?;
        conn.busy_timeout(Duration::from_millis(300))
            .map_err(|e| e.to_string())?;

        let sql = "
            SELECT t.thread_id, t.title, r.status, t.payload_json
            FROM orchestration_v2_projection_threads t
            LEFT JOIN orchestration_v2_projection_runs r
              ON r.thread_id = t.thread_id
             AND r.ordinal = (
                 SELECT MAX(r2.ordinal)
                 FROM orchestration_v2_projection_runs r2
                 WHERE r2.thread_id = t.thread_id
             )
            WHERE t.deleted_at IS NULL AND t.archived_at IS NULL
            ORDER BY t.updated_at DESC
            LIMIT 60
        ";

        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let title: String = row.get(1)?;
                let status: Option<String> = row.get(2)?;
                let payload: Option<String> = row.get(3)?;
                Ok((id, title, status.unwrap_or_default(), payload))
            })
            .map_err(|e| e.to_string())?;

        let mut snap = TaskSnapshot::empty_available();
        for row in rows {
            let Ok((thread_id, title, status, payload)) = row else {
                continue;
            };
            let settled = payload
                .as_deref()
                .and_then(|p| serde_json::from_str::<Value>(p).ok())
                .and_then(|v| {
                    v.get("settledAt")
                        .and_then(Value::as_str)
                        .map(|_| true)
                        .or_else(|| v.get("settledOverride").and_then(Value::as_str).map(|s| s == "settled"))
                })
                .unwrap_or(false);

            match status.to_ascii_lowercase().as_str() {
                "running" | "starting" | "preparing" | "queued" => {
                    snap.running.push(TaskItem {
                        thread_id,
                        title,
                        status: TaskState::Running,
                        retrying: false,
                    });
                }
                "waiting" => {
                    snap.running.push(TaskItem {
                        thread_id,
                        title,
                        status: TaskState::Waiting,
                        retrying: false,
                    });
                }
                "failed" if !settled => {
                    snap.failed.push(TaskItem {
                        thread_id,
                        title,
                        status: TaskState::Failed,
                        retrying: false,
                    });
                }
                _ => {}
            }
        }
        Ok(snap)
    }

    fn fallback_cli(&self) -> TaskSnapshot {
        match run_t3_command(&["thread", "list", "--json"], Duration::from_secs(6)) {
            Ok(out) => parse_cli_threads(&out),
            Err(err) => TaskSnapshot::unavailable(err),
        }
    }
}

impl TaskStatusSource for SqliteTaskStatusSource {
    fn fetch_tasks(&self) -> TaskSnapshot {
        if self.db_path.exists() {
            if let Ok(snap) = self.read_sqlite() {
                return snap;
            }
        }
        self.fallback_cli()
    }
}

fn parse_cli_threads(raw: &str) -> TaskSnapshot {
    let trimmed = match raw.find('[') {
        Some(i) => &raw[i..],
        None => return TaskSnapshot::unavailable("No JSON array in t3 thread list".to_string()),
    };
    let arr: Vec<Value> = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(e) => return TaskSnapshot::unavailable(format!("Invalid thread list JSON: {e}")),
    };
    let mut snap = TaskSnapshot::empty_available();
    for item in arr {
        let id = item.get("threadId").and_then(Value::as_str).unwrap_or("").to_string();
        let title = item.get("title").and_then(Value::as_str).unwrap_or("Untitled").to_string();
        let status = item.get("status").and_then(Value::as_str).unwrap_or("");
        let settled = item.get("settled").and_then(Value::as_bool).unwrap_or(false);
        match status.to_ascii_lowercase().as_str() {
            "running" | "starting" | "preparing" | "queued" => {
                snap.running.push(TaskItem {
                    thread_id: id,
                    title,
                    status: TaskState::Running,
                    retrying: false,
                });
            }
            "waiting" => {
                snap.running.push(TaskItem {
                    thread_id: id,
                    title,
                    status: TaskState::Waiting,
                    retrying: false,
                });
            }
            "failed" if !settled => {
                snap.failed.push(TaskItem {
                    thread_id: id,
                    title,
                    status: TaskState::Failed,
                    retrying: false,
                });
            }
            _ => {}
        }
    }
    snap
}

pub fn retry_task(thread_id: &str) -> Result<(), String> {
    if thread_id.is_empty() || thread_id.starts_with("demo-") {
        return Err("Retry is disabled for sample items".to_string());
    }
    run_t3_command(
        &["thread", "send", thread_id, "Retry the last failed task."],
        Duration::from_secs(15),
    )?;
    Ok(())
}

extern "system" fn enum_t3_windows(hwnd: HWND, lparam: LPARAM) -> BOOL {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return BOOL(1);
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied > 0 {
            let title = String::from_utf16_lossy(&buf[..copied as usize]);
            if title.contains("T3 Code") && !title.contains("T3 Code Navbar") {
                let target = &mut *(lparam.0 as *mut Option<HWND>);
                *target = Some(hwnd);
                return BOOL(0);
            }
        }
        BOOL(1)
    }
}

pub fn open_t3_code() {
    let mut found: Option<HWND> = None;
    unsafe {
        let _ = EnumWindows(Some(enum_t3_windows), LPARAM(&mut found as *mut _ as isize));
        if let Some(hwnd) = found {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
            return;
        }
    }

    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let candidates = [
            PathBuf::from(&local).join("Programs").join("t3code").join("T3 Code (Nightly).exe"),
            PathBuf::from(&local).join("Programs").join("t3code").join("T3 Code.exe"),
        ];
        for exe in candidates {
            if exe.exists() {
                let _ = Command::new(exe)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
                return;
            }
        }
    }

    let _ = Command::new("cmd.exe")
        .arg("/C")
        .arg(find_t3_cmd())
        .arg("app")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[allow(dead_code)]
pub fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}
