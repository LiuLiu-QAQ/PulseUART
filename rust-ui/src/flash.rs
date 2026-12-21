use std::fs;
use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

use chrono::Local;
use serialport::{DataBits, FlowControl, Parity, SerialPort, StopBits};

// Standard XMODEM / YMODEM control bytes (public Chuck Forsberg specifications).
const SOH: u8 = 0x01; // 128-byte data block
const STX: u8 = 0x02; // 1024-byte data block
const EOT: u8 = 0x04; // End of transmission
const ACK: u8 = 0x06; // Acknowledge
const NAK: u8 = 0x15; // Negative acknowledge
const CAN: u8 = 0x18; // Cancel transfer
const CRC_REQ: u8 = b'C'; // 0x43: request CRC-16/XMODEM mode
const EOF_PAD: u8 = 0x1A; // Standard CP/M EOF padding byte

const MAX_PACKET_RETRIES: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FlashPacketSize {
    #[default]
    Ymodem1k,
    Xmodem1k,
    Xmodem128,
}

impl FlashPacketSize {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ymodem1k => "YMODEM（1K / 含文件头）",
            Self::Xmodem1k => "XMODEM-1K（1K CRC）",
            Self::Xmodem128 => "XMODEM-CRC（128 B）",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Ymodem1k => "YMODEM 1K",
            Self::Xmodem1k => "XMODEM-1K",
            Self::Xmodem128 => "XMODEM-CRC",
        }
    }

    pub fn chunk_size(self) -> usize {
        match self {
            Self::Ymodem1k | Self::Xmodem1k => 1024,
            Self::Xmodem128 => 128,
        }
    }

    pub fn uses_header(self) -> bool {
        matches!(self, Self::Ymodem1k)
    }
}

#[derive(Clone, Debug)]
pub enum FlashTransport {
    Serial { port_name: String, baud: u32 },
}

#[derive(Clone, Debug)]
pub struct FlashRequest {
    pub transport: FlashTransport,
    pub firmware_path: String,
    pub firmware_name: String,
    pub packet_size: FlashPacketSize,
    pub handshake_timeout_secs: u64,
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
    let mode = request.packet_size;

    log(events, format!("正在打开串口，准备 {} 传输…", mode.short_label()));
    let mut link = Link::connect(request, cancel)?;
    log(events, "串口已打开，等待接收端发送 'C'（0x43）发起 CRC 握手…");

    let handshake_secs = request.handshake_timeout_secs.max(3);
    if !wait_for_byte(&mut link, CRC_REQ, Duration::from_secs(handshake_secs), cancel)? {
        return Err(
            "等待接收端 'C'（0x43）握手超时。请确认目标设备已进入 YMODEM / XMODEM 接收模式且波特率匹配。"
                .into(),
        );
    }

    if mode.uses_header() {
        log(events, "已收到握手，发送 YMODEM 文件头帧（包 0）…");
        let header = make_ymodem_header_packet(&name, data.len())?;
        send_packet_with_retry(&mut link, &header, 0, events, cancel)?;
        // Many YMODEM receivers follow header ACK with another 'C' to request block 1.
        let _ = wait_for_byte(&mut link, CRC_REQ, Duration::from_secs(2), cancel)?;
    } else {
        log(events, format!("已收到握手，开始 {} 数据传输。", mode.short_label()));
    }

    let chunk_size = mode.chunk_size();
    let total_packets = data.len().div_ceil(chunk_size);
    let started = Instant::now();
    let mut total_retries = 0usize;
    log(
        events,
        format!(
            "固件：{}，{} 字节，协议：{}，共 {} 包。",
            name,
            data.len(),
            mode.short_label(),
            total_packets
        ),
    );

    for index in 0..total_packets {
        if cancel.load(Ordering::Relaxed) {
            let _ = link.write_all_bytes(&[CAN, CAN], cancel);
            return Err("传输已被停止（已发送 CAN）。".into());
        }
        let offset = index * chunk_size;
        let sequence = index.wrapping_add(1);
        let packet = make_data_packet(&data, offset, mode, sequence)?;
        total_retries += send_packet_with_retry(&mut link, &packet, sequence, events, cancel)?;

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

    log(events, "数据发送完成，发送 EOT 结束传输…");
    finish_transfer(&mut link, mode, events, cancel)?;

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
            "传输成功：{}（{} 字节，耗时 {:.1}s，平均 {}，重传 {} 次，丢包率 {:.1}%）。",
            name,
            data.len(),
            elapsed_secs,
            avg_rate,
            total_retries,
            loss_rate
        )
    } else {
        format!(
            "传输成功：{}（{} 字节，耗时 {:.1}s，平均 {}，无丢包）。",
            name,
            data.len(),
            elapsed_secs,
            avg_rate
        )
    };
    log(events, &message);
    Ok(message)
}

