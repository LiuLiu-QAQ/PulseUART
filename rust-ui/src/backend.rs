use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{Local, SecondsFormat};
use encoding_rs::GBK;
use regex::{Regex, RegexBuilder};
use serialport::{DataBits, FlowControl, Parity, SerialPort, SerialPortType, StopBits};

use crate::model::{DisplayMode, Encoding, FilterMode, FlowOpt, ParityOpt, StopOpt};

#[derive(Clone, Debug)]
pub struct DisplayEntry {
    pub timestamp: String,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct PortInfo {
    pub name: String,
    pub label: String,
}

pub fn list_ports() -> Vec<PortInfo> {
    serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|port| {
            let description = match &port.port_type {
                SerialPortType::UsbPort(info) => info
                    .product
                    .clone()
                    .or_else(|| info.manufacturer.clone())
                    .unwrap_or_else(|| "USB 串口".into()),
                SerialPortType::BluetoothPort => "经典蓝牙 SPP".into(),
                SerialPortType::PciPort => "PCI 串口".into(),
                _ => "串口".into(),
            };
            PortInfo {
                label: format!("{} — {}", port.port_name, description),
                name: port.port_name,
            }
        })
        .collect()
}

#[derive(Clone)]
pub struct CompiledFilter {
    mode: FilterMode,
    terms: Vec<String>,
    case_sensitive: bool,
    regex: Option<Regex>,
}

