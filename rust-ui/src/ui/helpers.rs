use std::collections::VecDeque;

use gpui_kit::component::{
    ActiveTheme, IndexPath, Theme,
    select::{SearchableVec, SelectState},
    v_flex,
};
use gpui_kit::*;

use crate::PulseUartApp;
use crate::StringSelect;
use crate::flash::FlashPacketSize;

pub(crate) fn make_select(
    items: Vec<String>,
    selected: usize,
    window: &mut Window,
    cx: &mut Context<PulseUartApp>,
) -> StringSelect {
    let selected = selected.min(items.len().saturating_sub(1));
    cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(items),
            Some(IndexPath::new(selected)),
            window,
            cx,
        )
    })
}

pub(crate) fn selected_index_for<T: PartialEq>(items: &[T], value: &T) -> usize {
    items.iter().position(|item| item == value).unwrap_or(0)
}

pub(crate) fn flash_baud_values(current: u32) -> Vec<u32> {
    let mut values = vec![
        9600, 19200, 38400, 57600, 115200, 230400, 256000, 460800, 921600,
    ];
    if !values.contains(&current) {
        values.push(current);
        values.sort_unstable();
    }
    values
}

pub(crate) fn isp_baud_values(current: u32) -> Vec<u32> {
    let mut values = vec![
        600, 1200, 4800, 9600, 14400, 19200, 38400, 57600, 76800, 115200, 128000, 230400, 256000,
        460800,
    ];
    if !values.contains(&current) {
        values.push(current);
        values.sort_unstable();
    }
    values
}

pub(crate) fn packet_size_from_setting(value: u8) -> FlashPacketSize {
    match value {
        1 => FlashPacketSize::K1,
        2 => FlashPacketSize::K128,
        _ => FlashPacketSize::K2,
    }
}

pub(crate) fn wired_protocol_label_index(value: u8) -> usize {
    if value == 1 { 0 } else { 1 }
}

pub(crate) fn wired_protocol_value(label: &str) -> u8 {
    if label.starts_with("STM32") { 1 } else { 0 }
}

pub(crate) fn field(label: &'static str, muted: Hsla, control: impl IntoElement) -> impl IntoElement {
    v_flex()
        .gap_1()
        .min_w_0()
        .child(div().text_xs().text_color(muted).child(label))
        .child(control)
}

pub(crate) fn push_history(history: &mut VecDeque<f64>, value: f64) {
    if history.len() >= 60 {
        history.pop_front();
    }
    history.push_back(value.max(0.0));
}

pub(crate) fn ports_present(labels: &[String]) -> bool {
    !labels.is_empty() && !labels[0].starts_with("未发现串口")
}

#[derive(Clone, Debug)]
pub(crate) struct RatePoint {
    pub(crate) idx: SharedString,
    pub(crate) val: f64,
}

pub(crate) fn build_sparkline_points(history: &VecDeque<f64>, min_len: usize) -> Vec<RatePoint> {
    let target = history.len().max(min_len);
    let pad = target.saturating_sub(history.len());
    let mut points = Vec::with_capacity(target);
    for i in 0..pad {
        points.push(RatePoint {
            idx: SharedString::from(i.to_string()),
            val: 0.0,
        });
    }
    for (i, value) in history.iter().enumerate() {
        points.push(RatePoint {
            idx: SharedString::from((pad + i).to_string()),
            val: *value,
        });
    }
    points
}

pub(crate) fn classify_serial_line_color(
    message: &str,
    default_fg: Hsla,
    danger_fg: Hsla,
    warning_fg: Hsla,
    green_fg: Hsla,
) -> Hsla {
    let upper = message.to_ascii_uppercase();
    if upper.contains("[ERROR]") || upper.contains("[ERR]") || upper.contains("FATAL") || upper.contains("FAIL") {
        danger_fg
    } else if upper.contains("[WARN]") || upper.contains("WARNING") {
        warning_fg
    } else if upper.contains("[OK]") || upper.contains("READY") || upper.contains("SUCCESS") {
        green_fg
    } else {
        default_fg
    }
}

pub(crate) fn classify_flash_line_color(
    line: &str,
    default_fg: Hsla,
    danger_fg: Hsla,
    warning_fg: Hsla,
    green_fg: Hsla,
) -> Hsla {
    if line.contains("错误")
        || line.contains("失败")
        || line.contains("超时")
        || line.contains("NACK")
        || line.contains("EOF")
        || line.contains("拒绝")
        || line.contains("不可解除")
    {
        danger_fg
    } else if line.contains("重发")
        || line.contains("Level 1")
        || line.contains("保护")
        || line.contains("跳过")
        || line.contains("停止")
    {
        warning_fg
    } else if line.contains("成功") || line.contains("同步成功") || line.contains("已完成") || line.contains("完成。") {
        green_fg
    } else {
        default_fg
    }
}

pub(crate) fn apply_brand_theme(cx: &mut App) {
    let dark = cx.theme().mode.is_dark();
    let (primary, hover, active, canvas, surface, title_bar, border) = if dark {
        (
            gpui_kit::rgb(0x3aa0f3).into(),
            gpui_kit::rgb(0x52b0ff).into(),
            gpui_kit::rgb(0x2886d6).into(),
            gpui_kit::rgb(0x101317).into(),
            gpui_kit::rgb(0x191d24).into(),
            gpui_kit::rgb(0x14181e).into(),
            gpui_kit::rgb(0x29303b).into(),
        )
    } else {
        (
            gpui_kit::rgb(0x0067c0).into(),
            gpui_kit::rgb(0x005aa7).into(),
            gpui_kit::rgb(0x004f93).into(),
            gpui_kit::rgb(0xf2f5f9).into(),
            gpui_kit::rgb(0xffffff).into(),
            gpui_kit::rgb(0xf8fafc).into(),
            gpui_kit::rgb(0xdfe5ee).into(),
        )
    };
    let foreground: Hsla = gpui_kit::rgb(0xffffff).into();
    Theme::update(cx, |theme| {
        theme.primary = primary;
        theme.primary_hover = hover;
        theme.primary_active = active;
        theme.primary_foreground = foreground;
        theme.button_primary = primary;
        theme.button_primary_hover = hover;
        theme.button_primary_active = active;
        theme.button_primary_foreground = foreground;
        theme.ring = primary;
        theme.background = surface;
        theme.muted = canvas;
        theme.title_bar = title_bar;
        theme.border = border;
    });
}

pub(crate) fn validate_firmware_path(
    path: &str,
    fallback_name: &str,
    require_bin: bool,
) -> Result<(String, String), String> {
    let path = path.trim();
    if path.is_empty() {
        return Err(if require_bin {
            "请先选择要烧录的 .bin 固件文件。".into()
        } else {
            "请先选择要烧录的 HEX / BIN / S19 固件文件。".into()
        });
    }
    let path = std::path::Path::new(path);
    if require_bin
        && !path
            .extension()
            .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("bin"))
    {
        return Err("WHEELTEC 有线/无线 BootLoader 模式仅支持 .bin 固件。".into());
    }
    let metadata =
        std::fs::metadata(path).map_err(|error| format!("无法读取固件文件：{}", error))?;
    if !metadata.is_file() {
        return Err("所选固件路径不是文件。".into());
    }
    if metadata.len() == 0 {
        return Err("固件大小为 0 字节。".into());
    }
    let name = if fallback_name.trim().is_empty() {
        path.file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "firmware".into())
    } else {
        fallback_name.trim().to_string()
    };
    Ok((path.to_string_lossy().to_string(), name))
}