fn finish_transfer(
    link: &mut Link,
    mode: FlashPacketSize,
    events: &Sender<FlashEvent>,
    cancel: &AtomicBool,
) -> Result<(), String> {
    link.write_all_bytes(&[EOT], cancel)?;
    match wait_for_control(link, Duration::from_secs(3), cancel)? {
        Some(ACK) => {}
        Some(NAK) => {
            link.write_all_bytes(&[EOT], cancel)?;
            if !wait_for_byte(link, ACK, Duration::from_secs(3), cancel)? {
                return Err("第二次 EOT 后未收到 ACK。".into());
            }
        }
        Some(CAN) => return Err("接收端取消了传输（CAN）。".into()),
        Some(other) => {
            return Err(format!("EOT 阶段收到意外字节：0x{:02X}。", other));
        }
        None => return Err("等待 EOT 响应超时。".into()),
    }

    if mode.uses_header() {
        // YMODEM ends a batch with an empty packet 0 after optional 'C'.
        let got_c = wait_for_byte(link, CRC_REQ, Duration::from_secs(2), cancel)?;
        if got_c {
            let empty_header = make_ymodem_empty_header();
            let _ = send_packet_with_retry(link, &empty_header, 0, events, cancel)?;
        }
    }
    Ok(())
}

fn send_packet_with_retry(
    link: &mut Link,
    packet: &[u8],
    sequence: usize,
    events: &Sender<FlashEvent>,
    cancel: &AtomicBool,
) -> Result<usize, String> {
    let mut retries = 0usize;
    let mut can_count = 0usize;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = link.write_all_bytes(&[CAN, CAN], cancel);
            return Err("传输已被停止（已发送 CAN）。".into());
        }
        link.write_all_bytes(packet, cancel)?;
        match wait_for_control(link, Duration::from_secs(5), cancel)? {
            Some(ACK) => return Ok(retries),
            Some(CAN) => {
                can_count += 1;
                if can_count >= 2 {
                    return Err("接收端连续发送 CAN，传输已中止。".into());
                }
            }
            Some(NAK) => {
                can_count = 0;
                retries += 1;
                if retries > MAX_PACKET_RETRIES {
                    return Err(format!(
                        "第 {} 包连续 {} 次被 NAK，传输停止。",
                        sequence, retries
                    ));
                }
                log(events, format!("第 {} 包收到 NAK，正在重发…", sequence));
                link.clear_input();
            }
            Some(other) => {
                can_count = 0;
                retries += 1;
                if retries > MAX_PACKET_RETRIES {
                    return Err(format!(
                        "第 {} 包收到意外响应 0x{:02X}，传输停止。",
                        sequence, other
                    ));
                }
                log(
                    events,
                    format!("第 {} 包收到意外字节 0x{:02X}，正在重发…", sequence, other),
                );
                link.clear_input();
            }
            None => {
                can_count = 0;
                retries += 1;
                if retries > 3 {
                    return Err(format!("第 {} 包等待 ACK 超时，传输停止。", sequence));
                }
                log(events, format!("第 {} 包响应超时，正在重发…", sequence));
                link.clear_input();
            }
        }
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
        log(events, "固件名称包含非 ASCII 字符，已替换为安全文件名。");
    }
    normalized.truncate(64);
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

fn make_ymodem_header_packet(name: &str, size: usize) -> Result<Vec<u8>, String> {
    let name_bytes = name.as_bytes();
    let size_text = size.to_string();
    let required = name_bytes.len() + 1 + size_text.len() + 1;
    if required > 128 {
        return Err("YMODEM 文件头超过 128 字节（文件名过长）。".into());
    }
    let mut header = [0u8; 128];
    header[..name_bytes.len()].copy_from_slice(name_bytes);
    let cursor = name_bytes.len() + 1;
    header[cursor..cursor + size_text.len()].copy_from_slice(size_text.as_bytes());
    let (crc_h, crc_l) = crc16_xmodem(&header);
    let mut packet = Vec::with_capacity(133);
    packet.extend_from_slice(&[SOH, 0x00, 0xFF]);
    packet.extend_from_slice(&header);
    packet.push(crc_h);
    packet.push(crc_l);
    Ok(packet)
}

fn make_ymodem_empty_header() -> Vec<u8> {
    let header = [0u8; 128];
    let (crc_h, crc_l) = crc16_xmodem(&header);
    let mut packet = Vec::with_capacity(133);
    packet.extend_from_slice(&[SOH, 0x00, 0xFF]);
    packet.extend_from_slice(&header);
    packet.push(crc_h);
    packet.push(crc_l);
    packet
}

