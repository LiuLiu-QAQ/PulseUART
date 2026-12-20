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
        }
    }
}

impl AppSettings {
    pub fn load() -> Self {
        let path = settings_path();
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

pub fn settings_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(executable_dir);
    base.join("SerialLogStudio").join("settings-v2.json")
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

        let loaded: AppSettings = serde_json::from_value(value).unwrap();
        assert_eq!(loaded.wired_protocol, 1);
        assert_eq!(loaded.isp_baud, 115200);
        assert_eq!(loaded.isp_reset_isp_mode, 6);
        assert!(loaded.isp_verify);
        assert!(!loaded.isp_run_after);
        assert!(loaded.isp_write_default_options);
    }
}
