extern crate gpui_kit as gpui;

mod backend;
mod flash;
mod model;
mod stm_isp;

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
use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt as _;
use gpui_kit::base::animation::EffectTransition;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, IndexPath, Sizable, Theme, ThemeMode, TitleBar,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    h_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    progress::Progress,
    scroll::ScrollableElement,
    select::{SearchableVec, Select, SelectEvent, SelectState},
    tab::{Tab, TabBar},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use model::{
    AppSettings, DisplayMode, Encoding, FilterMode, FlowOpt, ParityOpt, SendNewline, StopOpt,
};
use smol::Timer;
use stm_isp::{IspOperation, IspRequest, ResetIspMode};

const MAX_HISTORY_ENTRIES: usize = 4000;

type StringSelect = Entity<SelectState<SearchableVec<String>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Debug = 0,
    WiredFlash = 1,
    WirelessFlash = 2,
    About = 3,
}

impl Page {
    const ALL: [Page; 4] = [
        Page::Debug,
        Page::WiredFlash,
        Page::WirelessFlash,
        Page::About,
    ];

    fn index(self) -> usize {
        self as usize
    }

    fn label(self) -> &'static str {
        match self {
            Page::Debug => "串口调试",
            Page::WiredFlash => "有线烧录",
            Page::WirelessFlash => "无线烧录",
            Page::About => "关于",
        }
    }
}

struct ActiveSession {
    info: SessionInfo,
    control: SessionControl,
}

struct SerialLogApp {
    settings: AppSettings,
    _subscriptions: Vec<Subscription>,
    events_tx: Sender<backend::BackendEvent>,
    flash_tx: Sender<FlashEvent>,
    page: Page,
    page_epoch: u64,

    ports: Vec<PortInfo>,
    port_select: StringSelect,
    baud_select: StringSelect,
    data_bits_select: StringSelect,
    parity_select: StringSelect,
    stop_bits_select: StringSelect,
    flow_select: StringSelect,
    encoding_select: StringSelect,
    display_select: StringSelect,
    idle_select: StringSelect,
    filter_mode_select: StringSelect,
    newline_select: StringSelect,
    wired_port_select: StringSelect,
    wired_baud_select: StringSelect,
    wired_protocol_select: StringSelect,
    isp_baud_select: StringSelect,
    isp_reset_isp_select: StringSelect,
    wireless_port_select: StringSelect,
    wireless_baud_select: StringSelect,
    wireless_mode_select: StringSelect,
    packet_size_select: StringSelect,

    filter_input: Entity<InputState>,
    send_input: Entity<TextareaState>,
    send_interval_input: Entity<InputState>,
    wifi_host_input: Entity<InputState>,
    wifi_port_input: Entity<InputState>,
    bt_name_input: Entity<InputState>,
    bt_mac_input: Entity<InputState>,

    auto_scroll: bool,
    save_raw: bool,
    filter_case_sensitive: bool,
    send_hex: bool,
    timed_send: bool,
    last_timed_send: Instant,

    compiled_filter: Option<CompiledFilter>,
    filter_error: Option<String>,
    history: VecDeque<DisplayEntry>,
    visible: VecDeque<DisplayEntry>,
    visible_snapshot: Arc<Vec<DisplayEntry>>,
    log_scroll: UniformListScrollHandle,

    opening: bool,
    pending_session_id: Option<u64>,
    pending_cancel: Option<Arc<AtomicBool>>,
    next_session_id: u64,
    active: Option<ActiveSession>,
    last_info: Option<SessionInfo>,

    received_bytes: u64,
    sent_bytes: u64,
    total_entries: u64,
    rx_rate: f64,
    tx_rate: f64,
    rx_history: VecDeque<f64>,
    tx_history: VecDeque<f64>,
    last_sample: Instant,
    last_rx_sample: u64,
    last_tx_sample: u64,

    status: String,
    error: Option<String>,

    flash_cancel: Option<Arc<AtomicBool>>,
    flash_running: bool,
    flash_progress: f32,
    flash_sent_packets: usize,
    flash_total_packets: usize,
    flash_status: String,
    flash_log: VecDeque<String>,
    flash_log_snapshot: Arc<Vec<String>>,
    flash_log_scroll: UniformListScrollHandle,
}