fn make_data_packet(
    firmware: &[u8],
    offset: usize,
    mode: FlashPacketSize,
    sequence: usize,
) -> Result<Vec<u8>, String> {
    if offset >= firmware.len() {
        return Err("数据包偏移超出固件大小。".into());
    }
    let remaining = firmware.len() - offset;
    let chunk_size = mode.chunk_size();
    let payload_len = remaining.min(chunk_size);

    let (packet_type, padded_len) = match mode {
        FlashPacketSize::Xmodem128 => (SOH, 128),
        FlashPacketSize::Ymodem1k | FlashPacketSize::Xmodem1k => {
            if remaining <= 128 {
                (SOH, 128)
            } else {
                (STX, 1024)
            }
        }
    };

    let mut payload = vec![EOF_PAD; padded_len];
    payload[..payload_len].copy_from_slice(&firmware[offset..offset + payload_len]);
    let (crc_h, crc_l) = crc16_xmodem(&payload);
    let packet_number = (sequence & 0xFF) as u8;

    let mut packet = Vec::with_capacity(padded_len + 5);
    packet.extend_from_slice(&[packet_type, packet_number, 0xFF - packet_number]);
    packet.extend_from_slice(&payload);
    packet.push(crc_h);
    packet.push(crc_l);
    Ok(packet)
}

fn wait_for_byte(
    link: &mut Link,
    expected: u8,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<bool, String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            let _ = link.write_all_bytes(&[CAN, CAN], cancel);
            return Err("传输已被停止。".into());
        }
        if let Some(byte) = link.read_byte(Duration::from_millis(100))?
            && byte == expected
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn wait_for_control(
    link: &mut Link,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<Option<u8>, String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return Err("传输已被停止。".into());
        }
        if let Some(byte) = link.read_byte(Duration::from_millis(100))? {
            if matches!(byte, b'\r' | b'\n') {
                continue;
            }
            return Ok(Some(byte));
        }
    }
    Ok(None)
}

struct Link {
    port: Box<dyn SerialPort>,
}

impl Link {
    fn connect(request: &FlashRequest, cancel: &AtomicBool) -> Result<Self, String> {
        if cancel.load(Ordering::Relaxed) {
            return Err("传输已被停止。".into());
        }
        let FlashTransport::Serial { port_name, baud } = &request.transport;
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
        Ok(Self { port })
    }

    fn write_all_bytes(&mut self, data: &[u8], cancel: &AtomicBool) -> Result<(), String> {
        let mut offset = 0usize;
        let deadline = Instant::now() + Duration::from_secs(10);
        while offset < data.len() {
            if cancel.load(Ordering::Relaxed) && data != [CAN, CAN] {
                return Err("传输已被停止。".into());
            }
            if Instant::now() >= deadline {
                return Err("发送数据超时，传输停止。".into());
            }
            match self.port.write(&data[offset..]) {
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
            match self.port.read(&mut byte) {
                Ok(0) => {}
                Ok(_) => return Ok(Some(byte[0])),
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
        let _ = self.port.clear(serialport::ClearBuffer::Input);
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
    fn ymodem_header_and_empty_footer_packets_are_valid() {
        let packet = make_ymodem_header_packet("demo.bin", 12345).unwrap();
        assert_eq!(packet.len(), 133);
        assert_eq!(&packet[..3], &[SOH, 0x00, 0xFF]);
        assert!(packet[3..].starts_with(b"demo.bin\0"));
        assert!(packet[12..].starts_with(b"12345\0"));
        let (crc_h, crc_l) = crc16_xmodem(&packet[3..131]);
        assert_eq!(&packet[131..], &[crc_h, crc_l]);

        let empty = make_ymodem_empty_header();
        assert_eq!(empty.len(), 133);
        assert_eq!(&empty[..3], &[SOH, 0x00, 0xFF]);
        assert!(empty[3..131].iter().all(|&b| b == 0));
    }

    #[test]
    fn xmodem_and_ymodem_data_packets_use_standard_framing_and_eof_pad() {
        let firmware = vec![0x42; 150];
        let packet = make_data_packet(&firmware, 0, FlashPacketSize::Ymodem1k, 1).unwrap();
        assert_eq!(packet[0], STX);
        assert_eq!(packet[1], 1);
        assert_eq!(packet[2], 254);
        assert_eq!(packet.len(), 1029);
        assert_eq!(packet[3], 0x42);
        assert_eq!(packet[3 + 150], EOF_PAD);

        let tail = make_data_packet(&firmware, 128, FlashPacketSize::Xmodem1k, 256).unwrap();
        assert_eq!(tail[0], SOH);
        assert_eq!(tail[1], 0);
        assert_eq!(tail[2], 0xFF);
        assert_eq!(tail.len(), 133);

        let small = make_data_packet(&firmware, 0, FlashPacketSize::Xmodem128, 1).unwrap();
        assert_eq!(small[0], SOH);
        assert_eq!(small.len(), 133);
    }
}
