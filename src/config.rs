use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TaskbarPosition {
    #[serde(rename = "left")]
    LeftEdge,
    #[serde(rename = "right")]
    RightEdge,
}

impl TaskbarPosition {
    pub const ALL: [Self; 2] = [Self::LeftEdge, Self::RightEdge];

    pub fn label(self) -> &'static str {
        match self {
            Self::LeftEdge => "Left edge",
            Self::RightEdge => "Right edge",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LayoutMode {
    #[serde(rename = "single")]
    Single,
    #[serde(rename = "dual5h")]
    Dual5h,
    #[serde(rename = "stackedAll")]
    StackedAll,
    #[serde(rename = "switcher")]
    Switcher,
}

impl LayoutMode {
    pub const ALL: [Self; 4] = [Self::Single, Self::Dual5h, Self::StackedAll, Self::Switcher];

    pub fn label(self) -> &'static str {
        match self {
            Self::Single => "Single (5h+7d)",
            Self::Dual5h => "Dual 5h",
            Self::StackedAll => "All stacked",
            Self::Switcher => "Icon switcher",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QuotaWindows {
    #[serde(rename = "both")]
    Both,
    #[serde(rename = "5h")]
    Only5h,
    #[serde(rename = "weekly")]
    OnlyWeekly,
}

impl QuotaWindows {
    pub const ALL: [Self; 3] = [Self::Both, Self::Only5h, Self::OnlyWeekly];

    pub fn label(self) -> &'static str {
        match self {
            Self::Both => "5h + Weekly",
            Self::Only5h => "5h only",
            Self::OnlyWeekly => "Weekly only",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QuotaFormat {
    #[serde(rename = "remaining")]
    Remaining,
    #[serde(rename = "used")]
    Used,
}

impl QuotaFormat {
    pub const ALL: [Self; 2] = [Self::Remaining, Self::Used];

    pub fn label(self) -> &'static str {
        match self {
            Self::Remaining => "Remaining",
            Self::Used => "Used",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ThemeMode {
    #[serde(rename = "black")]
    Black,
    #[serde(rename = "dark")]
    Dark,
    #[serde(rename = "light")]
    Light,
    #[serde(rename = "system")]
    System,
}

impl ThemeMode {
    pub const ALL: [Self; 4] = [Self::Black, Self::Dark, Self::Light, Self::System];

    pub fn label(self) -> &'static str {
        match self {
            Self::Black => "Black",
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::System => "System",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GlassSurface {
    #[serde(rename = "subtle")]
    Subtle,
    #[serde(rename = "medium")]
    Medium,
    #[serde(rename = "off")]
    Off,
}

impl GlassSurface {
    pub const ALL: [Self; 3] = [Self::Subtle, Self::Medium, Self::Off];

    pub fn label(self) -> &'static str {
        match self {
            Self::Subtle => "Subtle",
            Self::Medium => "Medium",
            Self::Off => "Off",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderId {
    #[serde(rename = "antigravity")]
    Antigravity,
    #[serde(rename = "claude")]
    ClaudeCode,
    #[serde(rename = "codex")]
    Codex,
}

impl ProviderId {
    pub const ALL: [Self; 3] = [Self::Antigravity, Self::ClaudeCode, Self::Codex];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Antigravity => "Antigravity",
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub show_taskbar_widget: bool,
    pub position: TaskbarPosition,
    pub layout_mode: LayoutMode,
    pub quota_windows: QuotaWindows,
    pub quota_format: QuotaFormat,
    pub hide_zero_fail_badge: bool,
    pub start_with_windows: bool,
    pub enable_antigravity: bool,
    pub show_ag_3p_quota: bool,
    pub enable_claude_code: bool,
    pub enable_codex: bool,
    pub show_pace_indicator: bool,
    pub show_pace_arrow: bool,
    pub show_dollar_cost: bool,
    pub theme: ThemeMode,
    pub glass_surface: GlassSurface,
    pub switcher_provider: ProviderId,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            show_taskbar_widget: true,
            position: TaskbarPosition::LeftEdge,
            layout_mode: LayoutMode::Single,
            quota_windows: QuotaWindows::Both,
            quota_format: QuotaFormat::Remaining,
            hide_zero_fail_badge: true,
            start_with_windows: true,
            enable_antigravity: true,
            show_ag_3p_quota: true,
            enable_claude_code: false,
            enable_codex: false,
            show_pace_indicator: true,
            show_pace_arrow: true,
            show_dollar_cost: false,
            theme: ThemeMode::Black,
            glass_surface: GlassSurface::Subtle,
            switcher_provider: ProviderId::Antigravity,
        }
    }
}

impl Settings {
    pub fn settings_path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("t3-code-navbar").join("settings.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::settings_path())
    }

    pub fn load_from(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&Self::settings_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Write to a sibling temp file then rename so crashes never truncate settings.json.
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json.as_bytes()).map_err(|e| e.to_string())?;
        if path.exists() {
            fs::remove_file(path).map_err(|e| e.to_string())?;
        }
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    pub fn is_provider_enabled(&self, id: ProviderId) -> bool {
        match id {
            ProviderId::Antigravity => self.enable_antigravity,
            ProviderId::ClaudeCode => self.enable_claude_code,
            ProviderId::Codex => self.enable_codex,
        }
    }

    pub fn enabled_providers(&self) -> Vec<ProviderId> {
        ProviderId::ALL
            .into_iter()
            .filter(|id| self.is_provider_enabled(*id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("t3_navbar_cfg_{name}_{nanos}.json"))
    }

    #[test]
    fn defaults_match_spec() {
        let s = Settings::default();
        assert!(s.show_taskbar_widget);
        assert_eq!(s.position, TaskbarPosition::LeftEdge);
        assert_eq!(s.layout_mode, LayoutMode::Single);
        assert_eq!(s.quota_windows, QuotaWindows::Both);
        assert_eq!(s.quota_format, QuotaFormat::Remaining);
        assert!(s.hide_zero_fail_badge);
        assert!(s.enable_antigravity);
        assert!(s.show_ag_3p_quota);
        assert!(!s.enable_claude_code);
        assert!(!s.enable_codex);
        assert!(s.show_pace_indicator);
        assert!(s.show_pace_arrow);
        assert!(!s.show_dollar_cost);
        assert_eq!(s.theme, ThemeMode::Black);
        assert_eq!(s.glass_surface, GlassSurface::Subtle);
    }

    #[test]
    fn atomic_save_and_reload_roundtrip() {
        let path = temp_path("roundtrip");
        let mut s = Settings::default();
        s.position = TaskbarPosition::RightEdge;
        s.layout_mode = LayoutMode::StackedAll;
        s.quota_format = QuotaFormat::Used;
        s.enable_codex = true;
        s.enable_claude_code = true;
        s.show_pace_arrow = false;
        s.show_dollar_cost = true;
        s.theme = ThemeMode::Light;
        s.glass_surface = GlassSurface::Medium;
        s.switcher_provider = ProviderId::Codex;

        s.save_to(&path).unwrap();
        let reloaded = Settings::load_from(&path);
        let _ = fs::remove_file(&path);
        assert_eq!(s, reloaded);
    }

    #[test]
    fn corrupt_json_falls_back_to_defaults() {
        let path = temp_path("corrupt");
        fs::write(&path, "{not valid json").unwrap();
        let loaded = Settings::load_from(&path);
        let _ = fs::remove_file(&path);
        assert_eq!(loaded, Settings::default());
    }
}