fn make_select(
    items: Vec<String>,
    selected: usize,
    window: &mut Window,
    cx: &mut Context<SerialLogApp>,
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

fn selected_index_for<T: PartialEq>(items: &[T], value: &T) -> usize {
    items.iter().position(|item| item == value).unwrap_or(0)
}

fn flash_baud_values(current: u32) -> Vec<u32> {
    let mut values = vec![
        9600, 19200, 38400, 57600, 115200, 230400, 256000, 460800, 921600,
    ];
    if !values.contains(&current) {
        values.push(current);
        values.sort_unstable();
    }
    values
}

fn isp_baud_values(current: u32) -> Vec<u32> {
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

fn packet_size_from_setting(value: u8) -> FlashPacketSize {
    match value {
        1 => FlashPacketSize::K1,
        2 => FlashPacketSize::K128,
        _ => FlashPacketSize::K2,
    }
}

fn wired_protocol_label_index(value: u8) -> usize {
    if value == 1 { 0 } else { 1 }
}

fn wired_protocol_value(label: &str) -> u8 {
    if label.starts_with("STM32") { 1 } else { 0 }
}

impl SerialLogApp {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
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
                "WHEELTEC BootLoader / IAP".into(),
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
                .placeholder("筛选报文，例如：[SENSOR] 或 error|warn")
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
            |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.filter_pattern = state.read(cx).value().to_string();
                    this.settings.save();
                    this.recompile_filter();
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
            page_epoch: 0,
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
            flash_status: "等待选择固件与烧录通道。".into(),
            flash_log: VecDeque::new(),
            flash_log_snapshot: Arc::new(Vec::new()),
            flash_log_scroll: UniformListScrollHandle::new(),
        };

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

    fn start_polling(
        &mut self,
        receiver: Receiver<backend::BackendEvent>,
        flash_receiver: Receiver<FlashEvent>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            loop {
                Timer::after(Duration::from_millis(80)).await;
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
                    if had_events
                        || had_flash_events
                        || this.active.is_some()
                        || this.opening
                        || this.flash_running
                    {
                        cx.notify();
                    }
                });
                if keep_running.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn handle_backend_events(&mut self, events: Vec<backend::BackendEvent>) {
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

    fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.page = page;
            self.page_epoch = self.page_epoch.wrapping_add(1);
            self.error = None;
            cx.notify();
        }
    }

    fn append_flash_log(&mut self, line: String) {
        self.flash_log.push_back(line);
        while self.flash_log.len() > 1000 {
            self.flash_log.pop_front();
        }
        self.flash_log_snapshot = Arc::new(self.flash_log.iter().cloned().collect());
        self.flash_log_scroll.scroll_to_bottom();
    }

    fn push_flash_log(&mut self, message: impl AsRef<str>) {
        let line = format!("[{}] {}", Local::now().format("%H:%M:%S"), message.as_ref());
        self.append_flash_log(line);
    }

    fn handle_flash_events(&mut self, events: Vec<FlashEvent>) {
        for event in events {
            match event {
                FlashEvent::Log(line) => self.append_flash_log(line),
                FlashEvent::Progress {
                    percent,
                    sent_packets,
                    total_packets,
                } => {
                    self.flash_progress = percent;
                    self.flash_sent_packets = sent_packets;
                    self.flash_total_packets = total_packets;
                    self.flash_status = if percent >= 100.0 {
                        "数据发送完成，等待 BootLoader 确认…".into()
                    } else {
                        format!("正在写入固件：{}/{} 包", sent_packets, total_packets)
                    };
                }
                FlashEvent::Finished { success, message } => {
                    self.flash_running = false;
                    self.flash_cancel = None;
                    self.flash_status = message.clone();
                    if success {
                        self.flash_progress = 100.0;
                        self.error = None;
                    } else {
                        self.error = Some(message.clone());
                    }
                    self.push_flash_log(message);
                }
            }
        }
    }

    fn choose_firmware(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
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

    fn validate_firmware(&self) -> Result<(String, String), String> {
        let path = self.settings.firmware_path.trim();
        if path.is_empty() {
            return Err("请先选择要烧录的 HEX / BIN / S19 固件文件。".into());
        }
        let path = std::path::Path::new(path);
        if self.settings.wired_protocol == 0
            && !path
                .extension()
                .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("bin"))
        {
            return Err("WHEELTEC BootLoader / IAP 模式仅支持 .bin 固件。".into());
        }
        let metadata =
            std::fs::metadata(path).map_err(|error| format!("无法读取固件文件：{}", error))?;
        if !metadata.is_file() {
            return Err("所选固件路径不是文件。".into());
        }
        if metadata.len() == 0 {
            return Err("固件大小为 0 字节。".into());
        }
        let name = if self.settings.firmware_name.trim().is_empty() {
            path.file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| "firmware".into())
        } else {
            self.settings.firmware_name.trim().to_string()
        };
        Ok((path.to_string_lossy().to_string(), name))
    }

    fn begin_flash(
        &mut self,
        request: FlashRequest,
        status: impl AsRef<str>,
        cx: &mut Context<Self>,
    ) {
        self.flash_running = true;
        self.flash_progress = 0.0;
        self.flash_sent_packets = 0;
        self.flash_total_packets = 0;
        self.flash_status = status.as_ref().to_string();
        self.flash_log.clear();
        self.flash_log_snapshot = Arc::new(Vec::new());
        self.error = None;
        self.push_flash_log(status.as_ref());
        self.flash_cancel = Some(flash::spawn_flash(request, self.flash_tx.clone()));
        cx.notify();
    }

    fn begin_isp(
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
        self.flash_status = status.as_ref().to_string();
        self.flash_log.clear();
        self.flash_log_snapshot = Arc::new(Vec::new());
        self.error = None;
        self.push_flash_log(status.as_ref());
        self.flash_cancel = Some(stm_isp::spawn_isp(request, self.flash_tx.clone()));
        cx.notify();
    }

    fn fail_flash_start(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        let message = message.into();
        self.flash_status = message.clone();
        self.error = Some(message.clone());
        self.push_flash_log(format!("无法开始：{}", message));
        cx.notify();
    }

    fn start_wired_flash(&mut self, cx: &mut Context<Self>) {
        if self.flash_running {
            return;
        }
        if self.settings.wired_protocol == 1 {
            self.start_stm_isp_program(cx);
        } else {
            self.start_wheeltec_wired_flash(cx);
        }
    }

    fn start_stm_isp_program(&mut self, cx: &mut Context<Self>) {
        let (firmware_path, _) = match self.validate_firmware() {
            Ok(firmware) => firmware,
            Err(error) => {
                self.fail_flash_start(error, cx);
                return;
            }
        };
        let operation = IspOperation::Program {
            firmware_path,
            verify: self.settings.isp_verify,
            run_after: self.settings.isp_run_after,
            write_default_options_f1: self.settings.isp_write_default_options,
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

    fn start_stm_isp_chip_info(&mut self, cx: &mut Context<Self>) {
        self.begin_isp(IspOperation::ChipInfo, "正在读取 STM32 器件信息…", cx);
    }

    fn start_stm_isp_erase(&mut self, cx: &mut Context<Self>) {
        self.begin_isp(IspOperation::EraseChip, "正在执行 STM32 全片擦除…", cx);
    }

    fn start_stm_isp_unprotect(&mut self, cx: &mut Context<Self>) {
        self.begin_isp(
            IspOperation::UnprotectChip,
            "正在解除 STM32 读保护，芯片会先全片擦除…",
            cx,
        );
    }

    fn start_stm_isp_read_flash(&mut self, cx: &mut Context<Self>) {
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

    fn start_wheeltec_wired_flash(&mut self, cx: &mut Context<Self>) {
        if self.flash_running {
            return;
        }
        let (firmware_path, firmware_name) = match self.validate_firmware() {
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

    fn start_wireless_flash(&mut self, cx: &mut Context<Self>) {
        if self.flash_running {
            return;
        }
        let (firmware_path, firmware_name) = match self.validate_firmware() {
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

    fn stop_flash(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.flash_cancel {
            cancel.store(true, Ordering::Relaxed);
            self.flash_status = "正在停止烧录，等待传输线程退出…".into();
            self.push_flash_log("已请求停止烧录。");
            cx.notify();
        }
    }

    fn update_rates(&mut self) {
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

    fn maybe_timed_send(&mut self, cx: &mut Context<Self>) {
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

    fn append_entries(&mut self, entries: Vec<DisplayEntry>) {
        for entry in entries {
            let is_visible = self
                .compiled_filter
                .as_ref()
                .is_none_or(|filter| filter.matches(&entry.message));
            if is_visible {
                self.visible.push_back(entry.clone());
            }
            self.history.push_back(entry);
            if self.history.len() > MAX_HISTORY_ENTRIES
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

    fn refresh_snapshot(&mut self) {
        self.visible_snapshot = Arc::new(self.visible.iter().cloned().collect());
    }

    fn recompile_filter(&mut self) {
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

    fn rebuild_visible(&mut self) {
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

    fn toggle_connection(&mut self, cx: &mut Context<Self>) {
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

    fn disconnect(&mut self) {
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

    fn refresh_ports(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ports = backend::list_ports();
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
            self.status = format!("已刷新串口：{}", port.label);
        } else {
            self.settings.port_name.clear();
            self.status = "未发现串口。蓝牙 SPP 请先配对，USB-TTL 请确认驱动已安装。".into();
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
        cx.notify();
    }

    fn send_current(&mut self, timed: bool, cx: &mut Context<Self>) {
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

    fn clear_display(&mut self, cx: &mut Context<Self>) {
        self.history.clear();
        self.visible.clear();
        self.refresh_snapshot();
        self.status = "已清空显示；磁盘日志不受影响。".into();
        cx.notify();
    }

    fn copy_visible(&mut self, cx: &mut Context<Self>) {
        let text = self
            .visible
            .iter()
            .map(|entry| format!("[{}] {}", entry.timestamp, entry.message))
            .collect::<Vec<_>>()
            .join("\r\n");
        if text.is_empty() {
            self.status = "当前没有可复制的日志。".into();
        } else {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.status = "已复制当前显示的日志。".into();
        }
        cx.notify();
    }

    fn choose_export_dir(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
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

    fn open_log_folder(&mut self, cx: &mut Context<Self>) {
        let path = self.last_info.as_ref().map(|info| info.log_path.clone());
        let mut command = std::process::Command::new("explorer.exe");
        if let Some(path) = path.filter(|path| std::path::Path::new(path).exists()) {
            command.arg(format!("/select,\"{}\"", path));
        } else {
            command.arg(&self.settings.export_dir);
        }
        let _ = command.spawn();
        cx.notify();
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.dark_theme = !self.settings.dark_theme;
        self.settings.save();
        Theme::change(
            if self.settings.dark_theme {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(window),
            cx,
        );
        apply_brand_theme(cx);
        cx.notify();
    }

    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        TitleBar::new().child(
            h_flex()
                .w_full()
                .h_full()
                .items_center()
                .gap_2()
                .pr(px(6.))
                .child(
                    div()
                        .size(px(20.))
                        .rounded(px(5.))
                        .bg(cx.theme().blue)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .text_size(px(9.5))
                                .font_semibold()
                                .text_color(gpui_kit::rgb(0xffffff))
                                .child("SL"),
                        ),
                )
                .child(div().text_sm().font_semibold().child("SerialLog Studio"))
                .child(div().flex_1())
                .when(self.page == Page::Debug, |this| {
                    this.child(
                        div().w(px(360.)).min_w(px(220.)).child(
                            Input::new(&self.filter_input)
                                .small()
                                .w_full()
                                .cleanable(true),
                        ),
                    )
                    .child(div().flex_1())
                })
                .child(
                    Button::new("theme-toggle")
                        .ghost()
                        .small()
                        .icon(if self.settings.dark_theme {
                            IconName::Sun
                        } else {
                            IconName::Moon
                        })
                        .tooltip("切换浅色 / 深色主题")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_theme(window, cx);
                        })),
                ),
        )
    }

    fn render_error_banner(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let message = self.error.clone().unwrap_or_default();
        h_flex()
            .mx_4()
            .mt_2()
            .px_3()
            .py_2()
            .gap_2()
            .items_start()
            .rounded(px(8.))
            .border_1()
            .border_color(cx.theme().danger.opacity(0.35))
            .bg(cx.theme().danger.opacity(0.08))
            .text_color(cx.theme().danger)
            .child(Icon::new(IconName::TriangleAlert).small().mt(px(2.)))
            .child(div().flex_1().text_xs().child(message))
            .child(
                Button::new("dismiss-error")
                    .ghost()
                    .small()
                    .icon(IconName::X)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.error = None;
                        cx.notify();
                    })),
            )
    }

    fn render_log_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = self.visible_snapshot.clone();
        let count = entries.len();
        let fg = cx.theme().foreground;
        let muted = cx.theme().muted_foreground;
        let list = if count == 0 {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    v_flex()
                        .items_center()
                        .gap_2()
                        .text_color(muted)
                        .child(Icon::new(IconName::Terminal).size(px(30.)))
                        .child(div().text_sm().child("等待串口数据，或调整筛选条件")),
                )
                .into_any_element()
        } else {
            uniform_list("receive-log-lines", count, move |range, _, _| {
                range
                    .filter_map(|index| {
                        let entry = entries.get(index)?;
                        let timestamp = entry.timestamp.clone();
                        let message = entry.message.clone();
                        Some(
                            h_flex()
                                .h(px(22.))
                                .w_full()
                                .px_2()
                                .items_center()
                                .gap_2()
                                .font_family("Cascadia Mono")
                                .text_xs()
                                .child(div().flex_shrink_0().text_color(muted).child(timestamp))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(fg)
                                        .child(message),
                                ),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .track_scroll(&self.log_scroll)
            .size_full()
            .into_any_element()
        };

        v_flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_2()
            .p_3()
            .rounded(px(12.))
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        v_flex()
                            .gap_0()
                            .child(div().text_base().font_semibold().child("接收日志"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child("每行自动时间戳 · 空闲自动断行 · 筛选只影响显示"),
                            ),
                    )
                    .child(div().flex_1())
                    .when(self.filter_error.is_none(), |this| {
                        this.child(div().text_xs().text_color(muted).child(format!(
                            "显示 {} / {} 条",
                            self.visible.len(),
                            self.history.len()
                        )))
                    })
                    .when_some(self.filter_error.clone(), |this, error| {
                        this.child(div().text_xs().text_color(cx.theme().danger).child(error))
                    })
                    .child(
                        Button::new("copy-visible")
                            .outline()
                            .small()
                            .icon(IconName::Copy)
                            .label("复制")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.copy_visible(cx);
                            })),
                    )
                    .child(
                        Button::new("clear-log")
                            .outline()
                            .small()
                            .icon(IconName::Eraser)
                            .label("清空显示")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.clear_display(cx);
                            })),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().w(px(128.)).child(
                            Select::new(&self.filter_mode_select)
                                .w_full()
                                .placeholder("筛选模式"),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(muted)
                            .child("筛选内容在顶部标题栏输入"),
                    )
                    .child(
                        Checkbox::new("filter-case")
                            .label("区分大小写")
                            .checked(self.filter_case_sensitive)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.filter_case_sensitive = *checked;
                                this.settings.filter_case_sensitive = *checked;
                                this.settings.save();
                                this.recompile_filter();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("clear-filter")
                            .ghost()
                            .small()
                            .label("清除筛选")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.settings.filter_pattern.clear();
                                this.settings.save();
                                this.filter_input.update(cx, |state, cx| {
                                    state.set_value("", window, cx);
                                });
                                this.recompile_filter();
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().muted.opacity(0.28))
                    .overflow_hidden()
                    .child(list),
            )
    }

    fn render_send_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let active = self.active.is_some();
        let timed_status = if self.timed_send {
            format!("定时发送：每 {} ms", self.settings.send_interval_ms)
        } else {
            "定时发送：关闭".into()
        };

        v_flex()
            .gap_2()
            .p_3()
            .rounded(px(12.))
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_base().font_semibold().child("数据发送"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child("支持文本 / HEX / 定时发送"),
                    )
                    .child(div().flex_1())
                    .child(div().text_xs().text_color(muted).child(timed_status)),
            )
            .child(Textarea::new(&self.send_input).h(px(96.)).w_full())
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Checkbox::new("timed-send")
                            .label("定时发送")
                            .checked(self.timed_send)
                            .disabled(!active)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                if !*checked {
                                    this.timed_send = false;
                                } else if this.active.is_none() {
                                    this.error = Some("请先打开串口再启用定时发送。".into());
                                    this.timed_send = false;
                                } else {
                                    let input = this.send_input.read(cx).value().to_string();
                                    match backend::build_send_payload(
                                        &input,
                                        this.settings.encoding,
                                        this.send_hex,
                                        this.settings.send_newline,
                                    ) {
                                        Ok(_) => {
                                            this.timed_send = true;
                                            this.last_timed_send = Instant::now();
                                            this.error = None;
                                        }
                                        Err(error) => {
                                            this.timed_send = false;
                                            this.error = Some(error);
                                        }
                                    }
                                }
                                cx.notify();
                            })),
                    )
                    .child(div().text_xs().text_color(muted).child("间隔(ms)"))
                    .child(
                        div()
                            .w(px(84.))
                            .child(Input::new(&self.send_interval_input).w_full()),
                    )
                    .child(
                        Checkbox::new("send-hex")
                            .label("HEX 发送")
                            .checked(self.send_hex)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.send_hex = *checked;
                                this.settings.send_hex = *checked;
                                this.settings.save();
                                cx.notify();
                            })),
                    )
                    .child(div().text_xs().text_color(muted).child("换行"))
                    .child(
                        div()
                            .w(px(138.))
                            .child(Select::new(&self.newline_select).w_full()),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("clear-send")
                            .ghost()
                            .icon(IconName::Broom)
                            .label("清空发送")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.send_input.update(cx, |state, cx| {
                                    state.set_value("", window, cx);
                                });
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("send-now")
                            .primary()
                            .icon(IconName::Send)
                            .label("发送")
                            .disabled(!active)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.send_current(false, cx);
                                cx.notify();
                            })),
                    ),
            )
    }

    fn render_config_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let open_label = if self.opening {
            "正在打开…"
        } else if self.active.is_some() {
            "关闭串口"
        } else {
            "打开串口"
        };
        let open_icon = if self.active.is_some() {
            IconName::Square
        } else {
            IconName::Plug
        };

        v_flex()
            .w(px(304.))
            .h_full()
            .flex_shrink_0()
            .gap_3()
            .p_3()
            .rounded(px(12.))
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .overflow_y_scrollbar()
            .child(
                h_flex()
                    .items_center()
                    .child(div().text_base().font_semibold().child("串口配置"))
                    .child(div().flex_1())
                    .child(
                        Button::new("refresh-ports")
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .label("刷新")
                            .disabled(self.opening || self.active.is_some())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.refresh_ports(window, cx);
                            })),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(field(
                        "端口",
                        muted,
                        Select::new(&self.port_select)
                            .w_full()
                            .placeholder("选择串口"),
                    ))
                    .child(field(
                        "波特率",
                        muted,
                        Select::new(&self.baud_select).w_full(),
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(field(
                                "数据位",
                                muted,
                                Select::new(&self.data_bits_select).w_full(),
                            )))
                            .child(div().flex_1().min_w_0().child(field(
                                "校验",
                                muted,
                                Select::new(&self.parity_select).w_full(),
                            )))
                            .child(div().w(px(72.)).child(field(
                                "停止位",
                                muted,
                                Select::new(&self.stop_bits_select).w_full(),
                            ))),
                    )
                    .child(field(
                        "流控",
                        muted,
                        Select::new(&self.flow_select).w_full(),
                    ))
                    .child(
                        if self.opening {
                            Button::new("cancel-open")
                                .outline()
                                .icon(IconName::X)
                                .label("取消打开")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_connection(cx);
                                }))
                                .w_full()
                        } else if self.active.is_some() {
                            Button::new("open-close-port")
                                .outline()
                                .icon(open_icon)
                                .label(open_label)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_connection(cx);
                                }))
                                .w_full()
                        } else {
                            Button::new("open-close-port")
                                .primary()
                                .icon(open_icon)
                                .label(open_label)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_connection(cx);
                                }))
                                .w_full()
                        },
                    ),
            )
            .child(div().h_px().w_full().bg(cx.theme().border))
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_medium()
                            .text_color(muted)
                            .child("解析与保存"),
                    )
                    .child(field(
                        "字符编码",
                        muted,
                        Select::new(&self.encoding_select).w_full(),
                    ))
                    .child(field(
                        "显示模式",
                        muted,
                        Select::new(&self.display_select).w_full(),
                    ))
                    .child(field(
                        "空闲断行",
                        muted,
                        Select::new(&self.idle_select).w_full(),
                    ))
                    .child(
                        Checkbox::new("save-raw")
                            .label("同时保存原始数据 (.bin)")
                            .checked(self.save_raw)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.save_raw = *checked;
                                this.settings.save_raw = *checked;
                                this.settings.save();
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("auto-scroll")
                            .label("自动滚动到最新日志")
                            .checked(self.auto_scroll)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.auto_scroll = *checked;
                                this.settings.auto_scroll = *checked;
                                this.settings.save();
                                if *checked {
                                    this.log_scroll.scroll_to_bottom();
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(div().h_px().w_full().bg(cx.theme().border))
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_medium()
                            .text_color(muted)
                            .child("导出目录"),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .truncate()
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .bg(cx.theme().muted.opacity(0.5))
                            .text_xs()
                            .child(self.settings.export_dir.clone()),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("choose-dir")
                                    .outline()
                                    .small()
                                    .icon(IconName::FolderOpen)
                                    .label("选择目录")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.choose_export_dir(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("default-dir")
                                    .ghost()
                                    .small()
                                    .label("默认目录")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings.export_dir =
                                            model::default_export_dir()
                                                .to_string_lossy()
                                                .to_string();
                                        this.settings.save();
                                        this.status = format!(
                                            "导出目录已恢复为：{}",
                                            this.settings.export_dir
                                        );
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("open-dir")
                                    .ghost()
                                    .small()
                                    .icon(IconName::Folder)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_log_folder(cx);
                                    })),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .p_2()
                    .rounded(px(8.))
                    .bg(cx.theme().muted.opacity(0.45))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .text_xs()
                            .text_color(muted)
                            .child(Icon::new(IconName::Bluetooth).size(px(13.)))
                            .child("经典蓝牙 SPP 建议"),
                    )
                    .child(
                        div().text_xs().text_color(muted).child(
                            "电脑主动连接模块时只选“传出 / Outgoing”COM；模块主动回连才用“传入 / Incoming”。不要同时打开两个端口。",
                        ),
                    ),
            )
    }

    fn render_nav_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let status_color = if self.flash_running {
            cx.theme().yellow
        } else if self.active.is_some() {
            cx.theme().green
        } else if self.opening {
            cx.theme().yellow
        } else {
            muted
        };
        let status_text = if self.flash_running {
            "烧录中"
        } else if self.active.is_some() {
            "串口已连接"
        } else if self.opening {
            "正在连接"
        } else {
            "空闲"
        };
        let entity = cx.entity();
        let tabs = TabBar::new("main-navigation")
            .underline()
            .selected_index(self.page.index())
            .on_click(move |index, _, cx| {
                if let Some(page) = Page::ALL.get(*index).copied() {
                    entity.update(cx, |this, cx| this.set_page(page, cx));
                }
            })
            .children(
                Page::ALL
                    .into_iter()
                    .map(|page| Tab::new().label(page.label())),
            );

        h_flex()
            .h(px(44.))
            .w_full()
            .px_4()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().title_bar)
            .child(div().h_full().flex().items_center().child(tabs))
            .child(div().flex_1())
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded_full()
                    .bg(cx.theme().muted.opacity(0.55))
                    .text_xs()
                    .text_color(muted)
                    .child(div().size(px(6.)).rounded_full().bg(status_color))
                    .child(status_text),
            )
    }

    fn render_debug_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .min_h_0()
            .items_start()
            .gap_3()
            .p_4()
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .min_h_0()
                    .gap_3()
                    .child(self.render_log_card(cx))
                    .child(self.render_send_card(cx)),
            )
            .child(self.render_config_card(cx))
    }

    fn render_firmware_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let path = self.settings.firmware_path.trim();
        let expected_format = if self.settings.wired_protocol == 1 {
            "请选择有效的 HEX / BIN / S19 固件"
        } else {
            "请选择有效的 STM32 .bin 固件"
        };
        let (name, detail, valid) = if path.is_empty() {
            (
                "尚未选择固件".to_string(),
                expected_format.to_string(),
                false,
            )
        } else {
            match std::fs::metadata(path) {
                Ok(metadata) if metadata.is_file() => (
                    self.settings.firmware_name.clone(),
                    format!("{} · {}", backend::format_bytes(metadata.len()), path),
                    true,
                ),
                Ok(_) => (
                    self.settings.firmware_name.clone(),
                    format!("路径不是文件：{}", path),
                    false,
                ),
                Err(_) => (
                    self.settings.firmware_name.clone(),
                    format!("文件不存在或无法读取：{}", path),
                    false,
                ),
            }
        };

        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_medium()
                            .text_color(muted)
                            .child("固件文件"),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("choose-firmware")
                            .outline()
                            .small()
                            .icon(IconName::FolderOpen)
                            .label("选择固件")
                            .disabled(self.flash_running)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.choose_firmware(window, cx);
                            })),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .p_2()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if valid {
                        cx.theme().border
                    } else {
                        cx.theme().warning.opacity(0.45)
                    })
                    .bg(cx.theme().muted.opacity(0.35))
                    .child(div().text_sm().font_medium().truncate().child(name))
                    .child(div().text_xs().text_color(muted).truncate().child(detail)),
            )
            .when(self.settings.wired_protocol == 0, |this| {
                this.child(field(
                    "数据分包",
                    muted,
                    Select::new(&self.packet_size_select)
                        .w_full()
                        .disabled(self.flash_running),
                ))
            })
    }

    fn render_flash_output_card(
        &self,
        title: &'static str,
        subtitle: &'static str,
        unit: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let percent = self.flash_progress.clamp(0.0, 100.0);
        let lines = self.flash_log_snapshot.clone();
        let line_count = lines.len();
        let list = if line_count == 0 {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    v_flex()
                        .items_center()
                        .gap_2()
                        .text_color(muted)
                        .child(Icon::new(IconName::Terminal).size(px(30.)))
                        .child(div().text_sm().child("烧录过程日志会实时显示在这里")),
                )
                .into_any_element()
        } else {
            uniform_list("flash-log-lines", line_count, move |range, _, _| {
                range
                    .filter_map(|index| {
                        let line = lines.get(index)?.clone();
                        Some(
                            h_flex()
                                .h(px(22.))
                                .w_full()
                                .px_2()
                                .items_center()
                                .font_family("Cascadia Mono")
                                .text_xs()
                                .child(div().flex_1().min_w_0().truncate().child(line)),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .track_scroll(&self.flash_log_scroll)
            .size_full()
            .into_any_element()
        };
        let packet_text = if self.flash_total_packets > 0 {
            format!(
                "{}/{} {}",
                self.flash_sent_packets, self.flash_total_packets, unit
            )
        } else {
            "尚未开始传输".into()
        };

        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .gap_3()
            .p_3()
            .rounded(px(12.))
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        v_flex()
                            .gap_0()
                            .child(div().text_base().font_semibold().child(title))
                            .child(div().text_xs().text_color(muted).child(subtitle)),
                    )
                    .child(div().flex_1())
                    .child(div().text_xs().text_color(muted).child(packet_text))
                    .child(
                        Button::new("clear-flash-log")
                            .ghost()
                            .small()
                            .icon(IconName::Broom)
                            .label("清空日志")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.flash_log.clear();
                                this.flash_log_snapshot = Arc::new(Vec::new());
                                cx.notify();
                            })),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded(px(9.))
                    .bg(cx.theme().muted.opacity(0.38))
                    .child(
                        h_flex()
                            .items_end()
                            .gap_3()
                            .child(
                                div()
                                    .text_size(px(29.))
                                    .font_semibold()
                                    .child(format!("{:.0}%", percent)),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .pb_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .truncate()
                                            .child(self.flash_status.clone()),
                                    )
                                    .child(
                                        Progress::new("flash-progress")
                                            .value(percent)
                                            .loading(
                                                self.flash_running && self.flash_total_packets == 0,
                                            )
                                            .w_full(),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().muted.opacity(0.25))
                    .overflow_hidden()
                    .child(list),
            )
    }

    fn render_wired_flash_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.settings.wired_protocol == 1 {
            return self.render_stm_isp_page(cx);
        }
        let muted = cx.theme().muted_foreground;
        let running = self.flash_running;
        let controls = if running {
            Button::new("stop-wired-flash")
                .danger()
                .icon(IconName::Square)
                .label("停止烧录")
                .disabled(self.flash_cancel.is_none())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.stop_flash(cx);
                }))
                .w_full()
        } else {
            Button::new("start-wired-flash")
                .primary()
                .icon(IconName::Plug)
                .label("开始有线烧录")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.start_wired_flash(cx);
                }))
                .w_full()
        };

        h_flex()
            .size_full()
            .min_h_0()
            .items_start()
            .gap_3()
            .p_4()
            .child(
                v_flex()
                    .w(px(432.))
                    .h_full()
                    .flex_shrink_0()
                    .gap_3()
                    .p_3()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().background)
                    .overflow_y_scrollbar()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                v_flex()
                                    .gap_0()
                                    .child(div().text_base().font_semibold().child("有线串口烧录"))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child("STM32 IAP · 256000 baud 默认"),
                                    ),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new("refresh-wired-ports")
                                    .ghost()
                                    .small()
                                    .icon(IconName::RefreshCw)
                                    .disabled(running)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.refresh_ports(window, cx);
                                    })),
                            ),
                    )
                    .child(field(
                        "烧录协议",
                        muted,
                        Select::new(&self.wired_protocol_select)
                            .w_full()
                            .disabled(running),
                    ))
                    .child(self.render_firmware_picker(cx))
                    .child(div().h_px().w_full().bg(cx.theme().border))
                    .child(field(
                        "烧录串口",
                        muted,
                        Select::new(&self.wired_port_select)
                            .w_full()
                            .disabled(running),
                    ))
                    .child(field(
                        "波特率",
                        muted,
                        Select::new(&self.wired_baud_select)
                            .w_full()
                            .disabled(running),
                    ))
                    .child(
                        v_flex()
                            .gap_1()
                            .p_2()
                            .rounded(px(8.))
                            .bg(cx.theme().muted.opacity(0.45))
                            .text_xs()
                            .text_color(muted)
                            .child("UART-TTL 或有线下载器对应的 COM 口")
                            .child("开始后会发送 reset / boot，并等待 BootLoader 返回 C。"),
                    )
                    .child(controls),
            )
            .child(self.render_flash_output_card(
                "有线烧录进度",
                "WHEELTEC BootLoader · CRC16-XMODEM",
                "包",
                cx,
            ))
            .into_any_element()
    }

    fn render_stm_isp_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let running = self.flash_running;
        let primary_control = if running {
            Button::new("stop-stm-isp")
                .danger()
                .icon(IconName::Square)
                .label("停止操作")
                .disabled(self.flash_cancel.is_none())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.stop_flash(cx);
                }))
                .w_full()
        } else {
            Button::new("start-stm-isp")
                .primary()
                .icon(IconName::Plug)
                .label("开始编程")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.start_wired_flash(cx);
                }))
                .w_full()
        };

        h_flex()
            .size_full()
            .min_h_0()
            .items_start()
            .gap_3()
            .p_4()
            .child(
                v_flex()
                    .w(px(432.))
                    .h_full()
                    .flex_shrink_0()
                    .gap_3()
                    .p_3()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().background)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                v_flex()
                                    .gap_0()
                                    .child(
                                        div()
                                            .text_base()
                                            .font_semibold()
                                            .child("STM32 系统 BootLoader"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child("FlyMcu V0.2188 核心功能 · USART ISP"),
                                    ),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new("refresh-stm-isp-ports")
                                    .ghost()
                                    .small()
                                    .icon(IconName::RefreshCw)
                                    .disabled(running)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.refresh_ports(window, cx);
                                    })),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_h_0()
                            .gap_3()
                            .overflow_y_scrollbar()
                            .child(field(
                                "烧录协议",
                                muted,
                                Select::new(&self.wired_protocol_select)
                                    .w_full()
                                    .disabled(running),
                            ))
                            .child(self.render_firmware_picker(cx))
                            .child(div().h_px().w_full().bg(cx.theme().border))
                            .child(field(
                                "DTR / RTS 复位与进 BootLoader 方式",
                                muted,
                                Select::new(&self.isp_reset_isp_select)
                                    .w_full()
                                    .disabled(running),
                            ))
                            .child(field(
                                "烧录串口",
                                muted,
                                Select::new(&self.wired_port_select)
                                    .w_full()
                                    .disabled(running),
                            ))
                            .child(field(
                                "波特率",
                                muted,
                                Select::new(&self.isp_baud_select)
                                    .w_full()
                                    .disabled(running),
                            ))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_4()
                                    .child(
                                        Checkbox::new("isp-verify")
                                            .label("校验")
                                            .checked(self.settings.isp_verify)
                                            .disabled(running)
                                            .on_change(cx.listener(
                                                |this, checked: &bool, _, cx| {
                                                    this.settings.isp_verify = *checked;
                                                    this.settings.save();
                                                    cx.notify();
                                                },
                                            )),
                                    )
                                    .child(
                                        Checkbox::new("isp-run-after")
                                            .label("编程后执行")
                                            .checked(self.settings.isp_run_after)
                                            .disabled(running)
                                            .on_change(cx.listener(
                                                |this, checked: &bool, _, cx| {
                                                    this.settings.isp_run_after = *checked;
                                                    this.settings.save();
                                                    cx.notify();
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                Checkbox::new("isp-write-options")
                                    .label("写入 FlyMcu 默认选项字节（STM32F1）")
                                    .checked(self.settings.isp_write_default_options)
                                    .disabled(running)
                                    .on_change(cx.listener(
                                        |this, checked: &bool, _, cx| {
                                            this.settings.isp_write_default_options = *checked;
                                            this.settings.save();
                                            cx.notify();
                                        },
                                    )),
                            )
                            .child(
                                v_flex()
                                    .gap_1()
                                    .p_2()
                                    .rounded(px(8.))
                                    .bg(cx.theme().muted.opacity(0.45))
                                    .text_xs()
                                    .text_color(muted)
                                    .child("8 数据位、偶校验、1 停止位；0x7F 自动同步")
                                    .child(
                                        "“高/低复位”表示复位有效电平，“高/低进 ISP”表示进入 BootLoader 的有效电平。",
                                    )
                                    .child(
                                        "STM32F4 检测到读保护时按 V0.2188 流程执行 0x92 恢复并全片擦除。",
                                    )
                                    .child(
                                        "先全片擦除，再按 256 字节写入；F1/F4 系统存储器，默认选项字节 RDP=A5、其余 FF。",
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("isp-chip-info")
                                    .outline()
                                    .small()
                                    .label("读器件")
                                    .disabled(running)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.start_stm_isp_chip_info(cx);
                                    })),
                            )
                            .child(
                                Button::new("isp-erase-chip")
                                    .outline()
                                    .small()
                                    .label("清芯片")
                                    .disabled(running)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.start_stm_isp_erase(cx);
                                    })),
                            )
                            .child(
                                Button::new("isp-unprotect-chip")
                                    .outline()
                                    .small()
                                    .label("解除保护")
                                    .disabled(running)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.start_stm_isp_unprotect(cx);
                                    })),
                            )
                            .child(
                                Button::new("isp-read-flash")
                                    .outline()
                                    .small()
                                    .label("读 FLASH")
                                    .disabled(running)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.start_stm_isp_read_flash(cx);
                                    })),
                            ),
                    )
                    .child(primary_control),
            )
            .child(self.render_flash_output_card(
                "STM32 ISP 进度",
                "FlyMcu V0.2188 核心兼容 · 0x7F 同步 · 8E1",
                "块",
                cx,
            ))
            .into_any_element()
    }

    fn render_wireless_flash_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let running = self.flash_running;
        let bluetooth_mode = self.settings.wireless_mode == 0;
        let controls = if running {
            Button::new("stop-wireless-flash")
                .danger()
                .icon(IconName::Square)
                .label("停止烧录")
                .disabled(self.flash_cancel.is_none())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.stop_flash(cx);
                }))
                .w_full()
        } else {
            Button::new("start-wireless-flash")
                .primary()
                .icon(if bluetooth_mode {
                    IconName::Bluetooth
                } else {
                    IconName::Plug
                })
                .label(if bluetooth_mode {
                    "开始蓝牙 SPP 烧录"
                } else {
                    "开始 Wi-Fi 烧录"
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.start_wireless_flash(cx);
                }))
                .w_full()
        };

        let channel_controls = if bluetooth_mode {
            v_flex()
                .gap_2()
                .child(field(
                    "经典蓝牙 SPP 串口",
                    muted,
                    Select::new(&self.wireless_port_select)
                        .w_full()
                        .disabled(running),
                ))
                .child(field(
                    "波特率",
                    muted,
                    Select::new(&self.wireless_baud_select)
                        .w_full()
                        .disabled(running),
                ))
                .child(field(
                    "模块名称（识别用）",
                    muted,
                    Input::new(&self.bt_name_input).w_full().disabled(running),
                ))
                .child(field(
                    "模块 MAC（可选）",
                    muted,
                    Input::new(&self.bt_mac_input).w_full().disabled(running),
                ))
                .child(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(px(8.))
                        .bg(cx.theme().muted.opacity(0.45))
                        .text_xs()
                        .text_color(muted)
                        .child("选择 Windows 已配对 SPP 的传出 / Outgoing COM")
                        .child("烧录直接复用该 COM，不再另开 RFCOMM；名称和 MAC 仅用于识别。"),
                )
                .into_any_element()
        } else {
            v_flex()
                .gap_2()
                .child(field(
                    "Wi-Fi 模块地址",
                    muted,
                    Input::new(&self.wifi_host_input).w_full().disabled(running),
                ))
                .child(field(
                    "TCP 端口",
                    muted,
                    Input::new(&self.wifi_port_input).w_full().disabled(running),
                ))
                .child(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(px(8.))
                        .bg(cx.theme().muted.opacity(0.45))
                        .text_xs()
                        .text_color(muted)
                        .child("电脑需先连接到无线模块的 Wi-Fi 网络")
                        .child("Wi-Fi 建立 TCP 后直接发送 boot，不发送 reset。"),
                )
                .into_any_element()
        };

        h_flex()
            .size_full()
            .min_h_0()
            .items_start()
            .gap_3()
            .p_4()
            .child(
                v_flex()
                    .w(px(432.))
                    .h_full()
                    .flex_shrink_0()
                    .gap_3()
                    .p_3()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().background)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                v_flex()
                                    .gap_0()
                                    .child(div().text_base().font_semibold().child("无线模块烧录"))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child("经典蓝牙 SPP 或 Wi-Fi TCP"),
                                    ),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new("refresh-wireless-ports")
                                    .ghost()
                                    .small()
                                    .icon(IconName::RefreshCw)
                                    .disabled(running)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.refresh_ports(window, cx);
                                    })),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_h_0()
                            .gap_3()
                            .overflow_y_scrollbar()
                            .child(field(
                                "无线通道",
                                muted,
                                Select::new(&self.wireless_mode_select)
                                    .w_full()
                                    .disabled(running),
                            ))
                            .child(channel_controls)
                            .child(div().h_px().w_full().bg(cx.theme().border))
                            .child(self.render_firmware_picker(cx)),
                    )
                    .child(controls),
            )
            .child(self.render_flash_output_card(
                "无线烧录进度",
                "经典蓝牙 SPP + Wi-Fi TCP · 同一 BootLoader 协议",
                "包",
                cx,
            ))
    }

    fn render_about_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let feature_card = |title: &'static str, lines: Vec<&'static str>, cx: &Context<Self>| {
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .p_3()
                .rounded(px(10.))
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().background)
                .child(div().text_sm().font_semibold().child(title))
                .children(lines.into_iter().map(|line| {
                    h_flex()
                        .items_start()
                        .gap_2()
                        .child(
                            div()
                                .mt(px(6.))
                                .size(px(5.))
                                .rounded_full()
                                .bg(cx.theme().primary)
                                .flex_shrink_0(),
                        )
                        .child(div().text_xs().text_color(muted).child(line))
                }))
        };

        v_flex()
            .size_full()
            .min_h_0()
            .gap_3()
            .p_4()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_2xl()
                            .font_semibold()
                            .child("SerialLog Studio 2.0"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child(
                                "Rust + GPUI Kit 构建的串口日志、调试与 STM32 烧录工作台",
                            ),
                    ),
            )
            .child(
                h_flex()
                    .items_start()
                    .gap_3()
                    .child(feature_card(
                        "串口调试",
                        vec![
                            "USB-TTL、UART 与经典蓝牙 SPP COM 口",
                            "逐行时间戳、空闲断行、文本 / HEX",
                            "包含、排除与正则筛选，统计和发送",
                            "定时发送、换行符、导出目录与 RAW",
                        ],
                        cx,
                    ))
                    .child(feature_card(
                        "有线烧录",
                        vec![
                            "STM32 系统 BootLoader（FlyMcu V0.2188 核心兼容）",
                            "13 种 DTR/RTS 复位与进 ISP 组合，默认 115200 8E1",
                            "HEX / BIN / S19、校验、读 FLASH 与 F4 读保护恢复",
                            "WHEELTEC IAP 128 / 1K / 2K 作为可选协议保留",
                        ],
                        cx,
                    ))
                    .child(feature_card(
                        "无线烧录",
                        vec![
                            "经典蓝牙 SPP 复用 Windows COM 口",
                            "Wi-Fi 模式通过可配置 TCP 端点连接",
                            "异步线程隔离，连接异常不阻塞界面",
                            "蓝牙通道与 Wi-Fi 通道统一日志",
                        ],
                        cx,
                    )),
            )
            .child(
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().background)
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child("兼容性与安全提示"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(
                                "有线页默认兼容 FlyMcu V0.2188 的 STM32F1/F4 系统 BootLoader 核心流程，并包含新版 F4 读保护恢复逻辑；同时保留 WHEELTEC 有线 / 无线 BootLoader。固件是否适用仍取决于开发板和 BootLoader，请先使用对应板型的官方固件验证。",
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(
                                "程序本身只使用标准 Windows 串口与 TCP 接口；最终发布物为单个 Rust 原生 EXE，不依赖 Python 解释器或额外运行库。",
                            ),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(
                        "窗口导航与页面切换采用 GPUI Kit 的 TabBar、EffectTransition、Select、Progress 等原生组件。",
                    ),
            )
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let flash_page = matches!(self.page, Page::WiredFlash | Page::WirelessFlash);
        let connected = self.active.is_some();
        let status_color = if self.flash_running {
            cx.theme().yellow
        } else if connected {
            cx.theme().green
        } else if self.opening {
            cx.theme().yellow
        } else {
            muted
        };
        let status_text = if self.flash_running {
            "正在烧录".to_string()
        } else if self.opening {
            "正在打开串口…".to_string()
        } else if let Some(active) = &self.active {
            format!("已连接 {}", active.info.port_label)
        } else {
            "未连接".to_string()
        };
        let log_name = self
            .last_info
            .as_ref()
            .and_then(|info| {
                std::path::Path::new(&info.log_path)
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
            })
            .unwrap_or_else(|| "尚未生成日志".into());
        let log_summary = if self
            .last_info
            .as_ref()
            .is_some_and(|info| info.raw_path.is_some())
        {
            format!("{} + RAW", log_name)
        } else {
            log_name
        };
        let center_status = if flash_page {
            self.flash_status.clone()
        } else {
            self.status.clone()
        };
        let metrics = if flash_page {
            let (mode_label, unit) =
                if self.page == Page::WiredFlash && self.settings.wired_protocol == 1 {
                    ("STM32 ISP", "块")
                } else {
                    ("BootLoader", "包")
                };
            if self.flash_total_packets > 0 {
                format!(
                    "{} · {}/{} {}",
                    mode_label, self.flash_sent_packets, self.flash_total_packets, unit
                )
            } else {
                format!("{} · 等待操作", mode_label)
            }
        } else {
            format!(
                "R:{}  {}  S:{}  {}",
                backend::format_bytes(self.received_bytes),
                backend::format_rate(self.rx_rate),
                backend::format_bytes(self.sent_bytes),
                backend::format_rate(self.tx_rate)
            )
        };

        h_flex()
            .h(px(30.))
            .px_3()
            .gap_3()
            .items_center()
            .border_t_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().title_bar)
            .text_xs()
            .text_color(muted)
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(div().size(px(7.)).rounded_full().bg(status_color))
                    .child(status_text),
            )
            .child(div().flex_1().min_w_0().truncate().child(center_status))
            .child(metrics)
            .when(!flash_page, |this| {
                this.child(div().max_w(px(260.)).truncate().child(log_summary))
            })
    }
}

