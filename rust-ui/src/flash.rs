use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

use chrono::Local;
use serialport::{DataBits, FlowControl, Parity, SerialPort, StopBits};

const SOH: u8 = 0x01;
const STX: u8 = 0x02;
const SHX: u8 = 0x03;
const EOT: u8 = 0x04;
const ACK: u8 = 0x06;
const NAK: u8 = 0x15;
const HAND_C: u8 = 0x43;
const RESET_SUCCESS: u8 = 0xEE;
const WRITE_FLASH_ERROR: u8 = 0x55;
const BIN_OVER_FLASH: u8 = 0x66;
const BIN_NAME_OVER: u8 = 0x77;
const ERASE_FLASH_ERROR: u8 = 0x88;
const GET_ZERO_BIN: u8 = 0x99;
const PACK_CRC_ERROR: u8 = 0xAA;
const MAX_PACKET_RETRIES: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FlashPacketSize {
    K128,
    K1,
    #[default]
    K2,
}

impl FlashPacketSize {
    pub fn label(self) -> &'static str {
        match self {
            Self::K128 => "128 bytes",
            Self::K1 => "1K",
            Self::K2 => "2K",
        }
    }

    pub fn chunk_size(self) -> usize {
        match self {
            Self::K128 => 128,
            Self::K1 => 1024,
            Self::K2 => 2048,
        }
    }
}

#[derive(Clone, Debug)]
pub enum FlashTransport {
    Serial { port_name: String, baud: u32 },
    Tcp { host: String, port: u16 },
}

#[derive(Clone, Debug)]
pub struct FlashRequest {
    pub transport: FlashTransport,
    pub firmware_path: String,
    pub firmware_name: String,
    pub packet_size: FlashPacketSize,
    pub send_reset: bool,
    pub reset_timeout_secs: u64,
}

#[derive(Clone, Debug)]
pub enum FlashEvent {
    Log(String),
    Progress {
        percent: f32,
        sent_packets: usize,
        total_packets: usize,
        bytes_done: usize,
        bytes_total: usize,
    },
    OptionBytesRead {
        family: String,
        model: String,
        pid: u16,
        rdp: u8,
        bytes: Vec<u8>,
    },
    Finished {
        success: bool,
        message: String,
    },
}

pub fn spawn_flash(request: FlashRequest, events: Sender<FlashEvent>) -> Arc<AtomicBool> {
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_for_thread = cancel.clone();
    thread::spawn(move || {
        let result = run_flash(&request, &events, &cancel_for_thread);
        let (success, message) = match result {
            Ok(message) => (true, message),
            Err(error) => (false, error),
        };
        let _ = events.send(FlashEvent::Finished { success, message });
    });
    cancel
}

fn log(events: &Sender<FlashEvent>, message: impl Into<String>) {
    let text = format!("[{}] {}", Local::now().format("%H:%M:%S"), message.into());
    let _ = events.send(FlashEvent::Log(text));
}