impl CompiledFilter {
    pub fn compile(
        mode: FilterMode,
        pattern: &str,
        case_sensitive: bool,
    ) -> Result<Option<Self>, String> {
        if pattern.is_empty() {
            return Ok(None);
        }
        if matches!(mode, FilterMode::Regex) {
            let regex = RegexBuilder::new(pattern)
                .case_insensitive(!case_sensitive)
                .build()
                .map_err(|_| "正则表达式语法错误".to_string())?;
            return Ok(Some(Self {
                mode,
                terms: Vec::new(),
                case_sensitive,
                regex: Some(regex),
            }));
        }

        let terms: Vec<String> = pattern
            .split('|')
            .map(str::trim)
            .filter(|term| !term.is_empty())
            .map(|term| {
                if case_sensitive {
                    term.to_string()
                } else {
                    term.to_lowercase()
                }
            })
            .collect();
        if terms.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            mode,
            terms,
            case_sensitive,
            regex: None,
        }))
    }

    pub fn matches(&self, message: &str) -> bool {
        if let Some(regex) = &self.regex {
            return regex.is_match(message);
        }
        let haystack = if self.case_sensitive {
            message.to_string()
        } else {
            message.to_lowercase()
        };
        let found = self.terms.iter().any(|term| haystack.contains(term));
        match self.mode {
            FilterMode::Include => found,
            FilterMode::Exclude => !found,
            FilterMode::Regex => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SessionRequest {
    pub session_id: u64,
    pub port_name: String,
    pub port_label: String,
    pub baud: u32,
    pub data_bits: u8,
    pub parity: ParityOpt,
    pub stop_bits: StopOpt,
    pub flow: FlowOpt,
    pub encoding: Encoding,
    pub mode: DisplayMode,
    pub idle_ms: u64,
    pub save_raw: bool,
    pub export_dir: String,
}

#[derive(Clone, Debug)]
pub struct SessionInfo {
    pub session_id: u64,
    pub port_label: String,
    pub log_path: String,
    pub raw_path: Option<String>,
    pub serial_summary: String,
}

#[derive(Clone, Debug)]
pub struct SessionControl {
    pub stop: Arc<AtomicBool>,
    pub send_tx: SyncSender<Vec<u8>>,
}

impl SessionControl {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn try_send(&self, payload: Vec<u8>) -> Result<(), String> {
        match self.send_tx.try_send(payload) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err("发送队列已满：设备可能未就绪或流控阻塞。".into()),
            Err(TrySendError::Disconnected(_)) => Err("串口发送通道已关闭。".into()),
        }
    }
}

#[derive(Clone, Debug)]
pub enum BackendEvent {
    Opened {
        info: SessionInfo,
        control: SessionControl,
    },
    OpenFailed {
        session_id: u64,
        error: String,
    },
    Entries {
        session_id: u64,
        entries: Vec<DisplayEntry>,
        total_bytes: u64,
        total_entries: u64,
    },
    ReadError {
        session_id: u64,
        error: String,
    },
    Sent {
        session_id: u64,
        bytes: u64,
    },
    SendError {
        session_id: u64,
        error: String,
    },
    Closed {
        session_id: u64,
        total_bytes: u64,
        total_entries: u64,
    },
}

pub fn open_session_async(
    request: SessionRequest,
    events: Sender<BackendEvent>,
) -> Arc<AtomicBool> {
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_for_thread = cancel.clone();
    thread::spawn(move || {
        let session_id = request.session_id;
        let events_for_result = events.clone();
        if let Err(error) = open_and_start(request, events, cancel_for_thread) {
            // The caller may already be disconnected while the driver was still
            // opening the wrong Bluetooth direction. Such a late result is ignored
            // by the view because its pending session id no longer matches.
            let _ = events_for_result.send(BackendEvent::OpenFailed { session_id, error });
        }
    });
    cancel
}

fn open_and_start(
    request: SessionRequest,
    events: Sender<BackendEvent>,
    cancel: Arc<AtomicBool>,
) -> Result<(), String> {
    let session_id = request.session_id;
    let port = serialport::new(&request.port_name, request.baud)
        .data_bits(to_data_bits(request.data_bits))
        .parity(match request.parity {
            ParityOpt::None => Parity::None,
            ParityOpt::Odd => Parity::Odd,
            ParityOpt::Even => Parity::Even,
        })
        .stop_bits(match request.stop_bits {
            StopOpt::One => StopBits::One,
            StopOpt::Two => StopBits::Two,
        })
        .flow_control(match request.flow {
            FlowOpt::None => FlowControl::None,
            FlowOpt::Hardware => FlowControl::Hardware,
            FlowOpt::Software => FlowControl::Software,
        })
        .timeout(Duration::from_millis(250))
        .open()
        .map_err(|error| {
            format!(
                "无法打开 {}：{}\n经典蓝牙 SPP 请优先选择“传出 / Outgoing”端口，不要同时打开传入和传出。",
                request.port_label, error
            )
        })?;

    if cancel.load(Ordering::Relaxed) {
        return Ok(());
    }

    let writer_port = port
        .try_clone()
        .map_err(|error| format!("无法创建发送通道：{}", error))?;

    let started = Local::now();
    let stem = format!("{}", make_base_name(&request.port_name, started));
    let (log_path, raw_path, log_file, raw_file) =
        create_log_files(&request.export_dir, &stem, request.save_raw)?;

    let serial_summary = format!(
        "{} {}{}{} | Flow: {}",
        request.baud,
        request.data_bits,
        match request.parity {
            ParityOpt::None => "N",
            ParityOpt::Odd => "O",
            ParityOpt::Even => "E",
        },
        request.stop_bits.label(),
        match request.flow {
            FlowOpt::None => "None",
            FlowOpt::Hardware => "RTS/CTS",
            FlowOpt::Software => "XON/XOFF",
        }
    );
    let started_iso = started.to_rfc3339_opts(SecondsFormat::Millis, false);
    let raw_name = raw_path
        .as_ref()
        .and_then(|path| std::path::Path::new(path).file_name())
        .map(|name| name.to_string_lossy().to_string());
    let header = build_log_header(
        &started_iso,
        &request.port_label,
        &serial_summary,
        request.encoding,
        request.mode,
        request.idle_ms,
        raw_name.as_deref(),
    );

    let mut log_file = log_file;
    if let Err(error) = log_file
        .write_all(&[0xEF, 0xBB, 0xBF])
        .and_then(|_| log_file.write_all(header.as_bytes()))
    {
        return Err(format!("无法写入日志头：{}", error));
    }

    let stop = Arc::new(AtomicBool::new(false));
    let (send_tx, send_rx) = mpsc::sync_channel::<Vec<u8>>(8);
    let info = SessionInfo {
        session_id,
        port_label: request.port_label.clone(),
        log_path: log_path.to_string_lossy().to_string(),
        raw_path: raw_path.map(|path| path.to_string_lossy().to_string()),
        serial_summary,
    };
    let control = SessionControl {
        stop: stop.clone(),
        send_tx,
    };
    let _ = events.send(BackendEvent::Opened {
        info: info.clone(),
        control: control.clone(),
    });

    let reader_events = events.clone();
    let reader_stop = stop.clone();
    let reader_request = request.clone();
    thread::spawn(move || {
        reader_loop(
            port,
            log_file,
            raw_file,
            reader_request,
            reader_stop,
            reader_events,
        );
    });

    let writer_events = events;
    let writer_stop = stop;
    thread::spawn(move || {
        writer_loop(
            writer_port,
            send_rx,
            writer_stop,
            writer_events,
            session_id,
            request.baud,
        );
    });
    Ok(())
}

fn to_data_bits(value: u8) -> DataBits {
    match value {
        5 => DataBits::Five,
        6 => DataBits::Six,
        7 => DataBits::Seven,
        _ => DataBits::Eight,
    }
}

fn make_base_name(port_name: &str, time: chrono::DateTime<Local>) -> String {
    let compact = time.format("%Y%m%d_%H%M%S_%3f").to_string();
    let port = port_name.replace('\\', "").replace('.', "");
    format!("{}_{}", port, compact)
}

fn create_log_files(
    directory: &str,
    stem: &str,
    save_raw: bool,
) -> Result<(PathBuf, Option<PathBuf>, File, Option<File>), String> {
    let directory = PathBuf::from(directory);
    fs::create_dir_all(&directory).map_err(|error| format!("无法创建导出目录：{}", error))?;

    for suffix in 1..=999 {
        let name = if suffix == 1 {
            stem.to_string()
        } else {
            format!("{}_{}", stem, suffix)
        };
        let log_path = directory.join(format!("{}.log", name));
        let raw_path = directory.join(format!("{}.bin", name));
        let Ok(log_file) = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&log_path)
        else {
            continue;
        };
        if save_raw {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&raw_path)
            {
                Ok(raw_file) => {
                    return Ok((log_path, Some(raw_path), log_file, Some(raw_file)));
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let _ = fs::remove_file(&log_path);
                    continue;
                }
                Err(error) => return Err(format!("无法创建原始数据文件：{}", error)),
            }
        }
        return Ok((log_path, None, log_file, None));
    }
    Err("导出目录中同名日志过多。".into())
}