impl Render for SerialLogApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = v_flex()
            .size_full()
            .bg(cx.theme().muted)
            .text_color(cx.theme().foreground)
            .child(self.render_title_bar(cx));
        if self.error.is_some() {
            root = root.child(self.render_error_banner(cx));
        }
        let page = match self.page {
            Page::Debug => self.render_debug_page(cx).into_any_element(),
            Page::WiredFlash => self.render_wired_flash_page(cx).into_any_element(),
            Page::WirelessFlash => self.render_wireless_flash_page(cx).into_any_element(),
            Page::About => self.render_about_page(cx).into_any_element(),
        };
        let animated_page = EffectTransition::new(Duration::from_millis(220))
            .slide_y(px(6.), px(0.))
            .fade(0.0, 1.0)
            .apply(
                v_flex().size_full().min_h_0().child(page),
                ("page-transition", self.page_epoch),
            );
        root.child(self.render_nav_bar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(animated_page),
            )
            .child(self.render_status_bar(cx))
    }
}

fn field(label: &'static str, muted: Hsla, control: impl IntoElement) -> impl IntoElement {
    v_flex()
        .gap_1()
        .min_w_0()
        .child(div().text_xs().text_color(muted).child(label))
        .child(control)
}

fn push_history(history: &mut VecDeque<f64>, value: f64) {
    if history.len() >= 60 {
        history.pop_front();
    }
    history.push_back(value.max(0.0));
}

