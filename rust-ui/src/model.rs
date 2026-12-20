use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Encoding {
    #[default]
    Utf8,
    Gbk,
}

impl Encoding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Gbk => "GB18030 / GBK",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DisplayMode {
    #[default]
    Text,
    Hex,
}

impl DisplayMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "文本（按行）",
            Self::Hex => "HEX（十六进制）",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ParityOpt {
    #[default]
    None,
    Odd,
    Even,
}

impl ParityOpt {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "无校验",
            Self::Odd => "奇校验",
            Self::Even => "偶校验",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StopOpt {
    #[default]
    One,
    Two,
}

impl StopOpt {
    pub fn label(self) -> &'static str {
        match self {
            Self::One => "1",
            Self::Two => "2",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FlowOpt {
    #[default]
    None,
    Hardware,
    Software,
}

impl FlowOpt {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "无流控",
            Self::Hardware => "RTS/CTS 硬件流控",
            Self::Software => "XON/XOFF 软件流控",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FilterMode {
    #[default]
    Include,
    Exclude,
    Regex,
}

impl FilterMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Include => "包含关键字",
            Self::Exclude => "排除关键字",
            Self::Regex => "正则表达式",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SendNewline {
    None,
    #[default]
    CrLf,
    Lf,
    Cr,
}

impl SendNewline {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "无换行",
            Self::CrLf => "CRLF (\\r\\n)",
            Self::Lf => "LF (\\n)",
            Self::Cr => "CR (\\r)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TimestampFormat {
    #[default]
    DateTime,
    TimeOnly,
    Hidden,
}

impl TimestampFormat {
    pub const ALL: [Self; 3] = [Self::DateTime, Self::TimeOnly, Self::Hidden];

    pub fn label(self) -> &'static str {
        match self {
            Self::DateTime => "含日期",
            Self::TimeOnly => "仅时间",
            Self::Hidden => "隐藏",
        }
    }
}

pub const LOG_BUFFER_OPTIONS: [usize; 4] = [2000, 4000, 10000, 20000];
pub const DEFAULT_LOG_BUFFER_LIMIT: usize = 4000;

fn default_log_buffer_limit() -> usize {
    DEFAULT_LOG_BUFFER_LIMIT
}

fn default_true() -> bool {
    true
}

pub const DEBUG_SIDEBAR_W_DEFAULT: f32 = 304.0;
pub const DEBUG_SIDEBAR_W_MIN: f32 = 240.0;
pub const DEBUG_SIDEBAR_W_MAX: f32 = 540.0;
pub const DEBUG_SEND_H_DEFAULT: f32 = 200.0;
pub const DEBUG_SEND_H_MIN: f32 = 148.0;
pub const DEBUG_SEND_H_MAX: f32 = 460.0;
pub const FLASH_SIDEBAR_W_DEFAULT: f32 = 432.0;
pub const FLASH_SIDEBAR_W_MIN: f32 = 300.0;
pub const FLASH_SIDEBAR_W_MAX: f32 = 640.0;

fn default_debug_sidebar_w() -> f32 {
    DEBUG_SIDEBAR_W_DEFAULT
}

fn default_debug_send_h() -> f32 {
    DEBUG_SEND_H_DEFAULT
}

fn default_flash_sidebar_w() -> f32 {
    FLASH_SIDEBAR_W_DEFAULT
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub port_name: String,
    pub baud: u32,
    pub data_bits: u8,
    pub parity: ParityOpt,
    pub stop_bits: StopOpt,
    pub flow: FlowOpt,
    pub encoding: Encoding,
    pub display_mode: DisplayMode,
    pub idle_ms: u64,
    pub save_raw: bool,
    pub auto_scroll: bool,
    pub export_dir: String,
    pub filter_mode: FilterMode,
    pub filter_case_sensitive: bool,
    pub filter_pattern: String,
    pub send_newline: SendNewline,
    pub send_hex: bool,
    pub send_interval_ms: u64,
    pub dark_theme: bool,
    pub wired_port_name: String,
    pub wired_baud: u32,
    pub wireless_mode: u8,
    pub wireless_port_name: String,
    pub wireless_baud: u32,
    pub wifi_host: String,
    pub wifi_port: u16,
    pub bt_name: String,
    pub bt_mac: String,
    pub firmware_path: String,
    pub firmware_name: String,
    pub flash_packet_size: u8,
    pub wired_protocol: u8,
    pub isp_baud: u32,
    pub isp_reset_isp_mode: u8,
    pub isp_verify: bool,
    pub isp_run_after: bool,
    pub isp_write_default_options: bool,
    pub isp_reload_before_flash: bool,
    pub isp_f1_option_hex: String,
    pub isp_f4_option_hex: String,
    #[serde(default)]
    pub window_x: Option<f32>,
    #[serde(default)]
    pub window_y: Option<f32>,
    #[serde(default)]
    pub window_w: Option<f32>,
    #[serde(default)]
    pub window_h: Option<f32>,
    #[serde(default)]
    pub window_maximized: bool,
    #[serde(default)]
    pub send_history: Vec<String>,
    #[serde(default)]
    pub pinned_commands: Vec<String>,
    #[serde(default = "default_debug_sidebar_w")]
    pub debug_sidebar_w: f32,
    #[serde(default = "default_debug_send_h")]
    pub debug_send_h: f32,
    #[serde(default = "default_flash_sidebar_w")]
    pub wired_sidebar_w: f32,
    #[serde(default = "default_flash_sidebar_w")]
    pub wireless_sidebar_w: f32,
    #[serde(default)]
    pub reduced_motion: bool,
    #[serde(default = "default_log_buffer_limit")]
    pub log_buffer_limit: usize,
    #[serde(default)]
    pub timestamp_format: TimestampFormat,
    #[serde(default = "default_true")]
    pub show_rate_chart_grid: bool,
    #[serde(default = "default_true")]
    pub confirm_danger_actions: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            port_name: String::new(),
            baud: 115200,
            data_bits: 8,
            parity: ParityOpt::None,
            stop_bits: StopOpt::One,
            flow: FlowOpt::None,
            encoding: Encoding::Utf8,
            display_mode: DisplayMode::Text,
            idle_ms: 300,
            save_raw: true,
            auto_scroll: true,
            export_dir: default_export_dir().to_string_lossy().to_string(),
            filter_mode: FilterMode::Include,
            filter_case_sensitive: false,
            filter_pattern: String::new(),
            send_newline: SendNewline::CrLf,
            send_hex: false,
            send_interval_ms: 1000,
            dark_theme: false,
            wired_port_name: String::new(),
            wired_baud: 256000,
            wireless_mode: 0,
            wireless_port_name: String::new(),
            wireless_baud: 256000,
            wifi_host: "192.168.4.1".into(),
            wifi_port: 1,
            bt_name: "BT04-A".into(),
            bt_mac: String::new(),
            firmware_path: String::new(),
            firmware_name: String::new(),
            flash_packet_size: 0,
            wired_protocol: 1,
            isp_baud: 115200,
            isp_reset_isp_mode: 6,
            isp_verify: true,
            isp_run_after: false,
            isp_write_default_options: true,
            isp_reload_before_flash: true,
            isp_f1_option_hex: "A5FFFFFFFFFFFFFF".into(),
            isp_f4_option_hex: "AAFFFFFFFFFF".into(),
            window_x: None,
            window_y: None,
            window_w: None,
            window_h: None,
            window_maximized: false,
            send_history: Vec::new(),
            pinned_commands: Vec::new(),
            debug_sidebar_w: DEBUG_SIDEBAR_W_DEFAULT,
            debug_send_h: DEBUG_SEND_H_DEFAULT,
            wired_sidebar_w: FLASH_SIDEBAR_W_DEFAULT,
            wireless_sidebar_w: FLASH_SIDEBAR_W_DEFAULT,
            reduced_motion: false,
            log_buffer_limit: DEFAULT_LOG_BUFFER_LIMIT,
            timestamp_format: TimestampFormat::DateTime,
            show_rate_chart_grid: true,
            confirm_danger_actions: true,
        }
    }
}

impl AppSettings {
    pub fn load() -> Self {
        let base = settings_base_dir();
        let path = resolve_settings_load_path(&base);
        let Ok(text) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut settings: Self = serde_json::from_str(&text).unwrap_or_default();
        if settings.export_dir.trim().is_empty() {
            settings.export_dir = default_export_dir().to_string_lossy().to_string();
        }
        settings.baud = settings.baud.clamp(1, 4_000_000);
        settings.data_bits = settings.data_bits.clamp(5, 8);
        settings.idle_ms = settings.idle_ms.clamp(50, 5000);
        settings.send_interval_ms = settings.send_interval_ms.clamp(10, 3_600_000);
        settings.wired_baud = settings.wired_baud.clamp(1, 4_000_000);
        settings.wireless_baud = settings.wireless_baud.clamp(1, 4_000_000);
        settings.wireless_mode = settings.wireless_mode.min(1);
        settings.flash_packet_size = settings.flash_packet_size.min(2);
        settings.wired_protocol = settings.wired_protocol.min(1);
        settings.isp_reset_isp_mode = settings.isp_reset_isp_mode.min(12);
        settings.isp_baud = settings.isp_baud.clamp(600, 4_000_000);
        if settings.wifi_port == 0 {
            settings.wifi_port = 1;
        }
        if settings.wifi_host.trim().is_empty() {
            settings.wifi_host = "192.168.4.1".into();
        }
        if settings.isp_f1_option_hex.trim().is_empty() {
            settings.isp_f1_option_hex = "A5FFFFFFFFFFFFFF".into();
        }
        if settings.isp_f4_option_hex.trim().is_empty() {
            settings.isp_f4_option_hex = "AAFFFFFFFFFF".into();
        }
        settings.debug_sidebar_w = settings
            .debug_sidebar_w
            .clamp(DEBUG_SIDEBAR_W_MIN, DEBUG_SIDEBAR_W_MAX);
        settings.debug_send_h = settings
            .debug_send_h
            .clamp(DEBUG_SEND_H_MIN, DEBUG_SEND_H_MAX);
        settings.wired_sidebar_w = settings
            .wired_sidebar_w
            .clamp(FLASH_SIDEBAR_W_MIN, FLASH_SIDEBAR_W_MAX);
        settings.wireless_sidebar_w = settings
            .wireless_sidebar_w
            .clamp(FLASH_SIDEBAR_W_MIN, FLASH_SIDEBAR_W_MAX);
        settings.log_buffer_limit = settings.log_buffer_limit.clamp(1000, 50_000);
        settings
    }

