#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

extern crate gpui_kit as gpui;

mod author_cards;
mod backend;
mod flash;
mod model;
mod stm_isp;
mod ui;

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use backend::{
    CompiledFilter, DisplayEntry, PortInfo, SessionControl, SessionInfo, SessionRequest,
};
use chrono::Local;
use flash::{FlashEvent, FlashPacketSize, FlashRequest, FlashTransport};
use gpui_kit::base::animation::{EffectTransition, ease_out_cubic};
use gpui_kit::component::{
    ActiveTheme, IndexPath, Theme, ThemeMode, TitleBar,
    input::{InputEvent, InputState, TextareaState},
    select::{SearchableVec, SelectEvent, SelectState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use model::{
    AppSettings, DEBUG_SEND_H_DEFAULT, DEBUG_SEND_H_MAX, DEBUG_SEND_H_MIN,
    DEBUG_SIDEBAR_W_DEFAULT, DEBUG_SIDEBAR_W_MAX, DEBUG_SIDEBAR_W_MIN, DisplayMode, Encoding,
    FLASH_SIDEBAR_W_DEFAULT, FLASH_SIDEBAR_W_MAX, FLASH_SIDEBAR_W_MIN, FilterMode, FlowOpt,
    ParityOpt, SendNewline, StopOpt, append_program_log, parse_flymcu_ini, program_log_path,
    read_program_log_lines,
};
use smol::Timer;
use author_cards::{
    AVATAR_KOALA_JPG, AVATAR_LIULIU_JPG, AuthorCardAssets, AuroraBlob, KOALA_CARD_DARK_SVG,
    KOALA_CARD_LIGHT_SVG, LIULIU_CARD_DARK_SVG, LIULIU_CARD_LIGHT_SVG, ABOUT_CARD_COLLAPSE_SECS,
    ABOUT_CARD_EXPAND_SECS, ABOUT_CARD_WRITE_COLLAPSE_SECS, ABOUT_CARD_WRITE_DELAY_SECS,
    ABOUT_CARD_WRITE_EXPAND_SECS, ease_in_out_cubic, interpolate_card_expand,
    make_aurora_blob_svg, make_scrolling_wave_svg, strip_svg_aurora_layer,
};
use ui::{
    apply_brand_theme, flash_baud_values, isp_baud_values, make_select, packet_size_from_setting,
    ports_present, push_history, selected_index_for, validate_firmware_path,
    wired_protocol_label_index, wired_protocol_value,
};
use stm_isp::{
    F1OptionConfig, IspOperation, IspRequest, ResetIspMode, compress_f1_option_bytes_to_hex,
    parse_f1_option_hex,
};

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/pulseuart-icon.png");

pub(crate) type StringSelect = Entity<SelectState<SearchableVec<String>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ActiveResize {
    DebugSidebar,
    DebugSendHeight,
    WiredSidebar,
    WirelessSidebar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Debug = 0,
    WiredFlash = 1,
    WirelessFlash = 2,
    About = 3,
    Settings = 4,
}

impl Page {
    pub(crate) const ALL: [Page; 4] = [
        Page::Debug,
        Page::WiredFlash,
        Page::WirelessFlash,
        Page::About,
    ];

    pub(crate) fn index(self) -> usize {
        self as usize
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Page::Debug => "串口调试",
            Page::WiredFlash => "有线烧录",
            Page::WirelessFlash => "无线烧录",
            Page::About => "关于",
            Page::Settings => "设置",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum IspSubTab {
    #[default]
    Basic = 0,
    Options = 1,
    Protection = 2,
    History = 3,
}

impl IspSubTab {
    pub(crate) const ALL: [IspSubTab; 4] = [
        IspSubTab::Basic,
        IspSubTab::Options,
        IspSubTab::Protection,
        IspSubTab::History,
    ];

    pub(crate) fn index(self) -> usize {
        self as usize
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            IspSubTab::Basic => "基础编程",
            IspSubTab::Options => "选项字节",
            IspSubTab::Protection => "保护与恢复",
            IspSubTab::History => "烧录历史",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PendingDangerAction {
    EraseChip,
    UnprotectChip,
    WriteUnprotect,
    ReadoutProtect,
    WriteF1Options([u8; 8]),
}

impl PendingDangerAction {
    pub(crate) fn title(&self) -> &'static str {
        match self {
            Self::EraseChip => "确认执行全片擦除？",
            Self::UnprotectChip => "确认解除读保护（0x92）？",
            Self::WriteUnprotect => "确认解除写保护（0x73）？",
            Self::ReadoutProtect => "高危：确认启用读保护（0x82）？",
            Self::WriteF1Options(_) => "确认写入 STM32F1 选项字节？",
        }
    }

    pub(crate) fn warning(&self) -> &'static str {
        match self {
            Self::EraseChip => "将清空芯片主 FLASH 中的全部程序与数据，执行期间请勿断电。",
            Self::UnprotectChip => "解除 Level 1 读保护时会强制全片擦除主 FLASH，并触发芯片自动复位与重同步。",
            Self::WriteUnprotect => "将清除写保护位（WRP），芯片完成后会自动复位并重新同步。",
            Self::ReadoutProtect => "启用读保护 Level 1 后将禁止读取 FLASH；以后如需再次读取或烧录，必须执行 0x92 解除保护并全片擦除！",
            Self::WriteF1Options(_) => "将向 STM32F1 地址 0x1FFFF800 写入带反码的 16 字节选项字节；若 RDP 不为 0xA5 将启用读保护。",
        }
    }

    pub(crate) fn confirm_label(&self) -> &'static str {
        match self {
            Self::EraseChip => "确认擦除",
            Self::UnprotectChip => "确认解除读保护",
            Self::WriteUnprotect => "确认解除写保护",
            Self::ReadoutProtect => "确认启用读保护",
            Self::WriteF1Options(_) => "确认写入",
        }
    }
}

pub(crate) struct ActiveSession {
    pub(crate) info: SessionInfo,
    pub(crate) control: SessionControl,
}

pub(crate) struct PulseUartApp {
    pub(crate) settings: AppSettings,
    pub(crate) _subscriptions: Vec<Subscription>,
    pub(crate) events_tx: Sender<backend::BackendEvent>,
    pub(crate) flash_tx: Sender<FlashEvent>,
    pub(crate) page: Page,
    pub(crate) previous_page: Page,
    pub(crate) page_epoch: u64,
    pub(crate) confirm_reset_settings: bool,

    pub(crate) ports: Vec<PortInfo>,
    pub(crate) port_select: StringSelect,
    pub(crate) baud_select: StringSelect,
    pub(crate) data_bits_select: StringSelect,
    pub(crate) parity_select: StringSelect,
    pub(crate) stop_bits_select: StringSelect,
    pub(crate) flow_select: StringSelect,
    pub(crate) encoding_select: StringSelect,
    pub(crate) display_select: StringSelect,
    pub(crate) idle_select: StringSelect,
    pub(crate) filter_mode_select: StringSelect,
    pub(crate) newline_select: StringSelect,
    pub(crate) wired_port_select: StringSelect,
    pub(crate) wired_baud_select: StringSelect,
    pub(crate) wired_protocol_select: StringSelect,
    pub(crate) isp_baud_select: StringSelect,
    pub(crate) isp_reset_isp_select: StringSelect,
    pub(crate) wireless_port_select: StringSelect,
    pub(crate) wireless_baud_select: StringSelect,
    pub(crate) wireless_mode_select: StringSelect,
    pub(crate) packet_size_select: StringSelect,

    pub(crate) filter_input: Entity<InputState>,
    pub(crate) send_input: Entity<TextareaState>,
    pub(crate) send_interval_input: Entity<InputState>,
    pub(crate) wifi_host_input: Entity<InputState>,
    pub(crate) wifi_port_input: Entity<InputState>,
    pub(crate) bt_name_input: Entity<InputState>,
    pub(crate) bt_mac_input: Entity<InputState>,
    pub(crate) isp_f1_option_input: Entity<InputState>,

    pub(crate) auto_scroll: bool,
    pub(crate) save_raw: bool,
    pub(crate) filter_case_sensitive: bool,
    pub(crate) send_hex: bool,
    pub(crate) timed_send: bool,
    pub(crate) last_timed_send: Instant,

    pub(crate) compiled_filter: Option<CompiledFilter>,
    pub(crate) filter_error: Option<String>,
    pub(crate) history: VecDeque<DisplayEntry>,
    pub(crate) visible: VecDeque<DisplayEntry>,
    pub(crate) visible_snapshot: Arc<Vec<DisplayEntry>>,
    pub(crate) log_scroll: UniformListScrollHandle,

    pub(crate) opening: bool,
    pub(crate) pending_session_id: Option<u64>,
    pub(crate) pending_cancel: Option<Arc<AtomicBool>>,
    pub(crate) next_session_id: u64,
    pub(crate) active: Option<ActiveSession>,
    pub(crate) last_info: Option<SessionInfo>,

    pub(crate) received_bytes: u64,
    pub(crate) sent_bytes: u64,
    pub(crate) total_entries: u64,
    pub(crate) rx_rate: f64,
    pub(crate) tx_rate: f64,
    pub(crate) rx_history: VecDeque<f64>,
    pub(crate) tx_history: VecDeque<f64>,
    pub(crate) last_sample: Instant,
    pub(crate) last_rx_sample: u64,
    pub(crate) last_tx_sample: u64,

    pub(crate) status: String,
    pub(crate) error: Option<String>,

    pub(crate) flash_cancel: Option<Arc<AtomicBool>>,
    pub(crate) flash_running: bool,
    pub(crate) flash_progress: f32,
    pub(crate) flash_sent_packets: usize,
    pub(crate) flash_total_packets: usize,
    pub(crate) flash_bytes_done: usize,
    pub(crate) flash_bytes_total: usize,
    pub(crate) flash_started_at: Option<Instant>,
    pub(crate) flash_transfer_started_at: Option<Instant>,
    pub(crate) flash_elapsed_secs: f32,
    pub(crate) flash_speed_bps: f64,
    pub(crate) flash_eta_secs: Option<f32>,
    pub(crate) flash_status: String,
    pub(crate) flash_log: VecDeque<String>,
    pub(crate) flash_log_snapshot: Arc<Vec<String>>,
    pub(crate) flash_log_scroll: UniformListScrollHandle,

    pub(crate) isp_sub_tab: IspSubTab,
    pub(crate) pending_danger: Option<PendingDangerAction>,
    pub(crate) pending_f1_option_sync: Option<String>,
    pub(crate) pending_reset_mode_sync: Option<u8>,
    pub(crate) pending_ports_sync: Option<(Vec<PortInfo>, Option<String>)>,
    pub(crate) last_port_poll: Instant,
    pub(crate) last_option_family: String,
    pub(crate) last_option_model: String,
    pub(crate) last_option_pid: Option<u16>,
    pub(crate) last_option_rdp: Option<u8>,
    pub(crate) last_option_bytes: Vec<u8>,
    pub(crate) program_logs: Vec<String>,
    pub(crate) active_flash_target: String,
    pub(crate) active_flash_detail: String,

    pub(crate) app_icon: Arc<Image>,
    pub(crate) avatar_liuliu: Arc<Image>,
    pub(crate) avatar_koala: Arc<Image>,
    pub(crate) card_assets: Option<AuthorCardAssets>,
    pub(crate) card_assets_requested_dark: Option<bool>,
    pub(crate) about_anim_start: Instant,
    pub(crate) about_intro_started: Option<Instant>,
    pub(crate) about_card_hovered: [bool; 2],
    pub(crate) about_card_expand: [f32; 2],
    pub(crate) about_card_from: [f32; 2],
    pub(crate) about_card_target: [f32; 2],
    pub(crate) about_card_anim_start: [Instant; 2],
    pub(crate) about_card_duration: [f32; 2],
    pub(crate) about_card_write: [f32; 2],
    pub(crate) about_card_write_from: [f32; 2],
    pub(crate) about_card_write_target: [f32; 2],
    pub(crate) about_anim_loop_active: bool,

    pub(crate) focus_handle: FocusHandle,
    pub(crate) pending_focus_filter: bool,
    pub(crate) last_bounds_saved: Instant,
    pub(crate) active_resize: Option<(ActiveResize, f32, f32)>,
    pub(crate) hovered_resize: Option<ActiveResize>,
}

impl PulseUartApp {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = AppSettings::load();
        Theme::change(
            if settings.dark_theme {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(window),
            cx,
        );
        apply_brand_theme(cx);

        let (events_tx, events_rx) = mpsc::channel();
        let (flash_tx, flash_rx) = mpsc::channel();
        let ports = backend::list_ports();
        let mut port_labels: Vec<String> = ports.iter().map(|port| port.label.clone()).collect();
        if port_labels.is_empty() {
            port_labels.push("未发现串口（点击刷新）".into());
        }
        let has_ports = ports_present(&port_labels);
        let port_index = ports
            .iter()
            .position(|port| port.name == settings.port_name)
            .unwrap_or(0);
        let port_select = make_select(port_labels.clone(), port_index, window, cx);

        let baud_values: Vec<u32> = vec![
            1200, 2400, 4800, 9600, 14400, 19200, 38400, 57600, 115200, 230400, 460800, 921600,
            1_000_000, 1_500_000, 2_000_000, 3_000_000,
        ];
        let baud_items: Vec<String> = baud_values.iter().map(u32::to_string).collect();
        let baud_select = make_select(
            baud_items,
            selected_index_for(&baud_values, &settings.baud),
            window,
            cx,
        );

        let data_values = [5u8, 6, 7, 8];
        let data_items: Vec<String> = data_values.iter().map(u8::to_string).collect();
        let data_bits_select = make_select(
            data_items,
            selected_index_for(&data_values, &settings.data_bits),
            window,
            cx,
        );

        let parity_values = [ParityOpt::None, ParityOpt::Odd, ParityOpt::Even];
        let parity_items: Vec<String> = parity_values
            .iter()
            .map(|value| value.label().to_string())
            .collect();
        let parity_select = make_select(
            parity_items,
            selected_index_for(&parity_values, &settings.parity),
            window,
            cx,
        );

        let stop_values = [StopOpt::One, StopOpt::Two];
        let stop_items: Vec<String> = stop_values
            .iter()
            .map(|value| value.label().to_string())
            .collect();
        let stop_bits_select = make_select(
            stop_items,
            selected_index_for(&stop_values, &settings.stop_bits),
            window,
            cx,
        );

        let flow_values = [FlowOpt::None, FlowOpt::Hardware, FlowOpt::Software];
        let flow_items: Vec<String> = flow_values
            .iter()
            .map(|value| value.label().to_string())
            .collect();
        let flow_select = make_select(
            flow_items,
            selected_index_for(&flow_values, &settings.flow),
            window,
            cx,
        );

        let encoding_values = [Encoding::Utf8, Encoding::Gbk];
        let encoding_items: Vec<String> = encoding_values
            .iter()
            .map(|value| value.label().to_string())
            .collect();
        let encoding_select = make_select(
            encoding_items,
            selected_index_for(&encoding_values, &settings.encoding),
            window,
            cx,
        );

        let display_values = [DisplayMode::Text, DisplayMode::Hex];
        let display_items: Vec<String> = display_values
            .iter()
            .map(|value| value.label().to_string())
            .collect();
        let display_select = make_select(
            display_items,
            selected_index_for(&display_values, &settings.display_mode),
            window,
            cx,
        );

        let idle_values = [200u64, 300, 500, 1000];
        let idle_items: Vec<String> = idle_values
            .iter()
            .map(|value| format!("{} ms", value))
            .collect();
        let idle_select = make_select(
            idle_items,
            selected_index_for(&idle_values, &settings.idle_ms),
            window,
            cx,
        );

        let filter_values = [FilterMode::Include, FilterMode::Exclude, FilterMode::Regex];
        let filter_items: Vec<String> = filter_values
            .iter()
            .map(|value| value.label().to_string())
            .collect();
        let filter_mode_select = make_select(
            filter_items,
            selected_index_for(&filter_values, &settings.filter_mode),
            window,
            cx,
        );

        let newline_values = [
            SendNewline::None,
            SendNewline::CrLf,
            SendNewline::Lf,
            SendNewline::Cr,
        ];
        let newline_items: Vec<String> = newline_values
            .iter()
            .map(|value| value.label().to_string())
            .collect();
        let newline_select = make_select(
            newline_items,
            selected_index_for(&newline_values, &settings.send_newline),
            window,
            cx,
        );

        let wired_ports_index = ports
            .iter()
            .position(|port| port.name == settings.wired_port_name)
            .unwrap_or(0);
        let wired_port_select = make_select(port_labels.clone(), wired_ports_index, window, cx);
        let wired_baud_values = flash_baud_values(settings.wired_baud);
        let wired_baud_items: Vec<String> = wired_baud_values.iter().map(u32::to_string).collect();
        let wired_baud_select = make_select(
            wired_baud_items,
            selected_index_for(&wired_baud_values, &settings.wired_baud),
            window,
            cx,
        );
        let wired_protocol_select = make_select(
            vec![
                "STM32 系统 BootLoader（FlyMcu 兼容）".into(),
                "BootLoader / IAP（WHEELTEC 兼容）".into(),
            ],
            wired_protocol_label_index(settings.wired_protocol),
            window,
            cx,
        );
        let isp_baud_values = isp_baud_values(settings.isp_baud);
        let isp_baud_items: Vec<String> = isp_baud_values.iter().map(u32::to_string).collect();
        let isp_baud_select = make_select(
            isp_baud_items,
            selected_index_for(&isp_baud_values, &settings.isp_baud),
            window,
            cx,
        );
        let reset_isp_values = ResetIspMode::ALL;
        let reset_isp_items: Vec<String> = reset_isp_values
            .iter()
            .map(|mode| mode.label().to_string())
            .collect();
        let isp_reset_isp_select = make_select(
            reset_isp_items,
            selected_index_for(
                &reset_isp_values,
                &ResetIspMode::from_index(settings.isp_reset_isp_mode),
            ),
            window,
            cx,
        );

        let wireless_ports_index = ports
            .iter()
            .position(|port| port.name == settings.wireless_port_name)
            .unwrap_or(0);
        let wireless_port_select =
            make_select(port_labels.clone(), wireless_ports_index, window, cx);
        let wireless_baud_values = flash_baud_values(settings.wireless_baud);
        let wireless_baud_items: Vec<String> =
            wireless_baud_values.iter().map(u32::to_string).collect();
        let wireless_baud_select = make_select(
            wireless_baud_items,
            selected_index_for(&wireless_baud_values, &settings.wireless_baud),
            window,
            cx,
        );
        let wireless_mode_select = make_select(
            vec!["蓝牙 SPP（COM 口）".into(), "Wi-Fi（TCP）".into()],
            settings.wireless_mode as usize,
            window,
            cx,
        );
        let packet_size_values = [
            FlashPacketSize::K2,
            FlashPacketSize::K1,
            FlashPacketSize::K128,
        ];
        let packet_size_items: Vec<String> = packet_size_values
            .iter()
            .map(|value| match value {
                FlashPacketSize::K2 => "2K（推荐）".into(),
                FlashPacketSize::K1 => "1K".into(),
                FlashPacketSize::K128 => "128 bytes".into(),
            })
            .collect();
        let configured_packet_size = packet_size_from_setting(settings.flash_packet_size);
        let packet_size_select = make_select(
            packet_size_items,
            selected_index_for(&packet_size_values, &configured_packet_size),
            window,
            cx,
        );

        let filter_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("筛选报文：[SENSOR] 或 error|warn")
                .default_value(settings.filter_pattern.clone())
        });
        let send_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("输入要发送的文本或 HEX 字节，支持多行")
                .rows(4)
                .default_value("")
        });
        let send_interval_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("1000")
                .default_value(settings.send_interval_ms.to_string())
        });
        let wifi_host_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("192.168.4.1")
                .default_value(settings.wifi_host.clone())
        });
        let wifi_port_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("1")
                .default_value(settings.wifi_port.to_string())
        });
        let bt_name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("BT04-A")
                .default_value(settings.bt_name.clone())
        });
        let bt_mac_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("AA:BB:CC:DD:EE:FF（仅用于识别）")
                .default_value(settings.bt_mac.clone())
        });
        let isp_f1_option_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("A5FFFFFFFFFFFFFF")
                .default_value(settings.isp_f1_option_hex.clone())
        });

        let mut subscriptions = Vec::new();

        subscriptions.push(cx.subscribe_in(
            &port_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(port) = this.ports.iter().find(|port| &port.label == label)
                {
                    this.settings.port_name = port.name.clone();
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &baud_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Ok(value) = label.parse::<u32>()
                {
                    this.settings.baud = value.clamp(1, 4_000_000);
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &data_bits_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Ok(value) = label.parse::<u8>()
                {
                    this.settings.data_bits = value.clamp(5, 8);
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &parity_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    this.settings.parity = match label.as_str() {
                        "奇校验" => ParityOpt::Odd,
                        "偶校验" => ParityOpt::Even,
                        _ => ParityOpt::None,
                    };
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &stop_bits_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    this.settings.stop_bits = if label == "2" {
                        StopOpt::Two
                    } else {
                        StopOpt::One
                    };
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &flow_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    this.settings.flow = match label.as_str() {
                        "RTS/CTS 硬件流控" => FlowOpt::Hardware,
                        "XON/XOFF 软件流控" => FlowOpt::Software,
                        _ => FlowOpt::None,
                    };
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &encoding_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    this.settings.encoding = if label.starts_with("GB") {
                        Encoding::Gbk
                    } else {
                        Encoding::Utf8
                    };
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &display_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    this.settings.display_mode = if label.starts_with("HEX") {
                        DisplayMode::Hex
                    } else {
                        DisplayMode::Text
                    };
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &idle_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(value) = label
                        .split_whitespace()
                        .next()
                        .and_then(|part| part.parse::<u64>().ok())
                {
                    this.settings.idle_ms = value.clamp(50, 5000);
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &filter_mode_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    this.settings.filter_mode = match label.as_str() {
                        "排除关键字" => FilterMode::Exclude,
                        "正则表达式" => FilterMode::Regex,
                        _ => FilterMode::Include,
                    };
                    this.settings.save();
                    this.recompile_filter();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &newline_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    this.settings.send_newline = match label.as_str() {
                        "LF (\\n)" => SendNewline::Lf,
                        "CR (\\r)" => SendNewline::Cr,
                        "无换行" => SendNewline::None,
                        _ => SendNewline::CrLf,
                    };
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &filter_input,
            window,
            |this, state, event: &InputEvent, _, cx| match event {
                InputEvent::Change => {
                    this.settings.filter_pattern = state.read(cx).value().to_string();
                    this.settings.save();
                    this.recompile_filter();
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => {
                    cx.notify();
                }
                _ => {}
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &send_input,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if this.send_hex && matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &send_interval_input,
            window,
            |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = state.read(cx).value().to_string();
                    if let Ok(value) = text.trim().parse::<u64>() {
                        this.settings.send_interval_ms = value.clamp(10, 3_600_000);
                        this.settings.save();
                    }
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &wired_port_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(port) = this.ports.iter().find(|port| &port.label == label)
                {
                    this.settings.wired_port_name = port.name.clone();
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &wireless_port_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(port) = this.ports.iter().find(|port| &port.label == label)
                {
                    this.settings.wireless_port_name = port.name.clone();
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &wired_baud_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Ok(value) = label.parse::<u32>()
                {
                    this.settings.wired_baud = value.clamp(1, 4_000_000);
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &wired_protocol_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    this.settings.wired_protocol = wired_protocol_value(label);
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &isp_baud_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Ok(value) = label.parse::<u32>()
                {
                    this.settings.isp_baud = value.clamp(600, 4_000_000);
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &isp_reset_isp_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(index) = ResetIspMode::ALL
                        .iter()
                        .position(|mode| mode.label() == label)
                {
                    this.settings.isp_reset_isp_mode = index as u8;
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &wireless_baud_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Ok(value) = label.parse::<u32>()
                {
                    this.settings.wireless_baud = value.clamp(1, 4_000_000);
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &wireless_mode_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    this.settings.wireless_mode = if label.starts_with("Wi-Fi") { 1 } else { 0 };
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &packet_size_select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    this.settings.flash_packet_size = if label.starts_with("2K") {
                        0
                    } else if label.starts_with("1K") {
                        1
                    } else {
                        2
                    };
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &wifi_host_input,
            window,
            |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.wifi_host = state.read(cx).value().to_string();
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &wifi_port_input,
            window,
            |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = state.read(cx).value().to_string();
                    if let Ok(value) = text.trim().parse::<u16>()
                        && value > 0
                    {
                        this.settings.wifi_port = value;
                        this.settings.save();
                    }
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &bt_name_input,
            window,
            |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.bt_name = state.read(cx).value().to_string();
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &isp_f1_option_input,
            window,
            |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.isp_f1_option_hex = state
                        .read(cx)
                        .value()
                        .to_string()
                        .to_ascii_uppercase();
                    this.settings.save();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &bt_mac_input,
            window,
            |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.bt_mac = state.read(cx).value().to_string();
                    this.settings.save();
                    cx.notify();
                }
            },
        ));

        let compiled_filter = CompiledFilter::compile(
            settings.filter_mode,
            &settings.filter_pattern,
            settings.filter_case_sensitive,
        )
        .ok()
        .flatten();
        let filter_error = CompiledFilter::compile(
            settings.filter_mode,
            &settings.filter_pattern,
            settings.filter_case_sensitive,
        )
        .err();

        subscriptions.push(cx.observe_window_bounds(window, |this, window, cx| {
            let now = Instant::now();
            if now.saturating_duration_since(this.last_bounds_saved) < Duration::from_millis(400) {
                return;
            }
            this.last_bounds_saved = now;
            match window.window_bounds() {
                WindowBounds::Maximized(_) => {
                    this.settings.window_maximized = true;
                }
                WindowBounds::Windowed(bounds) => {
                    this.settings.window_maximized = false;
                    this.settings.window_x = Some(f32::from(bounds.origin.x));
                    this.settings.window_y = Some(f32::from(bounds.origin.y));
                    this.settings.window_w = Some(f32::from(bounds.size.width));
                    this.settings.window_h = Some(f32::from(bounds.size.height));
                }
                WindowBounds::Fullscreen(_) => {}
            }
            let snapshot = this.settings.clone();
            cx.background_executor()
                .spawn(async move {
                    snapshot.save();
                })
                .detach();
        }));
        let focus_handle = cx.focus_handle();

        let mut app = Self {
            auto_scroll: settings.auto_scroll,
            save_raw: settings.save_raw,
            filter_case_sensitive: settings.filter_case_sensitive,
            send_hex: settings.send_hex,
            timed_send: false,
            last_timed_send: Instant::now(),
            settings,
            _subscriptions: subscriptions,
            events_tx,
            flash_tx,
            page: Page::Debug,
            previous_page: Page::Debug,
            page_epoch: 0,
            confirm_reset_settings: false,
            ports,
            port_select,
            baud_select,
            data_bits_select,
            parity_select,
            stop_bits_select,
            flow_select,
            encoding_select,
            display_select,
            idle_select,
            filter_mode_select,
            newline_select,
            wired_port_select,
            wired_baud_select,
            wired_protocol_select,
            isp_baud_select,
            isp_reset_isp_select,
            wireless_port_select,
            wireless_baud_select,
            wireless_mode_select,
            packet_size_select,
            filter_input,
            send_input,
            send_interval_input,
            wifi_host_input,
            wifi_port_input,
            bt_name_input,
            bt_mac_input,
            isp_f1_option_input,
            compiled_filter,
            filter_error,
            history: VecDeque::new(),
            visible: VecDeque::new(),
            visible_snapshot: Arc::new(Vec::new()),
            log_scroll: UniformListScrollHandle::new(),
            opening: false,
            pending_session_id: None,
            pending_cancel: None,
            next_session_id: 1,
            active: None,
            last_info: None,
            received_bytes: 0,
            sent_bytes: 0,
            total_entries: 0,
            rx_rate: 0.0,
            tx_rate: 0.0,
            rx_history: VecDeque::new(),
            tx_history: VecDeque::new(),
            last_sample: Instant::now(),
            last_rx_sample: 0,
            last_tx_sample: 0,
            status: if has_ports {
                "就绪：选择串口后点击“打开串口”，数据会自动写入日志。".into()
            } else {
                "未发现串口。蓝牙 SPP 请先配对，USB-TTL 请确认驱动已安装。".into()
            },
            error: None,
            flash_cancel: None,
            flash_running: false,
            flash_progress: 0.0,
            flash_sent_packets: 0,
            flash_total_packets: 0,
            flash_bytes_done: 0,
            flash_bytes_total: 0,
            flash_started_at: None,
            flash_transfer_started_at: None,
            flash_elapsed_secs: 0.0,
            flash_speed_bps: 0.0,
            flash_eta_secs: None,
            flash_status: "等待选择固件与烧录通道。".into(),
            flash_log: VecDeque::new(),
            flash_log_snapshot: Arc::new(Vec::new()),
            flash_log_scroll: UniformListScrollHandle::new(),
            isp_sub_tab: IspSubTab::Basic,
            pending_danger: None,
            pending_f1_option_sync: None,
            pending_reset_mode_sync: None,
            pending_ports_sync: None,
            last_port_poll: Instant::now(),
            last_option_family: String::new(),
            last_option_model: String::new(),
            last_option_pid: None,
            last_option_rdp: None,
            last_option_bytes: Vec::new(),
            program_logs: read_program_log_lines(200),
            active_flash_target: String::new(),
            active_flash_detail: String::new(),
            app_icon: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                APP_ICON_PNG.to_vec(),
            )),
            avatar_liuliu: Arc::new(Image::from_bytes(
                ImageFormat::Jpeg,
                AVATAR_LIULIU_JPG.to_vec(),
            )),
            avatar_koala: Arc::new(Image::from_bytes(
                ImageFormat::Jpeg,
                AVATAR_KOALA_JPG.to_vec(),
            )),
            card_assets: None,
            card_assets_requested_dark: None,
            about_anim_start: Instant::now(),
            about_intro_started: None,
            about_card_hovered: [false; 2],
            about_card_expand: [1.0, 1.0],
            about_card_from: [1.0, 1.0],
            about_card_target: [1.0, 1.0],
            about_card_anim_start: [Instant::now(); 2],
            about_card_duration: [ABOUT_CARD_EXPAND_SECS; 2],
            about_card_write: [1.0, 1.0],
            about_card_write_from: [1.0, 1.0],
            about_card_write_target: [1.0, 1.0],
            about_anim_loop_active: false,
            focus_handle,
            pending_focus_filter: false,
            last_bounds_saved: Instant::now(),
            active_resize: None,
            hovered_resize: None,
        };

        // Author card SVG textures are lazy-loaded only when entering Page::About
        // (for the active theme only) and dropped when leaving Page::About to keep
        // baseline startup memory and CPU minimal on the workbench pages.

        // About page card animations are spawned on-demand by ensure_about_anim_loop()
        // so idle pages and collapsed cards incur zero timer wakeups and zero redraws.

        if !app.ports.is_empty() {
            let first_port = app.ports[0].name.clone();
            if app.settings.port_name.is_empty() {
                app.settings.port_name = first_port.clone();
            }
            if app.settings.wired_port_name.is_empty() {
                app.settings.wired_port_name = first_port.clone();
            }
            if app.settings.wireless_port_name.is_empty() {
                app.settings.wireless_port_name = first_port;
            }
            app.settings.save();
        }
        app.start_polling(events_rx, flash_rx, cx);
        app
    }

    pub(crate) fn start_polling(
        &mut self,
        receiver: Receiver<backend::BackendEvent>,
        flash_receiver: Receiver<FlashEvent>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let mut next_delay = Duration::from_millis(200);
            loop {
                Timer::after(next_delay).await;
                let events: Vec<_> = receiver.try_iter().collect();
                let flash_events: Vec<_> = flash_receiver.try_iter().collect();
                let had_events = !events.is_empty();
                let had_flash_events = !flash_events.is_empty();
                let keep_running = this.update(cx, |this, cx| {
                    if had_events {
                        this.handle_backend_events(events);
                    }
                    if had_flash_events {
                        this.handle_flash_events(flash_events);
                    }
                    if this.active.is_some() {
                        this.update_rates();
                        this.maybe_timed_send(cx);
                    }
                    let busy = this.active.is_some() || this.opening || this.flash_running;
                    let should_poll_ports = !busy
                        && this.last_port_poll.elapsed() >= Duration::from_millis(1500);
                    if should_poll_ports {
                        this.last_port_poll = Instant::now();
                        let current_ports = this.ports.clone();
                        let bg_this = cx.entity().downgrade();
                        cx.spawn(async move |_, cx| {
                            let scanned = cx
                                .background_executor()
                                .spawn(async move { backend::list_ports() })
                                .await;
                            let changed = scanned.len() != current_ports.len()
                                || scanned.iter().zip(current_ports.iter()).any(|(a, b)| {
                                    a.name != b.name || a.vid_pid != b.vid_pid
                                });
                            if !changed {
                                return;
                            }
                            let added: Vec<&PortInfo> = scanned
                                .iter()
                                .filter(|p| !current_ports.iter().any(|c| c.name == p.name))
                                .collect();
                            let removed: Vec<&PortInfo> = current_ports
                                .iter()
                                .filter(|c| !scanned.iter().any(|p| p.name == c.name))
                                .collect();
                            let notice = if !added.is_empty() {
                                let p = added[0];
                                let detail = p
                                    .chip_hint
                                    .as_deref()
                                    .or(p.product.as_deref())
                                    .unwrap_or(&p.kind);
                                let vp = p
                                    .vid_pid
                                    .as_deref()
                                    .map(|v| format!(" · {v}"))
                                    .unwrap_or_default();
                                if added.len() == 1 {
                                    Some(format!("新接入 {}（{}{}）", p.name, detail, vp))
                                } else {
                                    Some(format!("新接入 {} 个串口设备（{} 等）", added.len(), p.name))
                                }
                            } else if !removed.is_empty() {
                                if removed.len() == 1 {
                                    Some(format!("已拔出 {}", removed[0].name))
                                } else {
                                    Some(format!("已拔出 {} 个串口设备", removed.len()))
                                }
                            } else {
                                None
                            };
                            let _ = bg_this.update(cx, |app, cx| {
                                if app.active.is_none() && !app.opening && !app.flash_running {
                                    app.pending_ports_sync = Some((scanned, notice));
                                    cx.notify();
                                }
                            });
                        })
                        .detach();
                    }
                    if had_events || had_flash_events || busy {
                        cx.notify();
                    }
                    if busy {
                        Duration::from_millis(80)
                    } else {
                        Duration::from_millis(200)
                    }
                });
                match keep_running {
                    Ok(delay) => next_delay = delay,
                    Err(_) => break,
                }
            }
        })
        .detach();
    }

    pub(crate) fn handle_backend_events(&mut self, events: Vec<backend::BackendEvent>) {
        for event in events {
            match event {
                backend::BackendEvent::Opened { info, control } => {
                    if self.pending_session_id == Some(info.session_id) {
                        self.pending_session_id = None;
                        self.pending_cancel = None;
                        self.opening = false;
                        self.timed_send = false;
                        self.last_info = Some(info.clone());
                        self.status =
                            format!("已连接 {} · {}", info.port_label, info.serial_summary);
                        self.error = None;
                        self.received_bytes = 0;
                        self.sent_bytes = 0;
                        self.total_entries = 0;
                        self.rx_rate = 0.0;
                        self.tx_rate = 0.0;
                        self.rx_history.clear();
                        self.tx_history.clear();
                        self.last_sample = Instant::now();
                        self.last_rx_sample = 0;
                        self.last_tx_sample = 0;
                        self.history.clear();
                        self.visible.clear();
                        self.refresh_snapshot();
                        self.active = Some(ActiveSession { info, control });
                    } else {
                        control.stop();
                    }
                }
                backend::BackendEvent::OpenFailed { session_id, error } => {
                    if self.pending_session_id == Some(session_id) {
                        self.pending_session_id = None;
                        self.pending_cancel = None;
                        self.opening = false;
                        self.status = "打开失败".into();
                        self.error = Some(error);
                    }
                }
                backend::BackendEvent::Entries {
                    session_id,
                    entries,
                    total_bytes,
                    total_entries,
                } => {
                    if self
                        .active
                        .as_ref()
                        .is_some_and(|active| active.info.session_id == session_id)
                    {
                        self.received_bytes = total_bytes;
                        self.total_entries = total_entries;
                        self.append_entries(entries);
                    }
                }
                backend::BackendEvent::ReadError { session_id, error } => {
                    if self
                        .active
                        .as_ref()
                        .is_some_and(|active| active.info.session_id == session_id)
                    {
                        self.timed_send = false;
                        self.status = "读取异常".into();
                        self.error = Some(error);
                    }
                }
                backend::BackendEvent::Sent { session_id, bytes } => {
                    if self
                        .active
                        .as_ref()
                        .is_some_and(|active| active.info.session_id == session_id)
                    {
                        self.sent_bytes += bytes;
                        self.status = format!("已发送 {} 字节。", bytes);
                    }
                }
                backend::BackendEvent::SendError { session_id, error } => {
                    if self
                        .active
                        .as_ref()
                        .is_some_and(|active| active.info.session_id == session_id)
                    {
                        self.timed_send = false;
                        self.error = Some(error);
                    }
                }
                backend::BackendEvent::Closed {
                    session_id,
                    total_bytes,
                    total_entries,
                } => {
                    if self
                        .active
                        .as_ref()
                        .is_some_and(|active| active.info.session_id == session_id)
                    {
                        self.active = None;
                        self.timed_send = false;
                        self.received_bytes = total_bytes;
                        self.total_entries = total_entries;
                        self.rx_rate = 0.0;
                        self.tx_rate = 0.0;
                        self.status = format!(
                            "已停止，日志已保存（{} 字节 / {} 行）。",
                            total_bytes, total_entries
                        );
                    }
                }
            }
        }
    }

    pub(crate) fn set_about_card_target(&mut self, idx: usize, target: f32, now: Instant) {
        if (self.about_card_target[idx] - target).abs() < 0.001 {
            return;
        }
        let cur = self.about_card_expand[idx];
        let base_secs = if target > cur {
            ABOUT_CARD_EXPAND_SECS
        } else {
            ABOUT_CARD_COLLAPSE_SECS
        };
        let dist = (target - cur).abs().max(0.35);
        self.about_card_from[idx] = cur;
        self.about_card_target[idx] = target;
        self.about_card_write_from[idx] = self.about_card_write[idx];
        self.about_card_write_target[idx] = target;
        self.about_card_anim_start[idx] = now;
        self.about_card_duration[idx] = base_secs * dist;
    }

    pub(crate) fn ensure_about_anim_loop(&mut self, cx: &mut Context<Self>) {
        if self.about_anim_loop_active {
            return;
        }
        self.about_anim_loop_active = true;
        cx.spawn(async move |this, cx| {
            loop {
                let next_delay = match this.update(cx, |this, cx| {
                    let now = Instant::now();
                    if this.page != Page::About {
                        for i in 0..2 {
                            this.about_card_hovered[i] = false;
                            this.about_card_expand[i] = 0.0;
                            this.about_card_from[i] = 0.0;
                            this.about_card_target[i] = 0.0;
                            this.about_card_write[i] = 0.0;
                            this.about_card_write_from[i] = 0.0;
                            this.about_card_write_target[i] = 0.0;
                        }
                        this.about_anim_loop_active = false;
                        return None;
                    }

                    let intro_active = this
                        .about_intro_started
                        .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(2600));

                    let mut transitioning = false;
                    let mut any_expanded = false;
                    for i in 0..2 {
                        let desired = if intro_active || this.about_card_hovered[i] {
                            1.0
                        } else {
                            0.0
                        };
                        this.set_about_card_target(i, desired, now);

                        let cur = this.about_card_expand[i];
                        let target = this.about_card_target[i];
                        let elapsed = now
                            .saturating_duration_since(this.about_card_anim_start[i])
                            .as_secs_f32();
                        if (target - cur).abs() > 0.0005 {
                            let dur = this.about_card_duration[i].max(0.05);
                            let u = (elapsed / dur).clamp(0.0, 1.0);
                            let next =
                                interpolate_card_expand(this.about_card_from[i], target, u);
                            this.about_card_expand[i] =
                                if (target - next).abs() <= 0.0008 || u >= 1.0 {
                                    target
                                } else {
                                    next
                                };
                            if (target - this.about_card_expand[i]).abs() > 0.0005 {
                                transitioning = true;
                            }
                        }
                        // Independent, unhurried handwriting reveal timeline
                        let w_cur = this.about_card_write[i];
                        let w_target = this.about_card_write_target[i];
                        if (w_target - w_cur).abs() > 0.0005 {
                            let w_from = this.about_card_write_from[i];
                            let (w_delay, w_dur) = if w_target > w_from {
                                (ABOUT_CARD_WRITE_DELAY_SECS, ABOUT_CARD_WRITE_EXPAND_SECS)
                            } else {
                                (0.0, ABOUT_CARD_WRITE_COLLAPSE_SECS)
                            };
                            let u_w = ((elapsed - w_delay) / w_dur.max(0.05)).clamp(0.0, 1.0);
                            let eased_w = ease_in_out_cubic(u_w);
                            let w_next = w_from + (w_target - w_from) * eased_w;
                            this.about_card_write[i] =
                                if (w_target - w_next).abs() <= 0.0008 || u_w >= 1.0 {
                                    w_target
                                } else {
                                    w_next
                                };
                            if (w_target - this.about_card_write[i]).abs() > 0.0005 {
                                transitioning = true;
                            }
                        }
                        if this.about_card_expand[i] > 0.002 {
                            any_expanded = true;
                        }
                    }

                    let aurora_live = this.card_assets.is_some() && any_expanded;
                    if transitioning || aurora_live || intro_active {
                        cx.notify();
                    }

                    if transitioning {
                        Some(Duration::from_millis(16))
                    } else if aurora_live || intro_active {
                        Some(Duration::from_millis(66))
                    } else {
                        this.about_anim_loop_active = false;
                        None
                    }
                }) {
                    Ok(delay) => delay,
                    Err(_) => break,
                };
                let Some(delay) = next_delay else {
                    break;
                };
                Timer::after(delay).await;
            }
        })
        .detach();
    }

    pub(crate) fn ensure_about_card_assets(&mut self, dark: bool, cx: &mut Context<Self>) {
        if self.card_assets.as_ref().is_some_and(|a| a.dark == dark)
            || self.card_assets_requested_dark == Some(dark)
        {
            return;
        }
        self.card_assets_requested_dark = Some(dark);
        let svg_renderer = cx.svg_renderer();
        cx.spawn(async move |this, cx| {
            let rendered = cx
                .background_executor()
                .spawn(async move {
                    let render_overlay = |raw: &[u8]| -> Option<Arc<RenderImage>> {
                        let stripped = strip_svg_aurora_layer(raw)?;
                        svg_renderer.render_single_frame(&stripped, 0.5).ok()
                    };
                    let build_blob = |color: &str,
                                      stops: [(&str, &str); 4],
                                      cx: f32,
                                      cy: f32,
                                      r: f32,
                                      dx: f32,
                                      dx_period: f32,
                                      dy: f32,
                                      dy_period: f32,
                                      scale_delta: f32,
                                      scale_period: f32|
                     -> Option<AuroraBlob> {
                        let bytes = make_aurora_blob_svg(color, stops);
                        let image = svg_renderer.render_single_frame(&bytes, 0.25).ok()?;
                        Some(AuroraBlob {
                            image,
                            cx,
                            cy,
                            r,
                            dx,
                            dx_period,
                            dy,
                            dy_period,
                            scale_delta,
                            scale_period,
                        })
                    };
                    let render_wave = |color: &str, opacity: &str, sw: &str, by: f32, amp: f32, ph: f32| {
                        let bytes = make_scrolling_wave_svg(color, opacity, sw, by, amp, ph);
                        svg_renderer.render_single_frame(&bytes, 0.5).ok()
                    };
                    let (ll_overlay, nk_overlay, ll_blobs, nk_blobs, nk_waves) = if dark {
                        (
                            render_overlay(LIULIU_CARD_DARK_SVG)?,
                            render_overlay(KOALA_CARD_DARK_SVG)?,
                            vec![
                                build_blob("#5d8ed6", [("0", "0.84"), (".35", "0.60"), (".7", "0.22"), ("1", "0")], 130., 100., 175., 240., 5.2, -52., 4.0, 0.24, 6.2)?,
                                build_blob("#da6b9a", [("0", "0.72"), (".35", "0.52"), (".7", "0.18"), ("1", "0")], 420., 22., 180., -260., 5.8, 74., 4.6, 0.20, 6.8)?,
                                build_blob("#45cad1", [("0", "0.78"), (".35", "0.56"), (".7", "0.20"), ("1", "0")], 630., 168., 180., -260., 5.5, -72., 4.8, 0.24, 6.0)?,
                                build_blob("#d98766", [("0", "0.62"), (".35", "0.45"), (".7", "0.16"), ("1", "0")], 300., 200., 155., 230., 6.1, -92., 5.0, 0.20, 7.2)?,
                                build_blob("#5d8ed6", [("0", "0.52"), (".35", "0.36"), (".7", "0.13"), ("1", "0")], 560., 56., 140., -210., 4.9, 60., 4.2, 0.28, 5.6)?,
                            ],
                            vec![
                                build_blob("#3b82f6", [("0", "0.78"), (".38", "0.54"), (".72", "0.19"), ("1", "0")], 140., 110., 185., 260., 5.2, -46., 4.2, 0.22, 6.0)?,
                                build_blob("#7c3aed", [("0", "0.68"), (".38", "0.46"), (".72", "0.16"), ("1", "0")], 580., 68., 195., -250., 5.8, 56., 4.7, 0.20, 6.6)?,
                                build_blob("#14b8a6", [("0", "0.60"), (".38", "0.42"), (".72", "0.15"), ("1", "0")], 380., 176., 170., 220., 6.1, -68., 5.0, 0.22, 6.2)?,
                                build_blob("#38bdf8", [("0", "0.56"), (".38", "0.38"), (".72", "0.13"), ("1", "0")], 520., 20., 155., -220., 4.8, 62., 4.4, 0.24, 5.5)?,
                            ],
                            [
                                render_wave("#60a5fa", "0.42", "2.2", 156., 14., 0.0)?,
                                render_wave("#a78bfa", "0.30", "1.6", 168., 10., 1.8)?,
                            ],
                        )
                    } else {
                        (
                            render_overlay(LIULIU_CARD_LIGHT_SVG)?,
                            render_overlay(KOALA_CARD_LIGHT_SVG)?,
                            vec![
                                build_blob("#86b0df", [("0", "0.70"), (".35", "0.50"), (".7", "0.18"), ("1", "0")], 130., 100., 175., 240., 5.2, -52., 4.0, 0.24, 6.2)?,
                                build_blob("#e091ae", [("0", "0.58"), (".35", "0.42"), (".7", "0.15"), ("1", "0")], 420., 22., 180., -260., 5.8, 74., 4.6, 0.20, 6.8)?,
                                build_blob("#7ad5d5", [("0", "0.62"), (".35", "0.45"), (".7", "0.16"), ("1", "0")], 630., 168., 180., -260., 5.5, -72., 4.8, 0.24, 6.0)?,
                                build_blob("#e6a67f", [("0", "0.52"), (".35", "0.38"), (".7", "0.14"), ("1", "0")], 300., 200., 155., 230., 6.1, -92., 5.0, 0.20, 7.2)?,
                                build_blob("#86b0df", [("0", "0.46"), (".35", "0.33"), (".7", "0.12"), ("1", "0")], 560., 56., 140., -210., 4.9, 60., 4.2, 0.28, 5.6)?,
                            ],
                            vec![
                                build_blob("#4f8ef7", [("0", "0.66"), (".38", "0.46"), (".72", "0.16"), ("1", "0")], 140., 110., 185., 260., 5.2, -46., 4.2, 0.22, 6.0)?,
                                build_blob("#8b5cf6", [("0", "0.54"), (".38", "0.38"), (".72", "0.14"), ("1", "0")], 580., 68., 195., -250., 5.8, 56., 4.7, 0.20, 6.6)?,
                                build_blob("#2dd4bf", [("0", "0.52"), (".38", "0.36"), (".72", "0.13"), ("1", "0")], 380., 176., 170., 220., 6.1, -68., 5.0, 0.22, 6.2)?,
                                build_blob("#38bdf8", [("0", "0.48"), (".38", "0.34"), (".72", "0.12"), ("1", "0")], 520., 20., 155., -220., 4.8, 62., 4.4, 0.24, 5.5)?,
                            ],
                            [
                                render_wave("#0067c0", "0.30", "2.2", 156., 14., 0.0)?,
                                render_wave("#6366f1", "0.22", "1.6", 168., 10., 1.8)?,
                            ],
                        )
                    };
                    Some(AuthorCardAssets {
                        dark,
                        ll_overlay,
                        nk_overlay,
                        ll_blobs,
                        nk_blobs,
                        nk_waves,
                    })
                })
                .await;
            if let Some(assets) = rendered {
                let _ = this.update(cx, |this, cx| {
                    if this.page == Page::About && this.settings.dark_theme == dark {
                        this.card_assets = Some(assets);
                        this.ensure_about_anim_loop(cx);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(crate) fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            if page == Page::Settings && self.page != Page::Settings {
                self.previous_page = self.page;
            }
            if page != Page::Settings {
                self.confirm_reset_settings = false;
            }
            self.page = page;
            self.page_epoch = self.page_epoch.wrapping_add(1);
            self.error = None;
            if page == Page::About {
                if self.settings.reduced_motion {
                    self.about_intro_started = Some(Instant::now());
                    self.about_card_hovered = [false; 2];
                    self.about_card_expand = [0.0, 0.0];
                    self.about_card_from = [0.0, 0.0];
                    self.about_card_target = [0.0, 0.0];
                    self.about_card_write = [0.0, 0.0];
                    self.about_card_write_from = [0.0, 0.0];
                    self.about_card_write_target = [0.0, 0.0];
                    self.card_assets = None;
                    self.card_assets_requested_dark = None;
                } else {
                    let now = Instant::now();
                    if self.about_intro_started.is_none() {
                        self.about_intro_started = Some(now);
                        self.about_card_expand = [1.0, 1.0];
                        self.about_card_from = [1.0, 1.0];
                        self.about_card_target = [1.0, 1.0];
                        self.about_card_write = [1.0, 1.0];
                        self.about_card_write_from = [1.0, 1.0];
                        self.about_card_write_target = [1.0, 1.0];
                    }
                    self.ensure_about_card_assets(self.settings.dark_theme, cx);
                    self.ensure_about_anim_loop(cx);
                }
            } else {
                self.about_card_hovered = [false; 2];
                for i in 0..2 {
                    self.about_card_expand[i] = 0.0;
                    self.about_card_from[i] = 0.0;
                    self.about_card_target[i] = 0.0;
                    self.about_card_write[i] = 0.0;
                    self.about_card_write_from[i] = 0.0;
                    self.about_card_write_target[i] = 0.0;
                }
                // Release cached SVG/aurora textures when leaving About page.
                self.card_assets = None;
                self.card_assets_requested_dark = None;
            }
            cx.notify();
        }
    }

    pub(crate) fn append_flash_log(&mut self, line: String) {
        self.flash_log.push_back(line);
        while self.flash_log.len() > 1000 {
            self.flash_log.pop_front();
        }
        self.flash_log_snapshot = Arc::new(self.flash_log.iter().cloned().collect());
        self.flash_log_scroll.scroll_to_bottom();
    }

    pub(crate) fn push_flash_log(&mut self, message: impl AsRef<str>) {
        let line = format!("[{}] {}", Local::now().format("%H:%M:%S"), message.as_ref());
        self.append_flash_log(line);
    }

    pub(crate) fn handle_flash_events(&mut self, events: Vec<FlashEvent>) {
        for event in events {
            match event {
                FlashEvent::Log(line) => self.append_flash_log(line),
                FlashEvent::Progress {
                    percent,
                    sent_packets,
                    total_packets,
                    bytes_done,
                    bytes_total,
                } => {
                    let now = Instant::now();
                    if bytes_done > 0 && self.flash_transfer_started_at.is_none() {
                        self.flash_transfer_started_at = Some(now);
                    }
                    self.flash_progress = percent;
                    self.flash_sent_packets = sent_packets;
                    self.flash_total_packets = total_packets;
                    self.flash_bytes_done = bytes_done;
                    self.flash_bytes_total = bytes_total;
                    if let Some(t0) = self.flash_started_at {
                        self.flash_elapsed_secs = now.saturating_duration_since(t0).as_secs_f32();
                    }
                    if let Some(start) = self.flash_transfer_started_at {
                        let elapsed = now.saturating_duration_since(start).as_secs_f64();
                        if elapsed >= 0.05 && bytes_done > 0 {
                            let speed = bytes_done as f64 / elapsed;
                            self.flash_speed_bps = speed;
                            self.flash_eta_secs = if bytes_total > bytes_done && speed > 1.0 {
                                Some(((bytes_total - bytes_done) as f64 / speed) as f32)
                            } else {
                                None
                            };
                        }
                    }
                    self.flash_status = if percent >= 100.0 {
                        "数据发送完成，等待 BootLoader 确认…".into()
                    } else {
                        format!("正在传输：{}/{}", sent_packets, total_packets)
                    };
                }
                FlashEvent::OptionBytesRead {
                    family,
                    model,
                    pid,
                    rdp,
                    bytes,
                } => {
                    if family == "STM32F1" {
                        let compact = compress_f1_option_bytes_to_hex(&bytes);
                        self.settings.isp_f1_option_hex = compact.clone();
                        self.settings.save();
                        self.pending_f1_option_sync = Some(compact);
                    }
                    self.last_option_family = family;
                    self.last_option_model = model;
                    self.last_option_pid = Some(pid);
                    self.last_option_rdp = Some(rdp);
                    self.last_option_bytes = bytes;
                }
                FlashEvent::Finished { success, message } => {
                    if let Some(t0) = self.flash_started_at {
                        self.flash_elapsed_secs = t0.elapsed().as_secs_f32();
                    }
                    self.flash_running = false;
                    self.flash_cancel = None;
                    self.flash_eta_secs = None;
                    self.flash_status = message.clone();
                    if success {
                        self.flash_progress = 100.0;
                        self.error = None;
                    } else {
                        self.error = Some(message.clone());
                    }
                    if !self.active_flash_target.is_empty() {
                        let detail = if self.active_flash_detail.is_empty() {
                            message.clone()
                        } else {
                            format!("{} | {}", self.active_flash_detail, message)
                        };
                        append_program_log(success, &self.active_flash_target, &detail);
                        self.program_logs = read_program_log_lines(200);
                        self.active_flash_target.clear();
                        self.active_flash_detail.clear();
                    }
                    self.push_flash_log(message);
                }
            }
        }
    }

    pub(crate) fn choose_firmware(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.flash_running {
            return;
        }
        let current = std::path::Path::new(&self.settings.firmware_path);
        let start_dir = current
            .parent()
            .filter(|path| path.is_dir())
            .map(|path| path.to_path_buf())
            .unwrap_or_else(|| std::path::PathBuf::from(&self.settings.export_dir));
        let is_stm_isp = self.settings.wired_protocol == 1;
        cx.spawn(async move |this, cx| {
            let dialog = rfd::AsyncFileDialog::new()
                .set_title("选择 STM32 固件")
                .set_directory(start_dir);
            let dialog = if is_stm_isp {
                dialog.add_filter("STM32 Firmware", &["hex", "bin", "s19", "srec"])
            } else {
                dialog.add_filter("STM32 BIN", &["bin"])
            };
            let Some(handle) = dialog.pick_file().await else {
                return;
            };
            let path = handle.path().to_path_buf();
            let _ = this.update(cx, |this, cx| {
                if this.flash_running {
                    return;
                }
                this.settings.firmware_path = path.to_string_lossy().to_string();
                this.settings.firmware_name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| "firmware".into());
                this.settings.save();
                this.flash_status = format!("已选择 {}。", this.settings.firmware_name);
                this.error = None;
                this.push_flash_log(format!("已选择固件：{}", this.settings.firmware_path));
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn validate_firmware(&self, require_bin: bool) -> Result<(String, String), String> {
        let path = self.settings.firmware_path.trim();
        validate_firmware_path(path, &self.settings.firmware_name, require_bin)
    }

    pub(crate) fn import_flymcu_ini(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.flash_running {
            return;
        }
        let start_dir = std::path::Path::new(&self.settings.export_dir).to_path_buf();
        cx.spawn(async move |this, cx| {
            let Some(handle) = rfd::AsyncFileDialog::new()
                .set_title("导入 FlyMcu 配置文件（FlyMcu2188Config.ini）")
                .set_directory(start_dir)
                .add_filter("FlyMcu INI", &["ini"])
                .pick_file()
                .await
            else {
                return;
            };
            let path = handle.path().to_path_buf();
            let Ok(bytes) = std::fs::read(&path) else {
                let _ = this.update(cx, |this, cx| {
                    this.fail_flash_start(format!("无法读取配置文件：{}", path.display()), cx);
                });
                return;
            };
            let text = match std::str::from_utf8(&bytes) {
                Ok(value) => value.to_string(),
                Err(_) => encoding_rs::GBK.decode(&bytes).0.to_string(),
            };
            let patch = parse_flymcu_ini(&text);
            let _ = this.update(cx, |this, cx| {
                let mut applied = Vec::new();
                if let Some(mode) = patch.reset_isp_mode {
                    this.settings.isp_reset_isp_mode = mode;
                    this.pending_reset_mode_sync = Some(mode);
                    applied.push(format!("DTR/RTS={}", ResetIspMode::from_index(mode).label()));
                }
                if let Some(verify) = patch.verify {
                    this.settings.isp_verify = verify;
                    applied.push(format!("校验={verify}"));
                }
                if let Some(run_after) = patch.run_after {
                    this.settings.isp_run_after = run_after;
                    applied.push(format!("编程后执行={run_after}"));
                }
                if let Some(write_opt) = patch.write_default_options {
                    this.settings.isp_write_default_options = write_opt;
                    applied.push(format!("写默认选项字节={write_opt}"));
                }
                if let Some(reload) = patch.reload_before_flash {
                    this.settings.isp_reload_before_flash = reload;
                    applied.push(format!("编程前重载={reload}"));
                }
                if let Some(fw) = patch.firmware_path {
                    let name = std::path::Path::new(&fw)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "firmware".into());
                    this.settings.firmware_path = fw.clone();
                    this.settings.firmware_name = name;
                    applied.push(format!("固件={}", this.settings.firmware_name));
                }
                if let Some(f1_opt) = patch.f1_option_hex {
                    if let Ok(raw8) = parse_f1_option_hex(&f1_opt) {
                        let compact: String = raw8.iter().map(|b| format!("{:02X}", b)).collect();
                        this.settings.isp_f1_option_hex = compact.clone();
                        this.pending_f1_option_sync = Some(compact.clone());
                        applied.push(format!("F1选项字节={compact}"));
                    }
                }
                if let Some(f4_opt) = patch.f4_option_hex {
                    this.settings.isp_f4_option_hex = f4_opt.clone();
                    applied.push(format!("F4选项字节参考={f4_opt}"));
                }
                this.settings.save();
                if applied.is_empty() {
                    this.push_flash_log(format!("已读取 {}，但未发现可识别的 FlyMcu 参数。", path.display()));
                } else {
                    let summary = format!("已导入 FlyMcu 配置（{}）：{}", path.display(), applied.join("；"));
                    this.flash_status = "已导入 FlyMcu 配置文件。".into();
                    this.error = None;
                    this.push_flash_log(summary);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn reload_program_logs(&mut self, cx: &mut Context<Self>) {
        self.program_logs = read_program_log_lines(200);
        cx.notify();
    }

    pub(crate) fn open_program_log_folder(&mut self, cx: &mut Context<Self>) {
        let log_path = program_log_path();
        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        #[cfg(target_os = "windows")]
        {
            let mut cmd = std::process::Command::new("explorer.exe");
            if log_path.exists() {
                cmd.arg(format!("/select,{}", log_path.display()));
            } else {
                cmd.arg(log_path.parent().unwrap_or(std::path::Path::new(".")));
            }
            let _ = cmd.spawn();
        }
        self.flash_status = format!("烧录历史文件：{}", log_path.display());
        cx.notify();
    }

    pub(crate) fn request_danger_action(&mut self, action: PendingDangerAction, cx: &mut Context<Self>) {
        if self.flash_running {
            return;
        }
        if !self.settings.confirm_danger_actions {
            self.pending_danger = Some(action);
            self.confirm_danger_action(cx);
            return;
        }
        self.pending_danger = Some(action);
        cx.notify();
    }

    pub(crate) fn cancel_danger_action(&mut self, cx: &mut Context<Self>) {
        self.pending_danger = None;
        cx.notify();
    }

    pub(crate) fn confirm_danger_action(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.pending_danger.take() else {
            return;
        };
        match action {
            PendingDangerAction::EraseChip => self.start_stm_isp_erase(cx),
            PendingDangerAction::UnprotectChip => self.start_stm_isp_unprotect(cx),
            PendingDangerAction::WriteUnprotect => self.start_stm_isp_write_unprotect(cx),
            PendingDangerAction::ReadoutProtect => self.start_stm_isp_readout_protect(cx),
            PendingDangerAction::WriteF1Options(raw8) => {
                self.begin_isp(
                    IspOperation::WriteOptionBytesF1 {
                        options: F1OptionConfig { raw8 },
                    },
                    format!("正在写入 STM32F1 选项字节（RDP=0x{:02X}）…", raw8[0]),
                    cx,
                );
            }
        }
    }

    pub(crate) fn begin_flash(
        &mut self,
        request: FlashRequest,
        status: impl AsRef<str>,
        cx: &mut Context<Self>,
    ) {
        self.flash_running = true;
        self.flash_progress = 0.0;
        self.flash_sent_packets = 0;
        self.flash_total_packets = 0;
        self.flash_bytes_done = 0;
        self.flash_bytes_total = 0;
        self.flash_started_at = Some(Instant::now());
        self.flash_transfer_started_at = None;
        self.flash_elapsed_secs = 0.0;
        self.flash_speed_bps = 0.0;
        self.flash_eta_secs = None;
        self.flash_status = status.as_ref().to_string();
        self.flash_log.clear();
        self.flash_log_snapshot = Arc::new(Vec::new());
        self.error = None;
        self.push_flash_log(status.as_ref());
        self.active_flash_target = match &request.transport {
            FlashTransport::Serial { port_name, baud } => format!("IAP {port_name}@{baud}"),
            FlashTransport::Tcp { host, port } => format!("WIFI {host}:{port}"),
        };
        self.active_flash_detail = request.firmware_path.clone();
        self.flash_cancel = Some(flash::spawn_flash(request, self.flash_tx.clone()));
        cx.notify();
    }

    pub(crate) fn begin_isp(
        &mut self,
        operation: IspOperation,
        status: impl AsRef<str>,
        cx: &mut Context<Self>,
    ) {
        if self.flash_running {
            return;
        }
        let port_name = self.settings.wired_port_name.trim().to_string();
        if port_name.is_empty() || !self.ports.iter().any(|port| port.name == port_name) {
            self.fail_flash_start("请选择有效的 STM32 烧录串口，必要时先点击“刷新”。", cx);
            return;
        }
        let is_program = matches!(operation, IspOperation::Program { .. });
        let request = IspRequest {
            port_name,
            baud: self.settings.isp_baud,
            reset_isp_mode: ResetIspMode::from_index(self.settings.isp_reset_isp_mode),
            operation,
        };
        self.flash_running = true;
        self.flash_progress = 0.0;
        self.flash_sent_packets = 0;
        self.flash_total_packets = 0;
        self.flash_bytes_done = 0;
        self.flash_bytes_total = 0;
        self.flash_started_at = Some(Instant::now());
        self.flash_transfer_started_at = None;
        self.flash_elapsed_secs = 0.0;
        self.flash_speed_bps = 0.0;
        self.flash_eta_secs = None;
        self.flash_status = status.as_ref().to_string();
        self.flash_log.clear();
        self.flash_log_snapshot = Arc::new(Vec::new());
        self.error = None;
        self.push_flash_log(status.as_ref());
        if is_program {
            self.active_flash_target = format!("STM32ISP {}@{}", request.port_name, request.baud);
            self.active_flash_detail = self.settings.firmware_path.clone();
        } else {
            self.active_flash_target.clear();
            self.active_flash_detail.clear();
        }
        self.flash_cancel = Some(stm_isp::spawn_isp(request, self.flash_tx.clone()));
        cx.notify();
    }

    pub(crate) fn fail_flash_start(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        let message = message.into();
        self.flash_status = message.clone();
        self.error = Some(message.clone());
        self.push_flash_log(format!("无法开始：{}", message));
        cx.notify();
    }

    pub(crate) fn start_wired_flash(&mut self, cx: &mut Context<Self>) {
        if self.flash_running {
            return;
        }
        if self.settings.wired_protocol == 1 {
            self.start_stm_isp_program(cx);
        } else {
            self.start_wheeltec_wired_flash(cx);
        }
    }

    pub(crate) fn start_stm_isp_program(&mut self, cx: &mut Context<Self>) {
        let (firmware_path, _) = match self.validate_firmware(false) {
            Ok(firmware) => firmware,
            Err(error) => {
                self.fail_flash_start(error, cx);
                return;
            }
        };
        let f1_options = parse_f1_option_hex(&self.settings.isp_f1_option_hex).ok();
        let operation = IspOperation::Program {
            firmware_path,
            verify: self.settings.isp_verify,
            run_after: self.settings.isp_run_after,
            write_default_options_f1: self.settings.isp_write_default_options,
            f1_options,
            reload_note: self.settings.isp_reload_before_flash,
        };
        self.begin_isp(
            operation,
            format!(
                "准备 STM32 ISP：{}（{} baud，{}）",
                self.settings.firmware_name,
                self.settings.isp_baud,
                ResetIspMode::from_index(self.settings.isp_reset_isp_mode).label()
            ),
            cx,
        );
    }

    pub(crate) fn start_stm_isp_chip_info(&mut self, cx: &mut Context<Self>) {
        self.begin_isp(IspOperation::ChipInfo, "正在读取 STM32 器件信息…", cx);
    }

    pub(crate) fn start_stm_isp_run_app(&mut self, cx: &mut Context<Self>) {
        self.begin_isp(IspOperation::RunApp, "正在发送 GO 0x08000000 运行用户程序…", cx);
    }

    pub(crate) fn start_stm_isp_read_options(&mut self, cx: &mut Context<Self>) {
        self.begin_isp(IspOperation::ReadOptionBytes, "正在读取 STM32 选项字节…", cx);
    }

    pub(crate) fn start_stm_isp_write_f1_options(&mut self, cx: &mut Context<Self>) {
        let raw_text = self.isp_f1_option_input.read(cx).value().to_string();
        match parse_f1_option_hex(&raw_text) {
            Ok(raw8) => {
                self.settings.isp_f1_option_hex =
                    raw8.iter().map(|b| format!("{:02X}", b)).collect();
                self.settings.save();
                self.request_danger_action(PendingDangerAction::WriteF1Options(raw8), cx);
            }
            Err(error) => self.fail_flash_start(error, cx),
        }
    }

    pub(crate) fn start_stm_isp_erase(&mut self, cx: &mut Context<Self>) {
        self.begin_isp(IspOperation::EraseChip, "正在执行 STM32 全片擦除…", cx);
    }

    pub(crate) fn start_stm_isp_unprotect(&mut self, cx: &mut Context<Self>) {
        self.begin_isp(
            IspOperation::UnprotectChip,
            "正在解除 STM32 读保护（0x92），芯片会先全片擦除…",
            cx,
        );
    }

    pub(crate) fn start_stm_isp_write_unprotect(&mut self, cx: &mut Context<Self>) {
        self.begin_isp(
            IspOperation::WriteUnprotect,
            "正在解除 STM32 写保护（0x73）…",
            cx,
        );
    }

    pub(crate) fn start_stm_isp_readout_protect(&mut self, cx: &mut Context<Self>) {
        self.begin_isp(
            IspOperation::ReadoutProtect,
            "正在启用 STM32 读保护（0x82）…",
            cx,
        );
    }

    pub(crate) fn start_stm_isp_read_flash(&mut self, cx: &mut Context<Self>) {
        if self.flash_running {
            return;
        }
        let default_name = format!("STM32_Read_{}.bin", Local::now().format("%Y%m%d_%H%M%S"));
        let directory = std::path::PathBuf::from(&self.settings.export_dir);
        cx.spawn(async move |this, cx| {
            let Some(handle) = rfd::AsyncFileDialog::new()
                .set_title("保存读出的 STM32 FLASH")
                .set_directory(directory)
                .set_file_name(&default_name)
                .add_filter("BIN", &["bin"])
                .save_file()
                .await
            else {
                return;
            };
            let mut path = handle.path().to_path_buf();
            if path.extension().is_none() {
                path.set_extension("bin");
            }
            let output_path = path.to_string_lossy().to_string();
            let _ = this.update(cx, |this, cx| {
                if this.flash_running {
                    return;
                }
                this.begin_isp(
                    IspOperation::ReadFlash { output_path },
                    format!("准备读出 FLASH 到 {}…", path.display()),
                    cx,
                );
            });
        })
        .detach();
    }

    pub(crate) fn start_wheeltec_wired_flash(&mut self, cx: &mut Context<Self>) {
        if self.flash_running {
            return;
        }
        let (firmware_path, firmware_name) = match self.validate_firmware(true) {
            Ok(firmware) => firmware,
            Err(error) => {
                self.fail_flash_start(error, cx);
                return;
            }
        };
        let port_name = self.settings.wired_port_name.trim().to_string();
        if port_name.is_empty() || !self.ports.iter().any(|port| port.name == port_name) {
            self.fail_flash_start("请选择有效的有线烧录串口，必要时先点击“刷新”。", cx);
            return;
        }
        let request = FlashRequest {
            transport: FlashTransport::Serial {
                port_name: port_name.clone(),
                baud: self.settings.wired_baud,
            },
            firmware_path,
            firmware_name,
            packet_size: packet_size_from_setting(self.settings.flash_packet_size),
            send_reset: true,
            reset_timeout_secs: 20,
        };
        self.begin_flash(
            request,
            format!(
                "正在连接有线烧录串口 {}（{} baud）…",
                port_name, self.settings.wired_baud
            ),
            cx,
        );
    }

    pub(crate) fn start_wireless_flash(&mut self, cx: &mut Context<Self>) {
        if self.flash_running {
            return;
        }
        let (firmware_path, firmware_name) = match self.validate_firmware(true) {
            Ok(firmware) => firmware,
            Err(error) => {
                self.fail_flash_start(error, cx);
                return;
            }
        };
        if self.settings.wireless_mode == 0 {
            let port_name = self.settings.wireless_port_name.trim().to_string();
            if port_name.is_empty() || !self.ports.iter().any(|port| port.name == port_name) {
                self.fail_flash_start("请选择已配对蓝牙 SPP 对应的传出 COM 口。", cx);
                return;
            }
            let request = FlashRequest {
                transport: FlashTransport::Serial {
                    port_name: port_name.clone(),
                    baud: self.settings.wireless_baud,
                },
                firmware_path,
                firmware_name,
                packet_size: packet_size_from_setting(self.settings.flash_packet_size),
                send_reset: true,
                reset_timeout_secs: 5,
            };
            self.begin_flash(
                request,
                format!(
                    "正在连接经典蓝牙 SPP 串口 {}（{} baud）…",
                    port_name, self.settings.wireless_baud
                ),
                cx,
            );
        } else {
            let host = self.wifi_host_input.read(cx).value().trim().to_string();
            let port_text = self.wifi_port_input.read(cx).value().trim().to_string();
            let Ok(port) = port_text.parse::<u16>() else {
                self.fail_flash_start("TCP 端口必须是 1–65535 之间的整数。", cx);
                return;
            };
            if port == 0 {
                self.fail_flash_start("TCP 端口必须是 1–65535 之间的整数。", cx);
                return;
            }
            if host.is_empty() {
                self.fail_flash_start("请输入无线模块的 IP 地址或主机名。", cx);
                return;
            }
            self.settings.wifi_host = host.clone();
            self.settings.wifi_port = port;
            self.settings.save();
            let request = FlashRequest {
                transport: FlashTransport::Tcp {
                    host: host.clone(),
                    port,
                },
                firmware_path,
                firmware_name,
                packet_size: packet_size_from_setting(self.settings.flash_packet_size),
                send_reset: false,
                reset_timeout_secs: 1,
            };
            self.begin_flash(
                request,
                format!("正在连接 Wi-Fi 烧录通道 {}:{}…", host, port),
                cx,
            );
        }
    }

    pub(crate) fn stop_flash(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.flash_cancel {
            cancel.store(true, Ordering::Relaxed);
            self.flash_status = "正在停止烧录，等待传输线程退出…".into();
            self.push_flash_log("已请求停止烧录。");
            cx.notify();
        }
    }

    pub(crate) fn update_rates(&mut self) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_sample).as_secs_f64();
        if elapsed < 0.15 {
            return;
        }
        let rx_delta = self.received_bytes.saturating_sub(self.last_rx_sample);
        let tx_delta = self.sent_bytes.saturating_sub(self.last_tx_sample);
        self.rx_rate = rx_delta as f64 / elapsed;
        self.tx_rate = tx_delta as f64 / elapsed;
        push_history(&mut self.rx_history, self.rx_rate);
        push_history(&mut self.tx_history, self.tx_rate);
        self.last_rx_sample = self.received_bytes;
        self.last_tx_sample = self.sent_bytes;
        self.last_sample = now;
    }

    pub(crate) fn maybe_timed_send(&mut self, cx: &mut Context<Self>) {
        if !self.timed_send {
            return;
        }
        if self.active.is_none() {
            self.timed_send = false;
            return;
        }
        let interval = Duration::from_millis(self.settings.send_interval_ms.max(10));
        if self.last_timed_send.elapsed() >= interval {
            self.last_timed_send = Instant::now();
            self.send_current(true, cx);
        }
    }

    pub(crate) fn append_entries(&mut self, entries: Vec<DisplayEntry>) {
        for entry in entries {
            let is_visible = self
                .compiled_filter
                .as_ref()
                .is_none_or(|filter| filter.matches(&entry.message));
            if is_visible {
                self.visible.push_back(entry.clone());
            }
            self.history.push_back(entry);
            while self.history.len() > self.settings.log_buffer_limit
                && let Some(old) = self.history.pop_front()
            {
                let was_visible = self
                    .compiled_filter
                    .as_ref()
                    .is_none_or(|filter| filter.matches(&old.message));
                if was_visible {
                    self.visible.pop_front();
                }
            }
        }
        self.refresh_snapshot();
        if self.auto_scroll && !self.visible.is_empty() {
            self.log_scroll.scroll_to_bottom();
        }
    }

    pub(crate) fn refresh_snapshot(&mut self) {
        self.visible_snapshot = Arc::new(self.visible.iter().cloned().collect());
    }

    pub(crate) fn recompile_filter(&mut self) {
        match CompiledFilter::compile(
            self.settings.filter_mode,
            &self.settings.filter_pattern,
            self.filter_case_sensitive,
        ) {
            Ok(filter) => {
                self.compiled_filter = filter;
                self.filter_error = None;
            }
            Err(error) => {
                self.filter_error = Some(error);
            }
        }
        self.rebuild_visible();
    }

    pub(crate) fn rebuild_visible(&mut self) {
        self.visible = self
            .history
            .iter()
            .filter(|entry| {
                self.compiled_filter
                    .as_ref()
                    .is_none_or(|filter| filter.matches(&entry.message))
            })
            .cloned()
            .collect();
        self.refresh_snapshot();
        if self.auto_scroll && !self.visible.is_empty() {
            self.log_scroll.scroll_to_bottom();
        }
    }

    pub(crate) fn toggle_connection(&mut self, cx: &mut Context<Self>) {
        if self.active.is_some() || self.opening {
            self.disconnect();
            cx.notify();
            return;
        }
        if self.ports.is_empty() || self.settings.port_name.trim().is_empty() {
            self.error =
                Some("没有可用串口。请连接设备后点击“刷新”，经典蓝牙 SPP 请先配对。".into());
            cx.notify();
            return;
        }

        let port_label = self
            .ports
            .iter()
            .find(|port| port.name == self.settings.port_name)
            .map(|port| port.label.clone())
            .unwrap_or_else(|| self.settings.port_name.clone());
        let session_id = self.next_session_id;
        self.next_session_id = self.next_session_id.wrapping_add(1);
        let request = SessionRequest {
            session_id,
            port_name: self.settings.port_name.clone(),
            port_label: port_label.clone(),
            baud: self.settings.baud,
            data_bits: self.settings.data_bits,
            parity: self.settings.parity,
            stop_bits: self.settings.stop_bits,
            flow: self.settings.flow,
            encoding: self.settings.encoding,
            mode: self.settings.display_mode,
            idle_ms: self.settings.idle_ms,
            save_raw: self.save_raw,
            export_dir: self.settings.export_dir.clone(),
        };
        let cancel = backend::open_session_async(request, self.events_tx.clone());
        self.opening = true;
        self.pending_session_id = Some(session_id);
        self.pending_cancel = Some(cancel);
        self.error = None;
        self.status = format!("正在打开 {}（蓝牙连接可能需要几秒）…", port_label);
        cx.notify();
    }

    pub(crate) fn disconnect(&mut self) {
        if let Some(cancel) = self.pending_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.pending_session_id = None;
        self.opening = false;
        if let Some(active) = self.active.take() {
            active.control.stop();
        }
        self.timed_send = false;
        self.rx_rate = 0.0;
        self.tx_rate = 0.0;
        self.status = "串口已关闭，日志已保存。".into();
    }

    pub(crate) fn apply_ports_update(
        &mut self,
        ports: Vec<PortInfo>,
        status_override: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ports = ports;
        let mut labels: Vec<String> = self.ports.iter().map(|port| port.label.clone()).collect();
        if labels.is_empty() {
            labels.push("未发现串口（点击刷新）".into());
        }
        let selected = self
            .ports
            .iter()
            .position(|port| port.name == self.settings.port_name)
            .unwrap_or(0);
        let wired_selected = self
            .ports
            .iter()
            .position(|port| port.name == self.settings.wired_port_name)
            .unwrap_or(0);
        let wireless_selected = self
            .ports
            .iter()
            .position(|port| port.name == self.settings.wireless_port_name)
            .unwrap_or(0);
        self.port_select.update(cx, |state, cx| {
            state.set_items(SearchableVec::new(labels.clone()), window, cx);
            state.set_selected_index(Some(IndexPath::new(selected)), window, cx);
        });
        self.wired_port_select.update(cx, |state, cx| {
            state.set_items(SearchableVec::new(labels.clone()), window, cx);
            state.set_selected_index(Some(IndexPath::new(wired_selected)), window, cx);
        });
        self.wireless_port_select.update(cx, |state, cx| {
            state.set_items(SearchableVec::new(labels), window, cx);
            state.set_selected_index(Some(IndexPath::new(wireless_selected)), window, cx);
        });
        if let Some(port) = self.ports.get(selected) {
            self.settings.port_name = port.name.clone();
            self.status = status_override.unwrap_or_else(|| format!("已刷新串口：{}", port.label));
        } else {
            self.settings.port_name.clear();
            self.status = status_override
                .unwrap_or_else(|| "未发现串口。蓝牙 SPP 请先配对，USB-TTL 请确认驱动已安装。".into());
        }
        if let Some(port) = self.ports.get(wired_selected) {
            self.settings.wired_port_name = port.name.clone();
        } else {
            self.settings.wired_port_name.clear();
        }
        if let Some(port) = self.ports.get(wireless_selected) {
            self.settings.wireless_port_name = port.name.clone();
        } else {
            self.settings.wireless_port_name.clear();
        }
        self.settings.save();
    }

    pub(crate) fn refresh_ports(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.last_port_poll = Instant::now();
        let ports = backend::list_ports();
        self.apply_ports_update(ports, None, window, cx);
        cx.notify();
    }

    pub(crate) fn send_current(&mut self, timed: bool, cx: &mut Context<Self>) {
        let Some(control) = self.active.as_ref().map(|active| active.control.clone()) else {
            if timed {
                self.timed_send = false;
            }
            self.error = Some("请先打开串口。".into());
            return;
        };
        let input = self.send_input.read(cx).value().to_string();
        match backend::build_send_payload(
            &input,
            self.settings.encoding,
            self.send_hex,
            self.settings.send_newline,
        ) {
            Ok(payload) => match control.try_send(payload) {
                Ok(()) => {
                    self.error = None;
                    if !timed {
                        self.record_send_history(&input);
                        self.status = "已加入发送队列。".into();
                    }
                }
                Err(error) => {
                    if timed {
                        self.timed_send = false;
                    }
                    self.error = Some(error);
                }
            },
            Err(error) => {
                if timed {
                    self.timed_send = false;
                }
                self.error = Some(error);
            }
        }
    }

    pub(crate) fn clear_display(&mut self, cx: &mut Context<Self>) {
        self.history.clear();
        self.visible.clear();
        self.refresh_snapshot();
        self.status = "已清空显示；磁盘日志不受影响。".into();
        cx.notify();
    }

    pub(crate) fn copy_visible(&mut self, cx: &mut Context<Self>) {
        let entries: Vec<DisplayEntry> = self.visible.iter().cloned().collect();
        let text = backend::format_logs_txt(&entries);
        if text.is_empty() {
            self.status = "当前没有可复制的日志。".into();
        } else {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.status = format!("已复制 {} 条当前显示的日志。", entries.len());
        }
        cx.notify();
    }

    pub(crate) fn export_visible_logs(&mut self, cx: &mut Context<Self>) {
        if self.visible.is_empty() {
            self.status = "当前没有可导出的日志。".into();
            cx.notify();
            return;
        }
        let entries: Vec<DisplayEntry> = self.visible.iter().cloned().collect();
        let count = entries.len();
        let directory = std::path::PathBuf::from(&self.settings.export_dir);
        let default_name = format!(
            "PulseUART_export_{}.txt",
            Local::now().format("%Y%m%d_%H%M%S")
        );
        cx.spawn(async move |this, cx| {
            let Some(handle) = rfd::AsyncFileDialog::new()
                .set_directory(directory)
                .set_file_name(&default_name)
                .add_filter("文本日志 (*.txt)", &["txt"])
                .add_filter("CSV 表格 (*.csv)", &["csv"])
                .save_file()
                .await
            else {
                return;
            };
            let path = handle.path().to_path_buf();
            let is_csv = path
                .extension()
                .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("csv"));
            let content = if is_csv {
                backend::format_logs_csv(&entries)
            } else {
                backend::format_logs_txt(&entries)
            };
            let result = std::fs::write(&path, content.as_bytes());
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.to_string_lossy().to_string());
                        this.error = None;
                        this.status = format!("已导出 {count} 条日志到 {name}");
                    }
                    Err(error) => {
                        this.error = Some(format!("导出日志失败：{}", error));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn copy_flash_log(&mut self, cx: &mut Context<Self>) {
        let text = self.flash_log.iter().cloned().collect::<Vec<_>>().join("\r\n");
        if text.is_empty() {
            self.flash_status = "当前没有可复制的烧录日志。".into();
        } else {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.flash_status = format!("已复制 {} 行烧录日志。", self.flash_log.len());
        }
        cx.notify();
    }

    pub(crate) fn pin_current_command(&mut self, cx: &mut Context<Self>) {
        let raw = self.send_input.read(cx).value().to_string();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.status = "发送框为空，请先输入要收藏的指令。".into();
            cx.notify();
            return;
        }
        if let Some(pos) = self.settings.pinned_commands.iter().position(|c| c == trimmed) {
            self.settings.pinned_commands.remove(pos);
        }
        self.settings.pinned_commands.insert(0, trimmed.to_string());
        self.settings.pinned_commands.truncate(8);
        self.settings.save();
        self.status = format!("已收藏常用指令（共 {} 条）。", self.settings.pinned_commands.len());
        cx.notify();
    }

    pub(crate) fn unpin_command(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.settings.pinned_commands.len() {
            self.settings.pinned_commands.remove(index);
            self.settings.save();
            cx.notify();
        }
    }

    pub(crate) fn choose_export_dir(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let directory = std::path::PathBuf::from(&self.settings.export_dir);
        cx.spawn(async move |this, cx| {
            let Some(handle) = rfd::AsyncFileDialog::new()
                .set_directory(directory)
                .pick_folder()
                .await
            else {
                return;
            };
            let folder = handle.path().to_path_buf();
            let _ = this.update(cx, |this, cx| {
                this.settings.export_dir = folder.to_string_lossy().to_string();
                this.settings.save();
                this.status = format!("导出目录：{}", this.settings.export_dir);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn trim_history_to_limit(&mut self) {
        let limit = self.settings.log_buffer_limit;
        let mut changed = false;
        while self.history.len() > limit {
            if let Some(old) = self.history.pop_front() {
                let was_visible = self
                    .compiled_filter
                    .as_ref()
                    .is_none_or(|filter| filter.matches(&old.message));
                if was_visible {
                    self.visible.pop_front();
                }
                changed = true;
            }
        }
        if changed {
            self.refresh_snapshot();
        }
    }

    pub(crate) fn reset_layout_defaults(&mut self, cx: &mut Context<Self>) {
        self.settings.debug_sidebar_w = DEBUG_SIDEBAR_W_DEFAULT;
        self.settings.debug_send_h = DEBUG_SEND_H_DEFAULT;
        self.settings.wired_sidebar_w = FLASH_SIDEBAR_W_DEFAULT;
        self.settings.wireless_sidebar_w = FLASH_SIDEBAR_W_DEFAULT;
        self.settings.window_x = None;
        self.settings.window_y = None;
        self.settings.window_w = None;
        self.settings.window_h = None;
        self.settings.window_maximized = false;
        self.settings.save();
        self.status = "已恢复默认分栏与窗口布局。".into();
        cx.notify();
    }

    pub(crate) fn open_settings_folder(&mut self, cx: &mut Context<Self>) {
        let path = model::settings_path();
        let mut command = std::process::Command::new("explorer.exe");
        if path.exists() {
            command.arg(format!("/select,{}", path.to_string_lossy()));
        } else if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
            command.arg(parent);
        }
        if let Err(error) = command.spawn() {
            self.error = Some(format!("无法打开配置目录：{}", error));
            cx.notify();
        }
    }

    pub(crate) fn reset_all_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = AppSettings::default();
        self.settings = defaults.clone();
        self.settings.save();
        self.auto_scroll = defaults.auto_scroll;
        self.save_raw = defaults.save_raw;
        self.filter_case_sensitive = defaults.filter_case_sensitive;
        self.send_hex = defaults.send_hex;
        self.confirm_reset_settings = false;
        self.trim_history_to_limit();
        Theme::change(ThemeMode::Light, Some(window), cx);
        apply_brand_theme(cx);
        self.wired_protocol_select.update(cx, |state, cx| {
            state.set_selected_index(
                Some(IndexPath::new(wired_protocol_label_index(
                    defaults.wired_protocol,
                ))),
                window,
                cx,
            );
        });
        self.filter_input.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.recompile_filter();
        self.status = "全部偏好设置已恢复为默认值（已保存日志不受影响）。".into();
        cx.notify();
    }

    pub(crate) fn open_log_folder(&mut self, cx: &mut Context<Self>) {
        let path = self.last_info.as_ref().map(|info| info.log_path.clone());
        let mut command = std::process::Command::new("explorer.exe");
        if let Some(path) = path.filter(|path| std::path::Path::new(path).exists()) {
            command.arg(format!("/select,{}", path));
        } else {
            command.arg(&self.settings.export_dir);
        }
        let _ = command.spawn();
        cx.notify();
    }

    pub(crate) fn record_send_history(&mut self, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.len() > 200 {
            return;
        }
        self.settings.send_history.retain(|item| item != text);
        self.settings.send_history.insert(0, text.to_string());
        self.settings.send_history.truncate(12);
        let snapshot = self.settings.clone();
        std::thread::spawn(move || {
            snapshot.save();
        });
    }

    pub(crate) fn handle_dropped_firmware(
        &mut self,
        paths: &[std::path::PathBuf],
        cx: &mut Context<Self>,
    ) {
        if self.flash_running {
            self.fail_flash_start("烧录进行中，请先停止当前任务再更换固件。", cx);
            return;
        }
        let Some(path) = paths.first() else {
            return;
        };
        let require_bin =
            self.page == Page::WirelessFlash || self.settings.wired_protocol == 0;
        let path_str = path.to_string_lossy().to_string();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "firmware".into());
        match validate_firmware_path(&path_str, &name, require_bin) {
            Ok((valid_path, valid_name)) => {
                self.settings.firmware_path = valid_path.clone();
                self.settings.firmware_name = valid_name.clone();
                self.settings.save();
                self.flash_status = format!("已拖入固件：{}", valid_name);
                self.error = None;
                self.push_flash_log(format!("已拖入固件：{}", valid_path));
            }
            Err(err) => {
                self.fail_flash_start(err, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next_dark = !cx.theme().mode.is_dark();
        self.settings.dark_theme = next_dark;
        Theme::change(
            if next_dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(window),
            cx,
        );
        apply_brand_theme(cx);
        if self.page == Page::About {
            self.ensure_about_card_assets(next_dark, cx);
        }
        window.refresh();
        cx.notify();
        let snapshot = self.settings.clone();
        cx.background_executor()
            .spawn(async move {
                snapshot.save();
            })
            .detach();
    }

}

impl Render for PulseUartApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(opt_hex) = self.pending_f1_option_sync.take() {
            self.isp_f1_option_input.update(cx, |state, cx| {
                state.set_value(opt_hex, window, cx);
            });
        }
        if let Some(mode) = self.pending_reset_mode_sync.take() {
            self.isp_reset_isp_select.update(cx, |state, cx| {
                state.set_selected_index(Some(IndexPath::new(mode as usize)), window, cx);
            });
        }
        if let Some((ports, notice)) = self.pending_ports_sync.take() {
            self.apply_ports_update(ports, notice, window, cx);
        }
        if self.pending_focus_filter {
            self.pending_focus_filter = false;
            self.filter_input.update(cx, |state, cx| {
                state.focus(window, cx);
            });
        }
        let active_resize_kind = self.active_resize.map(|(t, _, _)| t);
        let mut root = v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .when(
                matches!(
                    active_resize_kind,
                    Some(
                        ActiveResize::DebugSidebar
                            | ActiveResize::WiredSidebar
                            | ActiveResize::WirelessSidebar
                    )
                ),
                |this| this.cursor_col_resize(),
            )
            .when(active_resize_kind == Some(ActiveResize::DebugSendHeight), |this| {
                this.cursor_row_resize()
            })
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                let Some((target, start_pos, start_size)) = this.active_resize else {
                    return;
                };
                let vp = window.viewport_size();
                let vp_w = f32::from(vp.width);
                let vp_h = f32::from(vp.height);
                match target {
                    ActiveResize::DebugSidebar => {
                        let max_w = (vp_w - 500.0)
                            .clamp(DEBUG_SIDEBAR_W_MIN, DEBUG_SIDEBAR_W_MAX);
                        let delta = f32::from(event.position.x) - start_pos;
                        this.settings.debug_sidebar_w =
                            (start_size + delta).clamp(DEBUG_SIDEBAR_W_MIN, max_w);
                    }
                    ActiveResize::WiredSidebar => {
                        let max_w = (vp_w - 400.0)
                            .clamp(FLASH_SIDEBAR_W_MIN, FLASH_SIDEBAR_W_MAX);
                        let delta = f32::from(event.position.x) - start_pos;
                        this.settings.wired_sidebar_w =
                            (start_size + delta).clamp(FLASH_SIDEBAR_W_MIN, max_w);
                    }
                    ActiveResize::WirelessSidebar => {
                        let max_w = (vp_w - 400.0)
                            .clamp(FLASH_SIDEBAR_W_MIN, FLASH_SIDEBAR_W_MAX);
                        let delta = f32::from(event.position.x) - start_pos;
                        this.settings.wireless_sidebar_w =
                            (start_size + delta).clamp(FLASH_SIDEBAR_W_MIN, max_w);
                    }
                    ActiveResize::DebugSendHeight => {
                        let max_h = (vp_h - 320.0)
                            .clamp(DEBUG_SEND_H_MIN, DEBUG_SEND_H_MAX);
                        let delta = start_pos - f32::from(event.position.y);
                        this.settings.debug_send_h =
                            (start_size + delta).clamp(DEBUG_SEND_H_MIN, max_h);
                    }
                }
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.active_resize.take().is_some() {
                        this.settings.save();
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.active_resize.take().is_some() {
                        this.settings.save();
                        cx.notify();
                    }
                }),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let mods = event.keystroke.modifiers;
                if mods.control && !mods.alt {
                    match event.keystroke.key.as_str() {
                        "enter" => {
                            if this.page == Page::Debug && this.active.is_some() {
                                this.send_current(false, cx);
                                cx.notify();
                            }
                        }
                        "k" | "K" => {
                            if this.page == Page::Debug {
                                this.clear_display(cx);
                            }
                        }
                        "s" | "S" => {
                            if this.page == Page::Debug {
                                this.export_visible_logs(cx);
                            }
                        }
                        "f" | "F" => {
                            if this.page != Page::Debug {
                                this.set_page(Page::Debug, cx);
                            }
                            this.pending_focus_filter = true;
                            cx.notify();
                        }
                        _ => {}
                    }
                }
            }))
            .bg(cx.theme().muted)
            .text_color(cx.theme().foreground)
            .child(self.render_title_bar(window, cx));
        if self.error.is_some() {
            root = root.child(self.render_error_banner(cx));
        }
        let page = match self.page {
            Page::Debug => self.render_debug_page(window, cx).into_any_element(),
            Page::WiredFlash => self.render_wired_flash_page(window, cx).into_any_element(),
            Page::WirelessFlash => self.render_wireless_flash_page(window, cx).into_any_element(),
            Page::About => self.render_about_page(window, cx).into_any_element(),
            Page::Settings => self.render_settings_page(window, cx).into_any_element(),
        };
        let content: AnyElement = if self.settings.reduced_motion {
            v_flex().size_full().min_h_0().child(page).into_any_element()
        } else {
            EffectTransition::new(Duration::from_millis(240))
                .ease(ease_out_cubic)
                .slide_y(px(8.), px(0.))
                .fade(0.0, 1.0)
                .apply(
                    v_flex().size_full().min_h_0().child(page),
                    ("page-transition", self.page_epoch),
                )
                .into_any_element()
        };
        root.child(self.render_nav_bar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(content),
            )
            .child(self.render_status_bar(cx))
    }
}

gpui_kit::assets::icon_assets!(
    ExtraIcons,
    [Bluetooth, Broom, Eraser, Plug, Send, Terminal, X]
);

struct PulseUartAssets;

impl AssetSource for PulseUartAssets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(data) = ExtraIcons.load(path)? {
            return Ok(Some(data));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items = gpui_kit::assets::Assets.list(path)?;
        items.extend(ExtraIcons.list(path)?);
        Ok(items)
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(PulseUartAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            let mut window_options = TitleBar::window_options();
            if let Some(titlebar) = window_options.titlebar.as_mut() {
                titlebar.title = Some("PulseUART".into());
            }
            let saved = AppSettings::load();
            let default_size = size(px(1280.), px(820.));
            let initial_bounds = match (saved.window_x, saved.window_y, saved.window_w, saved.window_h)
            {
                (Some(x), Some(y), Some(w), Some(h))
                    if w >= 1000.0 && h >= 640.0 && w <= 7680.0 && h <= 4320.0 =>
                {
                    let b = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
                    if saved.window_maximized {
                        WindowBounds::Maximized(b)
                    } else {
                        WindowBounds::Windowed(b)
                    }
                }
                _ => {
                    let centered = WindowBounds::centered(None, default_size, cx);
                    if saved.window_maximized {
                        WindowBounds::Maximized(centered.get_bounds())
                    } else {
                        centered
                    }
                }
            };
            window_options.window_bounds = Some(initial_bounds);
            window_options.window_min_size = Some(size(px(1040.), px(680.)));
            gpui_kit::open_window(window_options, cx, |window, cx| {
                cx.new(|cx| PulseUartApp::new(window, cx))
            })
            .detach_and_log_err(cx);
        });
}


#[cfg(test)]
mod tests {
    use super::ui::{validate_firmware_path, wired_protocol_label_index, wired_protocol_value};
    #[test]
    fn flymcu_protocol_setting_and_display_index_are_consistent() {
        assert_eq!(
            wired_protocol_value("STM32 系统 BootLoader（FlyMcu 兼容）"),
            1
        );
        assert_eq!(wired_protocol_label_index(1), 0);
        assert_eq!(wired_protocol_value("BootLoader / IAP（WHEELTEC 兼容）"), 0);
        assert_eq!(wired_protocol_label_index(0), 1);
    }

    #[test]
    fn wheeltec_firmware_validation_always_rejects_hex_regardless_of_protocol() {
        let err = validate_firmware_path("demo.hex", "demo.hex", true).unwrap_err();
        assert!(err.contains(".bin"));
    }
}