fn build_log_header(
    started_iso: &str,
    port_label: &str,
    serial_summary: &str,
    encoding: Encoding,
    mode: DisplayMode,
    idle_ms: u64,
    raw_file: Option<&str>,
) -> String {
    let mut header = String::new();
    header.push_str("# SerialLog Studio 2.0.0\r\n");
    header.push_str(&format!("# Started: {}\r\n", started_iso));
    header.push_str(&format!("# Port: {}\r\n", port_label));
    header.push_str(&format!(
        "# Serial: {} | Encoding: {} | Mode: {}\r\n",
        serial_summary,
        encoding.label(),
        match mode {
            DisplayMode::Text => "Text",
            DisplayMode::Hex => "Hex",
        }
    ));
    match raw_file {
        Some(name) => header.push_str(&format!("# Raw capture: {}\r\n", name)),
        None => header.push_str("# Raw capture: disabled\r\n"),
    }
    header.push_str("# Format: [YYYY-MM-DD HH:MM:SS.mmm] message\r\n");
    header.push_str(&format!(
        "# Idle flush: {} ms (lines without CR/LF)\r\n",
        idle_ms
    ));
    header
}

fn timestamp_now() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string()
}

fn iso_now() -> String {
    Local::now().to_rfc3339_opts(SecondsFormat::Millis, false)
}

struct LineAssembler {
    buffer: Vec<u8>,
    previous_was_cr: bool,
    max_bytes: usize,
}

impl LineAssembler {
    fn new() -> Self {
        Self {
            buffer: Vec::new(),
            previous_was_cr: false,
            max_bytes: 64 * 1024,
        }
    }