    pub fn save(&self) {
        let path = settings_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, text);
        }
    }
}

pub fn executable_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn default_export_dir() -> PathBuf {
    executable_dir().join("log")
}

fn settings_base_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(executable_dir)
}

fn resolve_settings_load_path(base: &std::path::Path) -> PathBuf {
    let current = base.join("PulseUART").join("settings-v2.json");
    if current.exists() {
        return current;
    }
    let legacy = base.join("SerialLogStudio").join("settings-v2.json");
    if legacy.exists() {
        return legacy;
    }
    current
}

pub fn settings_path() -> PathBuf {
    settings_base_dir().join("PulseUART").join("settings-v2.json")
}

fn resolve_program_log_path(
    local_dir: &std::path::Path,
    fallback_base: &std::path::Path,
) -> PathBuf {
    let local = local_dir.join("ProgramLogs.txt");
    if local.exists() {
        return local;
    }
    let fallback = fallback_base.join("PulseUART").join("ProgramLogs.txt");
    if fallback.exists() {
        return fallback;
    }
    local
}

/// Returns the expected path to `ProgramLogs.txt` without creating any file or directory.
pub fn program_log_path() -> PathBuf {
    resolve_program_log_path(&executable_dir(), &settings_base_dir())
}

pub fn append_program_log(success: bool, target: &str, detail: &str) {
    use std::io::Write;
    let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let tag = if success {
        "Program Success"
    } else {
        "Program Failed"
    };
    let line = format!("[{timestamp}:{tag}:{target}] {detail}\r\n");

    let local_path = executable_dir().join("ProgramLogs.txt");
    if let Ok(mut file) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&local_path)
    {
        let _ = file.write_all(line.as_bytes());
        return;
    }

    let fallback_dir = settings_base_dir().join("PulseUART");
    let _ = fs::create_dir_all(&fallback_dir);
    if let Ok(mut file) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(fallback_dir.join("ProgramLogs.txt"))
    {
        let _ = file.write_all(line.as_bytes());
    }
}