fn run_flash(
    request: &FlashRequest,
    events: &Sender<FlashEvent>,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let data =
        fs::read(&request.firmware_path).map_err(|error| format!("无法读取固件文件：{}", error))?;
    if data.is_empty() {
        return Err("固件大小为 0 字节。".into());
    }
    let name = normalize_firmware_name(&request.firmware_name, events);
    if name.len() > 50 {
        return Err("固件名称超过 50 个 ASCII 字符。".into());
    }

    log(events, "开始连接烧录通道…");
    let mut link = Link::connect(request, cancel)?;
    log(events, "烧录通道已连接。");

    if request.send_reset {
        log(events, "发送 reset，等待 STM32 复位响应…");
        link.write_all_bytes(b"reset", cancel)?;
        if !wait_for_specific(
            &mut link,
            RESET_SUCCESS,
            Duration::from_secs(request.reset_timeout_secs.max(1)),
            cancel,
        )? {
            return Err(
                "未收到 STM32 复位成功响应。请确认设备已运行带复位指令的 APP，或先手动复位设备。"
                    .into(),
            );
        }
        log(events, "STM32 复位成功。");
    }

    log(events, "发送 boot，等待 BootLoader 握手…");
    link.write_all_bytes(b"boot", cancel)?;
    if !wait_for_specific(&mut link, HAND_C, Duration::from_secs(3), cancel)? {
        return Err(
            "BootLoader 未返回握手字符 C。请确认设备已进入兼容的 BootLoader（如 WHEELTEC IAP）且串口参数正确。"
                .into(),
        );
    }
    log(events, "已进入 BootLoader，开始发送固件信息。");

    let header = make_header_packet(&name, data.len())?;
    send_header(&mut link, &header, events, cancel)?;

    let packet_size = request.packet_size;
    let chunk_size = packet_size.chunk_size();
    let total_packets = data.len().div_ceil(chunk_size);
    let started = Instant::now();
    let mut total_retries = 0usize;
    log(
        events,
        format!(
            "固件：{}，{} 字节，分包：{}，共 {} 包。",
            name,
            data.len(),
            packet_size.label(),
            total_packets
        ),
    );

    for index in 0..total_packets {
        if cancel.load(Ordering::Relaxed) {
            return Err("烧录已被强制停止。".into());
        }
        let offset = index * chunk_size;
        let packet = make_data_packet(&data, offset, packet_size, index)?;
        let mut retries = 0usize;
        loop {
            link.write_all_bytes(&packet, cancel)?;
            match wait_for_response(&mut link, Duration::from_secs(10), cancel)? {
                Some(ACK) => break,
                Some(NAK) | Some(PACK_CRC_ERROR) => {
                    retries += 1;
                    total_retries += 1;
                    if retries > MAX_PACKET_RETRIES {
                        return Err(format!(
                            "第 {} 包连续 {} 次未被 STM32 接收，烧录停止。",
                            index + 1,
                            retries
                        ));
                    }
                    log(events, format!("第 {} 包被 NAK，正在重发…", index + 1));
                    link.clear_input();
                }
                Some(code) => return Err(response_message(code)),
                None => {
                    retries += 1;
                    total_retries += 1;
                    if retries > 3 {
                        return Err(format!("第 {} 包等待 ACK 超时，烧录停止。", index + 1));
                    }
                    log(events, format!("第 {} 包响应超时，正在重发…", index + 1));
                    link.clear_input();
                }
            }
        }
        let percent = ((index + 1) as f32 / total_packets as f32 * 100.0).min(100.0);
        let bytes_done = (offset + chunk_size).min(data.len());
        let _ = events.send(FlashEvent::Progress {
            percent,
            sent_packets: index + 1,
            total_packets,
            bytes_done,
            bytes_total: data.len(),
        });
    }

    log(events, "数据发送完成，发送 EOT 结束帧…");
    link.write_all_bytes(&[EOT], cancel)?;
    if !wait_for_specific(&mut link, NAK, Duration::from_secs(3), cancel)? {
        return Err("固件数据已发送，但结束阶段未收到 NAK。".into());
    }
    link.write_all_bytes(&[EOT], cancel)?;
    if !wait_for_specific(&mut link, ACK, Duration::from_secs(3), cancel)? {
        return Err("固件数据已发送，但未收到最终 ACK。".into());
    }

    let _ = events.send(FlashEvent::Progress {
        percent: 100.0,
        sent_packets: total_packets,
        total_packets,
        bytes_done: data.len(),
        bytes_total: data.len(),
    });
    let elapsed_secs = started.elapsed().as_secs_f32();
    let avg_rate = crate::backend::format_rate(data.len() as f64 / elapsed_secs.max(0.001) as f64);
    let message = if total_retries > 0 {
        let loss_rate = total_retries as f32 / (total_packets + total_retries).max(1) as f32 * 100.0;
        format!(
            "烧录成功：{}（{} 字节，耗时 {:.1}s，平均 {}，重传 {} 次，丢包率 {:.1}%）。",
            name,
            data.len(),
            elapsed_secs,
            avg_rate,
            total_retries,
            loss_rate
        )
    } else {
        format!(
            "烧录成功：{}（{} 字节，耗时 {:.1}s，平均 {}，无丢包）。",
            name,
            data.len(),
            elapsed_secs,
            avg_rate
        )
    };
    log(events, &message);
    Ok(message)
}

fn send_header(
    link: &mut Link,
    packet: &[u8],
    events: &Sender<FlashEvent>,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let mut retries = 0usize;
    loop {
        link.write_all_bytes(packet, cancel)?;
        match wait_for_response(link, Duration::from_secs(5), cancel)? {
            Some(ACK) => return Ok(()),
            Some(NAK) | Some(PACK_CRC_ERROR) => {
                retries += 1;
                if retries > MAX_PACKET_RETRIES {
                    return Err("固件信息头连续被 STM32 NAK，烧录停止。".into());
                }
                log(events, "固件信息头被 NAK，正在重发…");
                link.clear_input();
            }
            Some(code) => return Err(response_message(code)),
            None => {
                retries += 1;
                if retries > 3 {
                    return Err("等待固件信息头 ACK 超时。".into());
                }
                log(events, "固件信息头响应超时，正在重发…");
                link.clear_input();
            }
        }
    }
}