    fn feed(&mut self, data: &[u8], mut emit: impl FnMut(&[u8])) {
        for &byte in data {
            match byte {
                b'\r' => {
                    if !self.buffer.is_empty() {
                        emit(&self.buffer);
                    }
                    self.buffer.clear();
                    self.previous_was_cr = true;
                }
                b'\n' => {
                    if self.previous_was_cr {
                        self.previous_was_cr = false;
                    } else {
                        if !self.buffer.is_empty() {
                            emit(&self.buffer);
                        }
                        self.buffer.clear();
                    }
                }
                _ => {
                    self.previous_was_cr = false;
                    self.buffer.push(byte);
                    if self.buffer.len() >= self.max_bytes {
                        emit(&self.buffer);
                        self.buffer.clear();
                    }
                }
            }
        }
    }

    fn flush(&mut self, mut emit: impl FnMut(&[u8])) {
        if !self.buffer.is_empty() {
            emit(&self.buffer);
        }
        self.buffer.clear();
        self.previous_was_cr = false;
    }

    fn has_pending(&self) -> bool {
        !self.buffer.is_empty()
    }
}

struct HexDumper {
    buffer: Vec<u8>,
    offset: u64,
}

impl HexDumper {
    fn new() -> Self {
        Self {
            buffer: Vec::new(),
            offset: 0,
        }
    }

    fn feed(&mut self, data: &[u8], mut emit: impl FnMut(u64, &[u8])) {
        self.buffer.extend_from_slice(data);
        while self.buffer.len() >= 16 {
            emit(self.offset, &self.buffer[..16]);
            self.offset += 16;
            self.buffer.drain(..16);
        }
    }

    fn flush(&mut self, mut emit: impl FnMut(u64, &[u8])) {
        if !self.buffer.is_empty() {
            emit(self.offset, &self.buffer);
            self.offset += self.buffer.len() as u64;
            self.buffer.clear();
        }
    }

    fn has_pending(&self) -> bool {
        !self.buffer.is_empty()
    }
}

fn sanitize_text(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut output = String::with_capacity(input.len());
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '\u{FEFF}' {
            index += 1;
            continue;
        }
        if ch == '\u{1B}' {
            if index + 1 < chars.len() && chars[index + 1] == '[' {
                index += 2;
                while index < chars.len() && !(chars[index] >= '@' && chars[index] <= '~') {
                    index += 1;
                }
                if index < chars.len() {
                    index += 1;
                }
                continue;
            }
            if index + 1 < chars.len() && chars[index + 1] == ']' {
                index += 2;
                while index < chars.len() {
                    if chars[index] == '\u{7}' {
                        index += 1;
                        break;
                    }
                    if chars[index] == '\u{1B}'
                        && index + 1 < chars.len()
                        && chars[index + 1] == '\\'
                    {
                        index += 2;
                        break;
                    }
                    index += 1;
                }
                continue;
            }
            index += 1;
            continue;
        }
        if ch == '\t' {
            output.push(ch);
            index += 1;
            continue;
        }
        let code = ch as u32;
        if code < 0x20 || code == 0x7f {
            output.push_str(&format!("\\x{:02X}", code));
        } else if (0x80..=0x9f).contains(&code) {
            output.push_str(&format!("\\u{:04X}", code));
        } else {
            output.push(ch);
        }
        index += 1;
    }
    output
}

fn decode_line(raw: &[u8], encoding: Encoding) -> String {
    match encoding {
        Encoding::Utf8 => String::from_utf8_lossy(raw).to_string(),
        Encoding::Gbk => {
            let (text, _, _) = GBK.decode(raw);
            text.to_string()
        }
    }
}

fn hex_message(offset: u64, data: &[u8]) -> String {
    let mut output = format!("{:08X}  ", offset);
    for index in 0..16 {
        if let Some(byte) = data.get(index) {
            output.push_str(&format!("{:02X}", byte));
        } else {
            output.push_str("  ");
        }
        if index != 15 {
            output.push(' ');
        }
    }
    output.push_str("  |");
    for &byte in data {
        output.push(if (0x20..=0x7e).contains(&byte) {
            byte as char
        } else {
            '.'
        });
    }
    output.push('|');
    output
}