pub fn read_program_log_lines(max_lines: usize) -> Vec<String> {
    let path = program_log_path();
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    let text = match std::str::from_utf8(&bytes) {
        Ok(value) => value.to_string(),
        Err(_) => encoding_rs::GBK.decode(&bytes).0.to_string(),
    };
    let mut lines: Vec<String> = text
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .map(ToString::to_string)
        .collect();
    if lines.len() > max_lines {
        let drop_count = lines.len() - max_lines;
        lines.drain(0..drop_count);
    }
    lines.reverse();
    lines
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlyMcuIniPatch {
    pub reset_isp_mode: Option<u8>,
    pub verify: Option<bool>,
    pub run_after: Option<bool>,
    pub write_default_options: Option<bool>,
    pub reload_before_flash: Option<bool>,
    pub firmware_path: Option<String>,
    pub f1_option_hex: Option<String>,
    pub f4_option_hex: Option<String>,
}

pub fn parse_flymcu_ini(text: &str) -> FlyMcuIniPatch {
    let mut section = String::new();
    let mut patch = FlyMcuIniPatch::default();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = rest.trim().to_ascii_lowercase();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match (section.as_str(), key) {
            ("filesetting", "chkbReloadFile") => {
                patch.reload_before_flash = parse_ini_bool(value);
            }
            ("filesetting", "FileName") => {
                if !value.is_empty() {
                    patch.firmware_path = Some(value.to_string());
                }
            }
            ("stmsetting", "cbRtsDtrUsage->ItemIndex") | ("stmsetting", "cbRtsDtrUsage") => {
                if let Ok(index) = value.parse::<u8>() {
                    patch.reset_isp_mode = Some(index.min(12));
                }
            }
            ("stmsetting", "cbSTMExecAfterFlash") => {
                patch.run_after = parse_ini_bool(value);
            }
            ("stmsetting", "cbVerify") => {
                patch.verify = parse_ini_bool(value);
            }
            ("stmsetting", "cbSTMWriteOption") => {
                patch.write_default_options = parse_ini_bool(value);
            }
            ("stmsetting", "STMOptionBytes") => {
                let hex: String = value
                    .chars()
                    .filter(|ch| ch.is_ascii_hexdigit())
                    .map(|ch| ch.to_ascii_uppercase())
                    .collect();
                if hex.len() == 16 || hex.len() == 32 {
                    patch.f1_option_hex = Some(hex);
                }
            }
            ("stmsetting", "STM32F2_F4OptionBytes") => {
                let hex: String = value
                    .chars()
                    .filter(|ch| ch.is_ascii_hexdigit())
                    .map(|ch| ch.to_ascii_uppercase())
                    .collect();
                if !hex.is_empty() {
                    patch.f4_option_hex = Some(hex);
                }
            }
            _ => {}
        }
    }
    patch
}