fn ports_present(labels: &[String]) -> bool {
    !labels.is_empty() && !labels[0].starts_with("未发现串口")
}

fn apply_brand_theme(cx: &mut App) {
    let primary: Hsla = gpui_kit::rgb(0x0067c0).into();
    let hover: Hsla = gpui_kit::rgb(0x005aa7).into();
    let active: Hsla = gpui_kit::rgb(0x004f93).into();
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
    });
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            let mut window_options = TitleBar::window_options();
            if let Some(titlebar) = window_options.titlebar.as_mut() {
                titlebar.title = Some("SerialLog Studio".into());
            }
            window_options.window_bounds =
                Some(WindowBounds::centered(None, size(px(1280.), px(820.)), cx));
            window_options.window_min_size = Some(size(px(1040.), px(680.)));
            gpui_kit::open_window(window_options, cx, |window, cx| {
                cx.new(|cx| SerialLogApp::new(window, cx))
            })
            .detach_and_log_err(cx);
        });
}

#[cfg(test)]
mod tests {
    use super::{wired_protocol_label_index, wired_protocol_value};

    #[test]
    fn flymcu_protocol_setting_and_display_index_are_consistent() {
        assert_eq!(
            wired_protocol_value("STM32 系统 BootLoader（FlyMcu 兼容）"),
            1
        );
        assert_eq!(wired_protocol_label_index(1), 0);
        assert_eq!(wired_protocol_value("WHEELTEC BootLoader / IAP"), 0);
        assert_eq!(wired_protocol_label_index(0), 1);
    }
}