fn append_entry(
    log_file: &mut File,
    pending: &mut Vec<DisplayEntry>,
    total_entries: &mut u64,
    timestamp: String,
    message: String,
) {
    let _ = write!(log_file, "[{}] {}\r\n", timestamp, message);
    *total_entries += 1;
    pending.push(DisplayEntry { timestamp, message });
}

fn append_text_line(
    log_file: &mut File,
    pending: &mut Vec<DisplayEntry>,
    total_entries: &mut u64,
    encoding: Encoding,
    raw_line: &[u8],
) {
    let sanitized = sanitize_text(&decode_line(raw_line, encoding));
    if sanitized.is_empty() {
        return;
    }
    append_entry(log_file, pending, total_entries, timestamp_now(), sanitized);
}

fn append_hex_line(
    log_file: &mut File,
    pending: &mut Vec<DisplayEntry>,
    total_entries: &mut u64,
    offset: u64,
    data: &[u8],
) {
    append_entry(
        log_file,
        pending,
        total_entries,
        timestamp_now(),
        hex_message(offset, data),
    );
}

fn send_entries(
    events: &Sender<BackendEvent>,
    session_id: u64,
    pending: &mut Vec<DisplayEntry>,
    total_bytes: u64,
    total_entries: u64,
) {
    if pending.is_empty() {
        return;
    }
    let batch = std::mem::take(pending);
    let _ = events.send(BackendEvent::Entries {
        session_id,
        entries: batch,
        total_bytes,
        total_entries,
    });
}

fn reader_loop(
    mut port: Box<dyn SerialPort>,
    mut log_file: File,
    mut raw_file: Option<File>,
    request: SessionRequest,
    stop: Arc<AtomicBool>,
    events: Sender<BackendEvent>,
) {
    let mut line_assembler = LineAssembler::new();
    let mut hex_dumper = HexDumper::new();
    let mut buffer = [0u8; 8192];
    let mut pending_entries: Vec<DisplayEntry> = Vec::new();
    let mut total_bytes = 0u64;
    let mut total_entries = 0u64;
    let mut last_received = Instant::now();
    let mut read_failed: Option<String> = None;

    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match port.read(&mut buffer) {
            Ok(count) if count > 0 => {
                last_received = Instant::now();
                total_bytes += count as u64;
                let data = &buffer[..count];
                if let Some(raw) = raw_file.as_mut() {
                    let _ = raw.write_all(data);
                }
                match request.mode {
                    DisplayMode::Text => line_assembler.feed(data, |line| {
                        append_text_line(
                            &mut log_file,
                            &mut pending_entries,
                            &mut total_entries,
                            request.encoding,
                            line,
                        );
                    }),
                    DisplayMode::Hex => hex_dumper.feed(data, |offset, bytes| {
                        append_hex_line(
                            &mut log_file,
                            &mut pending_entries,
                            &mut total_entries,
                            offset,
                            bytes,
                        );
                    }),
                }
                send_entries(
                    &events,
                    request.session_id,
                    &mut pending_entries,
                    total_bytes,
                    total_entries,
                );
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {}
            Err(error) => {
                read_failed = Some(format!("串口读取失败：{}", error));
                break;
            }
        }

        if last_received.elapsed() >= Duration::from_millis(request.idle_ms) {
            match request.mode {
                DisplayMode::Text => {
                    if line_assembler.has_pending() {
                        line_assembler.flush(|line| {
                            append_text_line(
                                &mut log_file,
                                &mut pending_entries,
                                &mut total_entries,
                                request.encoding,
                                line,
                            );
                        });
                    }
                }
                DisplayMode::Hex => {
                    if hex_dumper.has_pending() {
                        hex_dumper.flush(|offset, bytes| {
                            append_hex_line(
                                &mut log_file,
                                &mut pending_entries,
                                &mut total_entries,
                                offset,
                                bytes,
                            );
                        });
                    }
                }
            }
            send_entries(
                &events,
                request.session_id,
                &mut pending_entries,
                total_bytes,
                total_entries,
            );
        }
    }

    match request.mode {
        DisplayMode::Text => line_assembler.flush(|line| {
            append_text_line(
                &mut log_file,
                &mut pending_entries,
                &mut total_entries,
                request.encoding,
                line,
            );
        }),
        DisplayMode::Hex => hex_dumper.flush(|offset, bytes| {
            append_hex_line(
                &mut log_file,
                &mut pending_entries,
                &mut total_entries,
                offset,
                bytes,
            );
        }),
    }
    send_entries(
        &events,
        request.session_id,
        &mut pending_entries,
        total_bytes,
        total_entries,
    );

    let _ = writeln!(log_file, "# Ended: {}", iso_now());
    let _ = writeln!(
        log_file,
        "# Received: {} bytes | {} log entries",
        total_bytes, total_entries
    );
    let _ = log_file.flush();
    let _ = log_file.sync_all();
    if let Some(raw) = raw_file.as_mut() {
        let _ = raw.flush();
        let _ = raw.sync_all();
    }

    if let Some(error) = read_failed {
        let _ = events.send(BackendEvent::ReadError {
            session_id: request.session_id,
            error,
        });
    }
    let _ = events.send(BackendEvent::Closed {
        session_id: request.session_id,
        total_bytes,
        total_entries,
    });
}