fn parse_ini_bool(value: &str) -> Option<bool> {
    match value {
        "1" | "true" | "True" | "TRUE" => Some(true),
        "0" | "false" | "False" | "FALSE" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_old_settings_default_to_flymcu_core_mode() {
        let mut value = serde_json::to_value(AppSettings::default()).unwrap();
        let object = value.as_object_mut().unwrap();
        object.remove("wired_protocol");
        object.remove("isp_baud");
        object.remove("isp_reset_isp_mode");
        object.remove("isp_verify");
        object.remove("isp_run_after");
        object.remove("isp_write_default_options");
        object.remove("isp_reload_before_flash");
        object.remove("isp_f1_option_hex");
        object.remove("isp_f4_option_hex");

        let loaded: AppSettings = serde_json::from_value(value).unwrap();
        assert_eq!(loaded.wired_protocol, 1);
        assert_eq!(loaded.isp_baud, 115200);
        assert_eq!(loaded.isp_reset_isp_mode, 6);
        assert!(loaded.isp_verify);
        assert!(!loaded.isp_run_after);
        assert!(loaded.isp_write_default_options);
        assert!(loaded.isp_reload_before_flash);
        assert_eq!(loaded.isp_f1_option_hex, "A5FFFFFFFFFFFFFF");
    }

    #[test]
    fn parses_real_flymcu2188_config_ini() {
        let sample = "\
[FileSetting]
chkbReloadFile=1
FileName=D:\\STM32\\WHEELTEC.hex
[STMSetting]
cbSTMExecAfterFlash=1
cbVerify=1
cbRtsDtrUsage->ItemIndex=3
cbSTMWriteOption=0
STMOptionBytes=A5FFFFFFFFFFFFFF
STM32F2_F4OptionBytes=AAFFFFF
";
        let patch = parse_flymcu_ini(sample);
        assert_eq!(patch.reload_before_flash, Some(true));
        assert_eq!(patch.firmware_path.as_deref(), Some("D:\\STM32\\WHEELTEC.hex"));
        assert_eq!(patch.run_after, Some(true));
        assert_eq!(patch.verify, Some(true));
        assert_eq!(patch.reset_isp_mode, Some(3));
        assert_eq!(patch.write_default_options, Some(false));
        assert_eq!(patch.f1_option_hex.as_deref(), Some("A5FFFFFFFFFFFFFF"));
        assert_eq!(patch.f4_option_hex.as_deref(), Some("AAFFFFF"));
    }

    #[test]
    fn settings_load_path_prefers_pulseuart_and_falls_back_to_legacy() {
        let root = std::env::temp_dir().join(format!(
            "pulseuart-settings-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let new_path = root.join("PulseUART").join("settings-v2.json");
        let legacy_path = root.join("SerialLogStudio").join("settings-v2.json");

        assert_eq!(resolve_settings_load_path(&root), new_path);

        fs::create_dir_all(legacy_path.parent().unwrap()).unwrap();
        fs::write(&legacy_path, "{}").unwrap();
        assert_eq!(resolve_settings_load_path(&root), legacy_path);

        fs::create_dir_all(new_path.parent().unwrap()).unwrap();
        fs::write(&new_path, "{}").unwrap();
        assert_eq!(resolve_settings_load_path(&root), new_path);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn program_log_path_never_creates_files_or_dirs() {
        let root = std::env::temp_dir().join(format!(
            "pulseuart-program-log-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let local_dir = root.join("bin");
        let fallback_base = root.join("localappdata");

        let resolved = resolve_program_log_path(&local_dir, &fallback_base);
        assert_eq!(resolved, local_dir.join("ProgramLogs.txt"));
        assert!(!local_dir.exists());
        assert!(!fallback_base.exists());
        assert!(!resolved.exists());

        let fallback_log = fallback_base.join("PulseUART").join("ProgramLogs.txt");
        fs::create_dir_all(fallback_log.parent().unwrap()).unwrap();
        fs::write(&fallback_log, "ok\n").unwrap();
        assert_eq!(
            resolve_program_log_path(&local_dir, &fallback_base),
            fallback_log
        );

        let local_log = local_dir.join("ProgramLogs.txt");
        fs::create_dir_all(&local_dir).unwrap();
        fs::write(&local_log, "local\n").unwrap();
        assert_eq!(
            resolve_program_log_path(&local_dir, &fallback_base),
            local_log
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn old_settings_json_gets_safe_v2_2_defaults() {
        let mut value = serde_json::to_value(AppSettings::default()).unwrap();
        let object = value.as_object_mut().unwrap();
        object.remove("reduced_motion");
        object.remove("log_buffer_limit");
        object.remove("timestamp_format");
        object.remove("show_rate_chart_grid");
        object.remove("confirm_danger_actions");

        let loaded: AppSettings = serde_json::from_value(value).unwrap();
        assert!(!loaded.reduced_motion);
        assert_eq!(loaded.log_buffer_limit, 4000);
        assert_eq!(loaded.timestamp_format, TimestampFormat::DateTime);
        assert!(loaded.show_rate_chart_grid);
        assert!(loaded.confirm_danger_actions);
    }
}