fn response_message(code: u8) -> String {
    match code {
        WRITE_FLASH_ERROR => "STM32 写入 Flash 错误。".into(),
        BIN_OVER_FLASH => "固件大小超过 STM32 Flash 剩余容量。".into(),
        BIN_NAME_OVER => "固件名称超过 50 个 ASCII 字符。".into(),
        ERASE_FLASH_ERROR => "STM32 擦除 Flash 错误。".into(),
        GET_ZERO_BIN => "固件大小为 0，已被 STM32 拒绝。".into(),
        PACK_CRC_ERROR => "数据包 CRC 校验错误。".into(),
        0xCC => "STM32 返回 0xCC（运行 APP）。".into(),
        RESET_SUCCESS => "STM32 返回 0xEE（复位成功）。".into(),
        other => format!("未识别的 STM32 响应：0x{:02X}。", other),
    }
}

fn normalize_firmware_name(name: &str, events: &Sender<FlashEvent>) -> String {
    let base = std::path::Path::new(name)
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| name.to_string());
    let mut normalized: String = base
        .chars()
        .map(|ch| {
            if ch.is_ascii_graphic() && ch != '/' && ch != '\\' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if normalized.is_empty() {
        normalized = "firmware.bin".into();
    }
    if normalized != base {
        log(
            events,
            "固件名称包含非 ASCII 字符，已转换为安全文件名用于 BootLoader。",
        );
    }
    normalized.truncate(50);
    normalized
}

fn crc16_xmodem(data: &[u8]) -> (u8, u8) {
    let mut crc: u16 = 0;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            if crc & 0x8000 != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    ((crc >> 8) as u8, (crc & 0xFF) as u8)
}

fn make_header_packet(name: &str, size: usize) -> Result<Vec<u8>, String> {
    let name_bytes = name.as_bytes();
    if name_bytes.len() > 50 {
        return Err("固件名称超过 50 个 ASCII 字符。".into());
    }
    let size_text = size.to_string();
    let required = name_bytes.len() + 1 + size_text.len() + 1;
    if required > 128 {
        return Err("固件信息头超过 128 字节。".into());
    }
    let mut header = [0u8; 128];
    header[..name_bytes.len()].copy_from_slice(name_bytes);
    let cursor = name_bytes.len() + 1;
    header[cursor..cursor + size_text.len()].copy_from_slice(size_text.as_bytes());
    let (crc_h, crc_l) = crc16_xmodem(&header);
    let mut packet = Vec::with_capacity(133);
    packet.extend_from_slice(&[SOH, 0, 0xFF]);
    packet.extend_from_slice(&header);
    packet.push(crc_h);
    packet.push(crc_l);
    Ok(packet)
}

fn make_data_packet(
    firmware: &[u8],
    offset: usize,
    packet_size: FlashPacketSize,
    sequence: usize,
) -> Result<Vec<u8>, String> {
    if offset >= firmware.len() {
        return Err("数据包偏移超出固件大小。".into());
    }
    let remaining = firmware.len() - offset;
    let chunk_size = packet_size.chunk_size();
    let payload_len = remaining.min(chunk_size);

    let (packet_type, padded_len) = match packet_size {
        FlashPacketSize::K128 => (SOH, 128),
        FlashPacketSize::K1 => {
            if remaining <= 128 {
                (SOH, 128)
            } else {
                (STX, 1024)
            }
        }
        FlashPacketSize::K2 => {
            if remaining > 1024 {
                (SHX, 2048)
            } else if remaining > 128 {
                (STX, 1024)
            } else {
                (SOH, 128)
            }
        }
    };

    let mut payload = vec![0xFFu8; padded_len];
    payload[..payload_len].copy_from_slice(&firmware[offset..offset + payload_len]);
    let (crc_h, crc_l) = crc16_xmodem(&payload);
    let packet_number = ((sequence % 255) + 1) as u8;

    let mut packet = Vec::with_capacity(padded_len + 5);
    packet.extend_from_slice(&[packet_type, packet_number, 255 - packet_number]);
    packet.extend_from_slice(&payload);
    packet.push(crc_h);
    packet.push(crc_l);
    Ok(packet)
}

fn wait_for_specific(
    link: &mut Link,
    expected: u8,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<bool, String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return Err("烧录已被强制停止。".into());
        }
        match link.read_byte(Duration::from_millis(100))? {
            Some(byte) if byte == expected => return Ok(true),
            Some(byte) if is_noise(byte) => continue,
            Some(_) => continue,
            None => {}
        }
    }
    Ok(false)
}

fn wait_for_response(
    link: &mut Link,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<Option<u8>, String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return Err("烧录已被强制停止。".into());
        }
        match link.read_byte(Duration::from_millis(100))? {
            Some(byte) if is_noise(byte) => continue,
            Some(byte) => return Ok(Some(byte)),
            None => {}
        }
    }
    Ok(None)
}

fn is_noise(byte: u8) -> bool {
    matches!(byte, b'\r' | b'\n' | b'A' | b'T')
}

enum Link {
    Serial(Box<dyn SerialPort>),
    Tcp(TcpStream),
}