fn writer_loop(
    mut port: Box<dyn SerialPort>,
    receiver: Receiver<Vec<u8>>,
    stop: Arc<AtomicBool>,
    events: Sender<BackendEvent>,
    session_id: u64,
    baud: u32,
) {
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(payload) => match write_payload(&mut port, &payload, baud, &stop) {
                Ok(()) => {
                    let _ = events.send(BackendEvent::Sent {
                        session_id,
                        bytes: payload.len() as u64,
                    });
                }
                Err(error) => {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let _ = events.send(BackendEvent::SendError { session_id, error });
                }
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn write_payload(
    port: &mut Box<dyn SerialPort>,
    payload: &[u8],
    baud: u32,
    stop: &AtomicBool,
) -> Result<(), String> {
    let chunk_limit = (baud / 40).clamp(8, 512) as usize;
    let mut offset = 0usize;
    while offset < payload.len() {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let end = (offset + chunk_limit).min(payload.len());
        let mut chunk_offset = offset;
        while chunk_offset < end {
            match port.write(&payload[chunk_offset..end]) {
                Ok(0) => return Err("发送超时：设备未接收数据。".into()),
                Ok(written) => chunk_offset += written,
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                    return Err("发送超时：设备可能未就绪或流控阻塞。".into());
                }
                Err(error) => return Err(format!("发送失败：{}", error)),
            }
        }
        offset = end;
    }
    Ok(())
}

pub fn build_send_payload(
    input: &str,
    encoding: Encoding,
    hex_mode: bool,
    newline: crate::model::SendNewline,
) -> Result<Vec<u8>, String> {
    let mut bytes = if hex_mode {
        parse_hex_bytes(input)?
    } else {
        match encoding {
            Encoding::Utf8 => input.as_bytes().to_vec(),
            Encoding::Gbk => {
                let (encoded, _, _) = GBK.encode(input);
                encoded.into_owned()
            }
        }
    };
    match newline {
        crate::model::SendNewline::None => {}
        crate::model::SendNewline::CrLf => bytes.extend_from_slice(b"\r\n"),
        crate::model::SendNewline::Lf => bytes.push(b'\n'),
        crate::model::SendNewline::Cr => bytes.push(b'\r'),
    }
    if bytes.is_empty() {
        return Err("发送内容为空。".into());
    }
    Ok(bytes)
}

fn parse_hex_bytes(text: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut high: Option<u8> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        if ch.is_whitespace() || matches!(ch, ',' | ';' | ':' | '-' | '_') {
            if high.is_some() {
                return Err("HEX 数据必须由完整字节组成（每字节两位十六进制）。".into());
            }
            continue;
        }
        if ch == '0'
            && chars
                .peek()
                .is_some_and(|(_, next)| *next == 'x' || *next == 'X')
        {
            if high.is_some() {
                return Err("HEX 数据必须由完整字节组成（每字节两位十六进制）。".into());
            }
            chars.next();
            continue;
        }
        let Some(value) = ch.to_digit(16) else {
            return Err(format!(
                "HEX 数据包含非法字符“{}”（位置 {}）。",
                ch,
                index + 1
            ));
        };
        let value = value as u8;
        if let Some(high_nibble) = high.take() {
            bytes.push((high_nibble << 4) | value);
        } else {
            high = Some(value);
        }
    }
    if high.is_some() {
        return Err("HEX 数据必须由完整字节组成（每字节两位十六进制）。".into());
    }
    Ok(bytes)
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

pub fn format_rate(bytes_per_second: f64) -> String {
    if bytes_per_second < 1024.0 {
        format!("{:.0} B/s", bytes_per_second.max(0.0))
    } else if bytes_per_second < 1024.0 * 1024.0 {
        format!("{:.1} KB/s", bytes_per_second / 1024.0)
    } else {
        format!("{:.2} MB/s", bytes_per_second / (1024.0 * 1024.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Encoding, FilterMode, SendNewline};

    #[test]
    fn filter_supports_include_exclude_regex_and_case() {
        let include = CompiledFilter::compile(FilterMode::Include, "SENSOR|TEMP", false)
            .unwrap()
            .unwrap();
        assert!(include.matches("[sensor] temp=24.6"));
        assert!(include.matches("TEMP: 25"));
        assert!(!include.matches("[WIFI] rssi=-60"));

        let exclude = CompiledFilter::compile(FilterMode::Exclude, "DEBUG|HEARTBEAT", false)
            .unwrap()
            .unwrap();
        assert!(!exclude.matches("debug: tick"));
        assert!(exclude.matches("[SENSOR] temp=24.6"));

        let regex = CompiledFilter::compile(FilterMode::Regex, r"^\[(WARN|ERROR)\]", true)
            .unwrap()
            .unwrap();
        assert!(regex.matches("[WARN] low battery"));
        assert!(!regex.matches("[warn] low battery"));
        assert!(CompiledFilter::compile(FilterMode::Regex, "[", false).is_err());
    }

    #[test]
    fn send_payload_appends_newline_and_validates_hex() {
        let payload = build_send_payload("AT", Encoding::Utf8, false, SendNewline::CrLf).unwrap();
        assert_eq!(payload, b"AT\r\n");
        assert_eq!(
            build_send_payload("", Encoding::Utf8, false, SendNewline::Lf).unwrap(),
            b"\n"
        );
        assert!(build_send_payload("", Encoding::Utf8, false, SendNewline::None).is_err());
        assert_eq!(
            build_send_payload("AA bb, 0x0C\nFF", Encoding::Utf8, true, SendNewline::None,)
                .unwrap(),
            vec![0xAA, 0xBB, 0x0C, 0xFF]
        );
        assert!(build_send_payload("AA GG", Encoding::Utf8, true, SendNewline::None).is_err());
        assert!(build_send_payload("A", Encoding::Utf8, true, SendNewline::None).is_err());
    }

    #[test]
    fn text_sanitizer_removes_ansi_and_escapes_controls() {
        let dirty = "\u{feff}\u{1b}[31mError\u{1b}[0m\t\u{1}\u{7f}\u{1b}]0;title\u{7}!";
        assert_eq!(sanitize_text(dirty), "Error\t\\x01\\x7F!");
    }

    #[test]
    fn line_assembler_handles_split_crlf_and_flush() {
        let mut assembler = LineAssembler::new();
        let mut lines = Vec::new();
        let mut collect = |line: &[u8]| {
            lines.push(String::from_utf8_lossy(line).to_string());
        };
        assembler.feed(b"alpha\r", &mut collect);
        assembler.feed(b"\nbeta\ngamma\r", &mut collect);
        assembler.flush(&mut collect);
        assert_eq!(lines, vec!["alpha", "beta", "gamma"]);
    }

    #[test]
    fn hex_formatter_uses_16_bytes_per_row() {
        let line = hex_message(0x10, &[0x41, 0x00, 0x7F, 0xFF]);
        assert!(line.starts_with("00000010  41 00 7F FF"));
        assert!(line.ends_with("|A...|"));
    }
}