impl Link {
    fn connect(request: &FlashRequest, cancel: &AtomicBool) -> Result<Self, String> {
        if cancel.load(Ordering::Relaxed) {
            return Err("烧录已被强制停止。".into());
        }
        match &request.transport {
            FlashTransport::Serial { port_name, baud } => {
                let port = serialport::new(port_name, *baud)
                    .data_bits(DataBits::Eight)
                    .parity(Parity::None)
                    .stop_bits(StopBits::One)
                    .flow_control(FlowControl::None)
                    .timeout(Duration::from_millis(200))
                    .open()
                    .map_err(|error| {
                        format!(
                            "无法打开烧录串口 {}：{}。请确认端口未被其他程序占用。",
                            port_name, error
                        )
                    })?;
                let _ = port.clear(serialport::ClearBuffer::Input);
                Ok(Self::Serial(port))
            }
            FlashTransport::Tcp { host, port } => {
                let address = format!("{}:{}", host.trim(), port);
                let mut addresses = address
                    .to_socket_addrs()
                    .map_err(|error| format!("无法解析地址 {}：{}", address, error))?;
                let socket = addresses
                    .next()
                    .ok_or_else(|| format!("地址 {} 没有可用的 TCP 端点。", address))?;
                let stream = TcpStream::connect_timeout(&socket, Duration::from_secs(5))
                    .map_err(|error| format!("无法连接 Wi-Fi 烧录地址 {}：{}", address, error))?;
                stream
                    .set_read_timeout(Some(Duration::from_millis(100)))
                    .ok();
                stream
                    .set_write_timeout(Some(Duration::from_millis(1000)))
                    .ok();
                stream.set_nodelay(true).ok();
                Ok(Self::Tcp(stream))
            }
        }
    }

    fn write_all_bytes(&mut self, data: &[u8], cancel: &AtomicBool) -> Result<(), String> {
        let mut offset = 0usize;
        let deadline = Instant::now() + Duration::from_secs(10);
        while offset < data.len() {
            if cancel.load(Ordering::Relaxed) {
                return Err("烧录已被强制停止。".into());
            }
            if Instant::now() >= deadline {
                return Err("发送数据超时，烧录停止。".into());
            }
            let result = match self {
                Self::Serial(port) => port.write(&data[offset..]),
                Self::Tcp(stream) => stream.write(&data[offset..]),
            };
            match result {
                Ok(0) => return Err("发送失败：写入 0 字节。".into()),
                Ok(written) => offset += written,
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    continue;
                }
                Err(error) => return Err(format!("发送失败：{}", error)),
            }
        }
        Ok(())
    }

    fn read_byte(&mut self, wait: Duration) -> Result<Option<u8>, String> {
        let deadline = Instant::now() + wait;
        let mut byte = [0u8; 1];
        loop {
            let result = match self {
                Self::Serial(port) => port.read(&mut byte).map(|n| (n, false)),
                Self::Tcp(stream) => stream.read(&mut byte).map(|n| (n, true)),
            };
            match result {
                Ok((0, true)) => {
                    return Err("Wi-Fi 连接已被对端关闭（EOF）。".into());
                }
                Ok((0, false)) => {}
                Ok((_, _)) => return Ok(Some(byte[0])),
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) => {}
                Err(error) => return Err(format!("读取响应失败：{}", error)),
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
        }
    }

    fn clear_input(&mut self) {
        if let Self::Serial(port) = self {
            let _ = port.clear(serialport::ClearBuffer::Input);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_xmodem_reference() {
        assert_eq!(crc16_xmodem(b"123456789"), (0x31, 0xC3));
    }

    #[test]
    fn header_packet_contains_name_size_and_crc() {
        let packet = make_header_packet("demo.bin", 12345).unwrap();
        assert_eq!(packet.len(), 133);
        assert_eq!(&packet[..3], &[SOH, 0, 0xFF]);
        assert!(packet[3..].starts_with(b"demo.bin\0"));
        assert!(packet[12..].starts_with(b"12345\0"));
        let (crc_h, crc_l) = crc16_xmodem(&packet[3..131]);
        assert_eq!(&packet[131..], &[crc_h, crc_l]);
    }

    #[test]
    fn data_packet_uses_expected_type_number_and_padding() {
        let firmware = vec![0x42; 150];
        let packet = make_data_packet(&firmware, 0, FlashPacketSize::K2, 0).unwrap();
        assert_eq!(packet[0], STX);
        assert_eq!(packet[1], 1);
        assert_eq!(packet[2], 254);
        assert_eq!(packet.len(), 1029);
        assert_eq!(packet[3], 0x42);
        assert_eq!(packet[3 + 150], 0xFF);

        let packet = make_data_packet(&firmware, 128, FlashPacketSize::K2, 255).unwrap();
        assert_eq!(packet[0], SOH);
        assert_eq!(packet[1], 1);
        assert_eq!(packet.len(), 133);
    }
}
