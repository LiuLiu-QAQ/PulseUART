use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

use chrono::Local;
use serialport::{DataBits, FlowControl, Parity, SerialPort, StopBits};

use crate::flash::FlashEvent;

const SYNC: u8 = 0x7F;
const ACK: u8 = 0x79;
const NACK: u8 = 0x1F;

const CMD_GET_VERSION: u8 = 0x01;
const CMD_GET_ID: u8 = 0x02;
const CMD_READ_MEMORY: u8 = 0x11;
const CMD_GO: u8 = 0x21;
const CMD_WRITE_MEMORY: u8 = 0x31;
const CMD_ERASE: u8 = 0x43;
const CMD_EXTENDED_ERASE: u8 = 0x44;
const CMD_WRITE_UNPROTECT: u8 = 0x73;
const CMD_READOUT_PROTECT: u8 = 0x82;
const CMD_READOUT_UNPROTECT: u8 = 0x92;

const STM32_FLASH_BASE: u32 = 0x0800_0000;
const F1_OPTION_BYTES: u32 = 0x1FFF_F800;
const F1_UID: u32 = 0x1FFF_F7E8;
const F1_FLASH_SIZE: u32 = 0x1FFF_F7E0;
const F4_OPTION_BYTES: u32 = 0x1FFF_C000;
const F4_UID: u32 = 0x1FFF_7A10;
const F4_FLASH_SIZE: u32 = 0x1FFF_7A22;
const MAX_FIRMWARE_SPAN: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ResetIspMode {
    None = 0,
    ResetDtrLow = 1,
    ResetDtrLowIspRtsLow = 2,
    ResetDtrLowIspRtsHigh = 3,
    ResetDtrHigh = 4,
    ResetDtrHighIspRtsLow = 5,
    #[default]
    ResetDtrHighIspRtsHigh = 6,
    ResetRtsLow = 7,
    ResetRtsLowIspDtrLow = 8,
    ResetRtsLowIspDtrHigh = 9,
    ResetRtsHigh = 10,
    ResetRtsHighIspDtrLow = 11,
    ResetRtsHighIspDtrHigh = 12,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Dtr,
    Rts,
}

impl ResetIspMode {
    pub const ALL: [Self; 13] = [
        Self::None,
        Self::ResetDtrLow,
        Self::ResetDtrLowIspRtsLow,
        Self::ResetDtrLowIspRtsHigh,
        Self::ResetDtrHigh,
        Self::ResetDtrHighIspRtsLow,
        Self::ResetDtrHighIspRtsHigh,
        Self::ResetRtsLow,
        Self::ResetRtsLowIspDtrLow,
        Self::ResetRtsLowIspDtrHigh,
        Self::ResetRtsHigh,
        Self::ResetRtsHighIspDtrLow,
        Self::ResetRtsHighIspDtrHigh,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "不使用 RTS 和 DTR",
            Self::ResetDtrLow => "DTR 低电平复位，不用 RTS",
            Self::ResetDtrLowIspRtsLow => "DTR 低电平复位，RTS 低电平进 BootLoader",
            Self::ResetDtrLowIspRtsHigh => "DTR 低电平复位，RTS 高电平进 BootLoader",
            Self::ResetDtrHigh => "DTR 高电平复位，不用 RTS",
            Self::ResetDtrHighIspRtsLow => "DTR 高电平复位，RTS 低电平进 BootLoader",
            Self::ResetDtrHighIspRtsHigh => "DTR 高电平复位，RTS 高电平进 BootLoader",
            Self::ResetRtsLow => "RTS 低电平复位，不用 DTR",
            Self::ResetRtsLowIspDtrLow => "RTS 低电平复位，DTR 低电平进 BootLoader",
            Self::ResetRtsLowIspDtrHigh => "RTS 低电平复位，DTR 高电平进 BootLoader",
            Self::ResetRtsHigh => "RTS 高电平复位，不用 DTR",
            Self::ResetRtsHighIspDtrLow => "RTS 高电平复位，DTR 低电平进 BootLoader",
            Self::ResetRtsHighIspDtrHigh => "RTS 高电平复位，DTR 高电平进 BootLoader",
        }
    }

    pub fn from_index(index: u8) -> Self {
        Self::ALL.get(index as usize).copied().unwrap_or_default()
    }

    fn reset_control(self) -> Option<(Line, bool)> {
        match self {
            Self::None => None,
            Self::ResetDtrLow | Self::ResetDtrLowIspRtsLow | Self::ResetDtrLowIspRtsHigh => {
                Some((Line::Dtr, false))
            }
            Self::ResetDtrHigh | Self::ResetDtrHighIspRtsLow | Self::ResetDtrHighIspRtsHigh => {
                Some((Line::Dtr, true))
            }
            Self::ResetRtsLow | Self::ResetRtsLowIspDtrLow | Self::ResetRtsLowIspDtrHigh => {
                Some((Line::Rts, false))
            }
            Self::ResetRtsHigh | Self::ResetRtsHighIspDtrLow | Self::ResetRtsHighIspDtrHigh => {
                Some((Line::Rts, true))
            }
        }
    }

    fn isp_control(self) -> Option<(Line, bool)> {
        match self {
            Self::ResetDtrLowIspRtsLow | Self::ResetDtrHighIspRtsLow => Some((Line::Rts, false)),
            Self::ResetDtrLowIspRtsHigh | Self::ResetDtrHighIspRtsHigh => Some((Line::Rts, true)),
            Self::ResetRtsLowIspDtrLow | Self::ResetRtsHighIspDtrLow => Some((Line::Dtr, false)),
            Self::ResetRtsLowIspDtrHigh | Self::ResetRtsHighIspDtrHigh => Some((Line::Dtr, true)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct F1OptionConfig {
    pub raw8: [u8; 8],
}

#[derive(Clone, Debug)]
pub enum IspOperation {
    Program {
        firmware_path: String,
        verify: bool,
        run_after: bool,
        write_default_options_f1: bool,
        f1_options: Option<[u8; 8]>,
        reload_note: bool,
    },
    ChipInfo,
    RunApp,
    EraseChip,
    UnprotectChip,
    WriteUnprotect,
    ReadoutProtect,
    ReadOptionBytes,
    WriteOptionBytesF1 {
        options: F1OptionConfig,
    },
    ReadFlash {
        output_path: String,
    },
}

#[derive(Clone, Debug)]
pub struct IspRequest {
    pub port_name: String,
    pub baud: u32,
    pub reset_isp_mode: ResetIspMode,
    pub operation: IspOperation,
}

pub fn spawn_isp(request: IspRequest, events: Sender<FlashEvent>) -> Arc<AtomicBool> {
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_for_thread = cancel.clone();
    thread::spawn(move || {
        let result = run_isp(&request, &events, &cancel_for_thread);
        let (success, message) = match result {
            Ok(message) => (true, message),
            Err(error) => (false, error),
        };
        let _ = events.send(FlashEvent::Finished { success, message });
    });
    cancel
}

fn log(events: &Sender<FlashEvent>, message: impl Into<String>) {
    let line = format!("[{}] {}", Local::now().format("%H:%M:%S"), message.into());
    let _ = events.send(FlashEvent::Log(line));
}

fn progress(
    events: &Sender<FlashEvent>,
    percent: f32,
    completed: usize,
    total: usize,
    bytes_done: usize,
    bytes_total: usize,
) {
    let _ = events.send(FlashEvent::Progress {
        percent: percent.clamp(0.0, 100.0),
        sent_packets: completed,
        total_packets: total,
        bytes_done,
        bytes_total,
    });
}

fn cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::Relaxed)
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancelled(cancel) {
        Err("烧录已被强制停止。".into())
    } else {
        Ok(())
    }
}

fn run_isp(
    request: &IspRequest,
    events: &Sender<FlashEvent>,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let (image, reload_info) = match &request.operation {
        IspOperation::Program {
            firmware_path,
            reload_note,
            ..
        } => {
            let path = Path::new(firmware_path);
            let meta_note = if *reload_note {
                fs::metadata(path).ok().map(|meta| {
                    let modified = meta
                        .modified()
                        .ok()
                        .map(|time| {
                            chrono::DateTime::<Local>::from(time)
                                .format("%Y-%m-%d %H:%M:%S")
                                .to_string()
                        })
                        .unwrap_or_else(|| "未知时间".into());
                    format!("已重新载入固件：{} 字节（修改时间 {modified}）", meta.len())
                })
            } else {
                None
            };
            (Some(load_firmware(path)?), meta_note)
        }
        _ => (None, None),
    };
    if let Some(note) = reload_info {
        log(events, note);
    }

    log(
        events,
        format!(
            "打开 {}（{} baud，8 数据位，偶校验，1 停止位）…",
            request.port_name, request.baud
        ),
    );
    let mut link = IspLink::connect(&request.port_name, request.baud, request.reset_isp_mode)?;
    link.enter_bootloader()?;
    log(events, "控制 DTR/RTS 并清空接收缓冲，正在同步 STM32 系统 BootLoader…");
    link.sync(cancel)?;
    log(events, "同步成功（0x7F → ACK）。");
    let info = read_device_info(&mut link, events, cancel)?;

    let mut leave_after = true;
    let result = match &request.operation {
        IspOperation::Program {
            verify,
            run_after,
            write_default_options_f1,
            f1_options,
            ..
        } => {
            leave_after = false;
            program(
                &mut link,
                &info,
                image.as_ref().expect("program firmware image"),
                *verify,
                *run_after,
                *write_default_options_f1,
                *f1_options,
                events,
                cancel,
            )
        }
        IspOperation::ChipInfo => {
            log(events, "器件信息读取完成。");
            Ok(format!(
                "器件信息读取完成：{}（{}KB Flash）。",
                info.model, info.flash_size_kb
            ))
        }
        IspOperation::RunApp => {
            leave_after = false;
            log(events, "发送 GO 0x08000000，运行用户程序…");
            link.go(STM32_FLASH_BASE, cancel)?;
            let _ = link.leave_bootloader();
            Ok("已发送 GO 0x08000000 启动用户程序。".into())
        }
        IspOperation::EraseChip => {
            log(events, "开始全片擦除，请勿断电…");
            erase_device(&mut link, &info, events, cancel)?;
            Ok("全片擦除成功。".into())
        }
        IspOperation::UnprotectChip => {
            if info.is_rdp_level2() {
                Err("芯片处于 RDP Level 2（0xCC），保护永久生效且不可解除。".into())
            } else {
                log(
                    events,
                    "开始解除读保护（0x92）并全片擦除，请勿断电；此操作会清空主 FLASH…",
                );
                link.readout_unprotect(cancel)?;
                log(events, "读保护已解除，等待芯片自动复位后重新同步…");
                let _ = resync_after_reset(&mut link, cancel);
                let message = "读保护解除并全片擦除成功。".to_string();
                log(events, &message);
                Ok(message)
            }
        }
        IspOperation::WriteUnprotect => {
            log(
                events,
                "开始解除写保护（0x73 WRITE_UNPROTECT），芯片完成后会自动复位…",
            );
            link.write_unprotect(cancel)?;
            log(events, "写保护已解除，等待芯片自动复位后重新同步…");
            let _ = resync_after_reset(&mut link, cancel);
            let message = "写保护解除成功（WRP 已清除）。".to_string();
            log(events, &message);
            Ok(message)
        }
        IspOperation::ReadoutProtect => {
            if info.is_rdp_level2() {
                Err("芯片已处于 RDP Level 2（0xCC），无需再次启用读保护。".into())
            } else {
                log(
                    events,
                    "开始启用读保护（0x82 READOUT_PROTECT），完成后芯片将自动复位…",
                );
                link.readout_protect(cancel)?;
                let message = "读保护已启用（Level 1）。下次读取或编程需先解除保护并全片擦除。".to_string();
                log(events, &message);
                Ok(message)
            }
        }
        IspOperation::ReadOptionBytes => {
            let bytes = link.read_memory(info.option_address, 16, cancel)?;
            let rdp = bytes.first().copied().unwrap_or(0xFF);
            log(events, format!("选项字节（0x{:08X}）：{}", info.option_address, format_hex(&bytes)));
            let _ = events.send(FlashEvent::OptionBytesRead {
                family: info.family.tag().to_string(),
                model: info.model.to_string(),
                pid: info.pid,
                rdp,
                bytes,
            });
            Ok(format!("选项字节读取完成（{}，RDP=0x{:02X}）。", info.family.tag(), rdp))
        }
        IspOperation::WriteOptionBytesF1 { options } => {
            if info.family != Family::F1 {
                Err(format!(
                    "当前检测到 {}（PID 0x{:04X}），为防止砖片，仅 STM32F1 允许直接写入 16 字节选项字节；F2/F4 请使用“解除/启用读保护”与“解除写保护”命令。",
                    info.model, info.pid
                ))
            } else {
                let expanded = expand_f1_option_bytes(options.raw8);
                log(
                    events,
                    format!(
                        "写入 STM32F1 选项字节（0x{:08X}）：{}",
                        info.option_address,
                        format_hex(&expanded)
                    ),
                );
                link.write_memory(info.option_address, &expanded, cancel)?;
                let _ = events.send(FlashEvent::OptionBytesRead {
                    family: info.family.tag().to_string(),
                    model: info.model.to_string(),
                    pid: info.pid,
                    rdp: options.raw8[0],
                    bytes: expanded.to_vec(),
                });
                let message = format!(
                    "STM32F1 选项字节写入成功（RDP=0x{:02X}）。",
                    options.raw8[0]
                );
                log(events, &message);
                Ok(message)
            }
        }
        IspOperation::ReadFlash { output_path } => {
            read_flash(&mut link, &info, output_path, events, cancel)
        }
    };

    if leave_after {
        let _ = link.leave_bootloader();
    }
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    F1,
    F2,
    F4,
}

impl Family {
    fn tag(self) -> &'static str {
        match self {
            Self::F1 => "STM32F1",
            Self::F2 => "STM32F2",
            Self::F4 => "STM32F4",
        }
    }
}

#[derive(Debug)]
struct DeviceInfo {
    family: Family,
    pid: u16,
    model: &'static str,
    flash_size_kb: u32,
    option_address: u32,
    rdp_byte: u8,
    read_protected: bool,
}

impl DeviceInfo {
    fn is_rdp_level2(&self) -> bool {
        matches!(self.family, Family::F2 | Family::F4) && self.rdp_byte == 0xCC
    }

    fn needs_f4_unprotect(&self) -> bool {
        matches!(self.family, Family::F2 | Family::F4)
            && self.read_protected
            && !self.is_rdp_level2()
    }
}

fn detect_family(pid: u16) -> Option<(Family, &'static str, u32)> {
    match pid {
        // STM32F1 系列
        0x410 => Some((Family::F1, "STM32F10x 中容量", 128)),
        0x412 => Some((Family::F1, "STM32F10x 小容量", 32)),
        0x414 => Some((Family::F1, "STM32F10x 大容量", 512)),
        0x418 => Some((Family::F1, "STM32F10x 互联型", 256)),
        0x420 => Some((Family::F1, "STM32F10x 中容量超值系列", 128)),
        0x428 => Some((Family::F1, "STM32F10x 大容量超值系列", 512)),
        0x430 => Some((Family::F1, "STM32F10x 超大容量", 1024)),
        // STM32F2 系列
        0x411 => Some((Family::F2, "STM32F20x / F21x", 1024)),
        // STM32F4 系列
        0x413 => Some((Family::F4, "STM32F40x / F41x", 1024)),
        0x419 => Some((Family::F4, "STM32F42x / F43x", 2048)),
        0x421 => Some((Family::F4, "STM32F446", 512)),
        0x423 => Some((Family::F4, "STM32F401 (B/C)", 256)),
        0x431 => Some((Family::F4, "STM32F411", 512)),
        0x433 => Some((Family::F4, "STM32F401 (D/E)", 512)),
        0x434 => Some((Family::F4, "STM32F469 / F479", 2048)),
        0x441 => Some((Family::F4, "STM32F412", 1024)),
        0x458 => Some((Family::F4, "STM32F410", 128)),
        0x463 => Some((Family::F4, "STM32F413 / F423", 1536)),
        _ => None,
    }
}

fn read_device_info(
    link: &mut IspLink,
    events: &Sender<FlashEvent>,
    cancel: &AtomicBool,
) -> Result<DeviceInfo, String> {
    let bootloader_version = link.get_version(cancel).unwrap_or(0.0);
    let pid = link.get_pid(cancel)?;
    let Some((family, model, fallback_kb)) = detect_family(pid) else {
        return Err(format!(
            "未识别的 STM32 PID 0x{:04X}；FlyMcu 兼容模式当前支持 STM32F1 / F2 / F4。",
            pid
        ));
    };
    let (flash_size_address, option_address, uid_address) = match family {
        Family::F1 => (F1_FLASH_SIZE, F1_OPTION_BYTES, F1_UID),
        Family::F2 | Family::F4 => (F4_FLASH_SIZE, F4_OPTION_BYTES, F4_UID),
    };

    let flash_size_kb = match link.read_u16(flash_size_address, cancel) {
        Ok(value) if (8..=4096).contains(&value) => value,
        _ => fallback_kb,
    };
    log(
        events,
        format!(
            "Chip: {}（PID 0x{:04X}，{}KB Flash），BootLoader V{:.1}",
            model, pid, flash_size_kb, bootloader_version
        ),
    );

    match link.read_memory(uid_address, 12, cancel) {
        Ok(uid) => log(events, format!("96-bit UID: {}", format_hex(&uid))),
        Err(error) => log(events, format!("未能读取 UID：{}", error)),
    }

    let mut read_protected = false;
    let mut rdp_byte = 0xFFu8;
    match link.read_memory(option_address, 16, cancel) {
        Ok(options) => {
            log(events, format!("Option bytes: {}", format_hex(&options)));
            rdp_byte = options.first().copied().unwrap_or(0xFF);
            let _ = events.send(FlashEvent::OptionBytesRead {
                family: family.tag().to_string(),
                model: model.to_string(),
                pid,
                rdp: rdp_byte,
                bytes: options,
            });
            if family == Family::F1 {
                if rdp_byte == 0xA5 {
                    log(events, "读保护状态：关闭（F1 RDP = 0xA5）。");
                } else {
                    read_protected = true;
                    log(
                        events,
                        format!(
                            "读保护状态：F1 已启用（RDP = 0x{:02X}），需先解除读保护并全片擦除。",
                            rdp_byte
                        ),
                    );
                }
            } else if rdp_byte == 0xAA {
                log(events, format!("读保护状态：关闭（{} RDP = 0xAA）。", family.tag()));
            } else if rdp_byte == 0xCC {
                read_protected = true;
                log(
                    events,
                    format!("读保护状态：{} Level 2（RDP = 0xCC，永久锁定不可解除）。", family.tag()),
                );
            } else {
                read_protected = true;
                log(
                    events,
                    format!(
                        "读保护状态：{} Level 1（RDP = 0x{:02X}，将按 V0.2188 流程执行 0x92 恢复并重同步）。",
                        family.tag(),
                        rdp_byte
                    ),
                );
            }
        }
        Err(error) => {
            read_protected = true;
            log(
                events,
                format!("未读取到选项字节（芯片可能启用了读保护）：{}", error),
            );
        }
    }

    Ok(DeviceInfo {
        family,
        pid,
        model,
        flash_size_kb,
        option_address,
        rdp_byte,
        read_protected,
    })
}

fn resync_after_reset(link: &mut IspLink, cancel: &AtomicBool) -> Result<(), String> {
    // 按 ST AN3155：0x92 (READOUT_UNPROTECT) 和 0x73 (WRITE_UNPROTECT) 完成后芯片会触发系统复位，
    // 必须重新拉入 BootLoader 并再次发送 0x7F 完成自动波特率同步。
    for _ in 0..10 {
        check_cancel(cancel)?;
        thread::sleep(Duration::from_millis(25));
    }
    link.enter_bootloader()?;
    link.sync(cancel)
}

fn erase_device(
    link: &mut IspLink,
    info: &DeviceInfo,
    events: &Sender<FlashEvent>,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if info.is_rdp_level2() {
        return Err(
            "检测到 RDP Level 2（0xCC）：该保护为永久锁定，无法擦除或解除保护。".into(),
        );
    }
    if info.needs_f4_unprotect() {
        log(
            events,
            format!(
                "检测到 {} 读保护（Level 1）：按 FlyMcu V0.2188 流程执行 READOUT_UNPROTECT (0x92)…",
                info.family.tag()
            ),
        );
        link.readout_unprotect(cancel)?;
        log(events, "0x92 第二 ACK 已收到，正在重新进入 BootLoader 并同步 0x7F…");
        resync_after_reset(link, cancel)?;
        log(events, "F2/F4 读保护已解除并重新同步成功，全片擦除完成。");
        Ok(())
    } else {
        log(events, "开始全片擦除，F2/F4 全片擦除可能需要数十秒…");
        link.mass_erase(&info.family, cancel)?;
        log(events, "全片擦除成功。");
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn program(
    link: &mut IspLink,
    info: &DeviceInfo,
    image: &FirmwareImage,
    verify: bool,
    run_after: bool,
    write_default_options_f1: bool,
    f1_options: Option<[u8; 8]>,
    events: &Sender<FlashEvent>,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let started = Instant::now();
    let flash_end = STM32_FLASH_BASE + info.flash_size_kb.saturating_mul(1024);
    if image.start < STM32_FLASH_BASE
        || image.start.saturating_add(image.data.len() as u32) > flash_end
    {
        return Err(format!(
            "固件地址范围 0x{:08X}–0x{:08X} 超出该芯片的 Flash 范围 0x{:08X}–0x{:08X}。",
            image.start,
            image.start.saturating_add(image.data.len() as u32),
            STM32_FLASH_BASE,
            flash_end
        ));
    }
    if image.start % 4 != 0 {
        return Err("STM32 系统 BootLoader 要求写入起始地址按 4 字节对齐。".into());
    }

    log(
        events,
        format!(
            "固件：{}，起始 0x{:08X}，共 {} 字节（{} 个 256 字节写入块）。",
            image.file_name,
            image.start,
            image.data.len(),
            image.data.len().div_ceil(256)
        ),
    );
    erase_device(link, info, events, cancel)?;

    let mut padded = image.data.clone();
    while padded.len() % 4 != 0 {
        padded.push(0xFF);
    }
    let write_chunks = padded.len().div_ceil(256);
    let verify_chunks = if verify {
        image.data.len().div_ceil(256)
    } else {
        0
    };
    let total_units = write_chunks + verify_chunks;
    let total_bytes = if verify {
        image.data.len().saturating_mul(2)
    } else {
        image.data.len()
    };
    let mut completed_units = 0usize;

    for (index, chunk) in padded.chunks(256).enumerate() {
        check_cancel(cancel)?;
        let offset = index * 256;
        link.write_memory(image.start + offset as u32, chunk, cancel)?;
        completed_units += 1;
        let percent =
            completed_units as f32 / total_units.max(1) as f32 * if verify { 80.0 } else { 100.0 };
        let bytes_done = (offset + chunk.len()).min(image.data.len());
        progress(events, percent, completed_units, total_units, bytes_done, total_bytes);
    }
    log(events, format!("程序写入完成：{} 字节。", image.data.len()));

    if verify {
        log(events, "开始回读校验…");
        for (index, expected) in image.data.chunks(256).enumerate() {
            check_cancel(cancel)?;
            let offset = index * 256;
            let actual = link.read_memory(image.start + offset as u32, expected.len(), cancel)?;
            if actual != expected {
                let mismatch = actual
                    .iter()
                    .zip(expected)
                    .position(|(left, right)| left != right)
                    .unwrap_or(0);
                return Err(format!(
                    "校验失败：地址 0x{:08X}，期望 0x{:02X}，实际 0x{:02X}。",
                    image.start + (offset + mismatch) as u32,
                    expected[mismatch],
                    actual[mismatch]
                ));
            }
            completed_units += 1;
            let percent = 80.0
                + completed_units.saturating_sub(write_chunks) as f32 / verify_chunks.max(1) as f32
                    * 20.0;
            let bytes_done = image.data.len() + (offset + expected.len()).min(image.data.len());
            progress(events, percent, completed_units, total_units, bytes_done, total_bytes);
        }
        log(events, "回读校验成功。");
    }

    if write_default_options_f1 {
        if info.family == Family::F1 {
            let bytes = f1_options
                .map(expand_f1_option_bytes)
                .unwrap_or_else(default_f1_option_bytes);
            log(
                events,
                format!(
                    "写入 STM32F1 选项字节：{}",
                    format_hex(&bytes)
                ),
            );
            link.write_memory(info.option_address, &bytes, cancel)?;
            log(events, "STM32F1 选项字节写入成功。");
        } else {
            log(
                events,
                format!(
                    "{} 选项字节格式不同，当前仅自动写入 F1；本次已跳过。",
                    info.family.tag()
                ),
            );
        }
    }

    if run_after {
        log(events, "发送 GO 0x08000000，运行用户程序。");
        link.go(STM32_FLASH_BASE, cancel)?;
    }
    let _ = link.leave_bootloader();

    progress(events, 100.0, total_units.max(1), total_units.max(1), total_bytes, total_bytes);
    let elapsed_secs = started.elapsed().as_secs_f32();
    let avg_rate = crate::backend::format_rate(total_bytes as f64 / elapsed_secs.max(0.001) as f64);
    let message = format!(
        "编程成功：{}（{} 字节{}，耗时 {:.1}s，平均 {}）。",
        image.file_name,
        image.data.len(),
        if verify { "，已校验" } else { "" },
        elapsed_secs,
        avg_rate
    );
    log(events, &message);
    Ok(message)
}

fn read_flash(
    link: &mut IspLink,
    info: &DeviceInfo,
    output_path: &str,
    events: &Sender<FlashEvent>,
    cancel: &AtomicBool,
) -> Result<String, String> {
    if info.read_protected {
        return Err(
            "芯片启用了读保护，无法读取 FLASH。请先执行“解除保护”，但要注意该操作会全片擦除。"
                .into(),
        );
    }
    let size = info.flash_size_kb.saturating_mul(1024) as usize;
    log(
        events,
        format!("开始读取 FLASH：0x08000000，共 {}KB…", info.flash_size_kb),
    );
    let mut data = Vec::with_capacity(size);
    let total_chunks = size.div_ceil(256).max(1);
    for chunk_index in 0..total_chunks {
        check_cancel(cancel)?;
        let offset = chunk_index * 256;
        let length = (size - offset).min(256);
        let bytes = link.read_memory(STM32_FLASH_BASE + offset as u32, length, cancel)?;
        data.extend_from_slice(&bytes);
        progress(
            events,
            (chunk_index + 1) as f32 / total_chunks as f32 * 100.0,
            chunk_index + 1,
            total_chunks,
            data.len(),
            size,
        );
    }
    fs::write(output_path, &data)
        .map_err(|error| format!("无法保存读取结果 {}：{}", output_path, error))?;
    let message = format!(
        "FLASH 读取成功：{}KB，已保存到 {}。",
        info.flash_size_kb, output_path
    );
    log(events, &message);
    Ok(message)
}

fn default_f1_option_bytes() -> [u8; 16] {
    expand_f1_option_bytes([0xA5, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF])
}

pub fn expand_f1_option_bytes(raw8: [u8; 8]) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (index, byte) in raw8.into_iter().enumerate() {
        out[index * 2] = byte;
        out[index * 2 + 1] = !byte;
    }
    out
}

pub fn parse_f1_option_hex(text: &str) -> Result<[u8; 8], String> {
    let hex: String = text
        .chars()
        .filter(|ch| !ch.is_whitespace() && !matches!(ch, ',' | '-' | ':'))
        .collect();
    if hex.len() == 16 {
        let bytes = decode_hex(&hex)?;
        let mut raw8 = [0u8; 8];
        raw8.copy_from_slice(&bytes);
        Ok(raw8)
    } else if hex.len() == 32 {
        let bytes = decode_hex(&hex)?;
        let mut raw8 = [0u8; 8];
        for i in 0..8 {
            raw8[i] = bytes[i * 2];
        }
        Ok(raw8)
    } else {
        Err("STM32F1 选项字节需要 8 字节（16 位十六进制，如 A5FFFFFFFFFFFFFF）或带反码的 16 字节。".into())
    }
}

pub fn compress_f1_option_bytes_to_hex(bytes16: &[u8]) -> String {
    if bytes16.len() >= 16 {
        (0..8)
            .map(|i| format!("{:02X}", bytes16[i * 2]))
            .collect::<String>()
    } else {
        bytes16
            .iter()
            .map(|b| format!("{:02X}", b))
            .collect::<String>()
    }
}

fn format_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{:02X}", byte))
        .collect::<Vec<_>>()
        .join(" ")
}

struct IspLink {
    port: Box<dyn SerialPort>,
    mode: ResetIspMode,
}

impl IspLink {
    fn connect(port_name: &str, baud: u32, mode: ResetIspMode) -> Result<Self, String> {
        let port = serialport::new(port_name, baud)
            .data_bits(DataBits::Eight)
            .parity(Parity::Even)
            .stop_bits(StopBits::One)
            .flow_control(FlowControl::None)
            .timeout(Duration::from_millis(100))
            .open()
            .map_err(|error| {
                format!(
                    "无法打开串口 {}：{}。请确认端口未被占用且驱动支持 8E1。",
                    port_name, error
                )
            })?;
        Ok(Self { port, mode })
    }

    fn set_line(&mut self, line: Line, high: bool) -> Result<(), String> {
        let result = match line {
            Line::Dtr => self.port.write_data_terminal_ready(high),
            Line::Rts => self.port.write_request_to_send(high),
        };
        result.map_err(|error| {
            format!(
                "当前串口驱动不支持控制 {}：{}。可在 FlyMcu 兼容模式中改为“不使用 RTS 和 DTR”。",
                match line {
                    Line::Dtr => "DTR",
                    Line::Rts => "RTS",
                },
                error
            )
        })
    }

    fn enter_bootloader(&mut self) -> Result<(), String> {
        if let Some((line, active)) = self.mode.isp_control() {
            self.set_line(line, active)?;
        }
        if let Some((line, active)) = self.mode.reset_control() {
            self.set_line(line, active)?;
            thread::sleep(Duration::from_millis(100));
            self.set_line(line, !active)?;
            thread::sleep(Duration::from_millis(100));
        } else {
            thread::sleep(Duration::from_millis(50));
        }
        let _ = self.port.clear(serialport::ClearBuffer::Input);
        Ok(())
    }

    fn leave_bootloader(&mut self) -> Result<(), String> {
        if let Some((line, active)) = self.mode.isp_control() {
            self.set_line(line, !active)
        } else {
            Ok(())
        }
    }

    fn sync(&mut self, cancel: &AtomicBool) -> Result<(), String> {
        for _ in 0..12 {
            check_cancel(cancel)?;
            self.write_all(&[SYNC], cancel)?;
            match self.wait_byte(Duration::from_millis(600), cancel)? {
                Some(ACK) => return Ok(()),
                Some(NACK) => {
                    thread::sleep(Duration::from_millis(30));
                }
                Some(_) | None => {
                    thread::sleep(Duration::from_millis(30));
                }
            }
        }
        Err(
            "连接超时：未收到 STM32 BootLoader 的 ACK。请检查 DTR/RTS 模式、BOOT0/BOOT1、串口和波特率。"
                .into(),
        )
    }

    fn write_all(&mut self, data: &[u8], cancel: &AtomicBool) -> Result<(), String> {
        let mut offset = 0usize;
        let deadline = Instant::now() + Duration::from_secs(10);
        while offset < data.len() {
            check_cancel(cancel)?;
            if Instant::now() >= deadline {
                return Err("串口发送超时。".into());
            }
            match self.port.write(&data[offset..]) {
                Ok(0) => return Err("串口发送失败：写入 0 字节。".into()),
                Ok(written) => offset += written,
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) => {}
                Err(error) => return Err(format!("串口发送失败：{}", error)),
            }
        }
        Ok(())
    }

    fn wait_byte(&mut self, timeout: Duration, cancel: &AtomicBool) -> Result<Option<u8>, String> {
        let deadline = Instant::now() + timeout;
        let mut byte = [0u8; 1];
        loop {
            check_cancel(cancel)?;
            match self.port.read(&mut byte) {
                Ok(1) => return Ok(Some(byte[0])),
                Ok(_) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) => {}
                Err(error) => return Err(format!("读取 STM32 响应失败：{}", error)),
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
        }
    }

    fn read_exact(
        &mut self,
        length: usize,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        let deadline = Instant::now() + timeout;
        let mut output = Vec::with_capacity(length);
        while output.len() < length {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!(
                    "读取 STM32 响应超时：需要 {} 字节，只收到 {} 字节。",
                    length,
                    output.len()
                ));
            }
            let Some(byte) = self.wait_byte(remaining, cancel)? else {
                return Err(format!(
                    "读取 STM32 响应超时：需要 {} 字节，只收到 {} 字节。",
                    length,
                    output.len()
                ));
            };
            output.push(byte);
        }
        Ok(output)
    }

    fn wait_ack(
        &mut self,
        timeout: Duration,
        cancel: &AtomicBool,
        action: &str,
    ) -> Result<(), String> {
        match self.wait_byte(timeout, cancel)? {
            Some(ACK) => Ok(()),
            Some(NACK) => Err(format!("{}：STM32 返回 NACK。", action)),
            Some(other) => Err(format!("{}：收到未识别响应 0x{:02X}。", action, other)),
            None => Err(format!("{}：等待 STM32 ACK 超时。", action)),
        }
    }

    fn send_command(
        &mut self,
        command: u8,
        cancel: &AtomicBool,
        action: &str,
    ) -> Result<(), String> {
        self.write_all(&[command, !command], cancel)?;
        self.wait_ack(Duration::from_secs(3), cancel, action)
    }

    fn send_address(
        &mut self,
        address: u32,
        cancel: &AtomicBool,
        action: &str,
    ) -> Result<(), String> {
        let bytes = address.to_be_bytes();
        let checksum = xor_bytes(&bytes);
        let mut frame = Vec::with_capacity(5);
        frame.extend_from_slice(&bytes);
        frame.push(checksum);
        self.write_all(&frame, cancel)?;
        self.wait_ack(Duration::from_secs(3), cancel, action)
    }

    fn get_version(&mut self, cancel: &AtomicBool) -> Result<f32, String> {
        self.send_command(CMD_GET_VERSION, cancel, "读取 BootLoader 版本")?;
        let version = self.read_exact(1, Duration::from_secs(3), cancel)?[0];
        self.wait_ack(Duration::from_secs(3), cancel, "读取 BootLoader 版本")?;
        Ok(version as f32 / 10.0)
    }

    fn get_pid(&mut self, cancel: &AtomicBool) -> Result<u16, String> {
        self.send_command(CMD_GET_ID, cancel, "读取芯片 PID")?;
        let length = self.read_exact(1, Duration::from_secs(3), cancel)?[0] as usize + 1;
        let bytes = self.read_exact(length, Duration::from_secs(3), cancel)?;
        self.wait_ack(Duration::from_secs(3), cancel, "读取芯片 PID")?;
        if bytes.len() < 2 {
            return Err(format!("芯片 PID 长度异常：收到 {} 字节。", bytes.len()));
        }
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn mass_erase(&mut self, family: &Family, cancel: &AtomicBool) -> Result<(), String> {
        let command = match family {
            Family::F1 => CMD_ERASE,
            Family::F2 | Family::F4 => CMD_EXTENDED_ERASE,
        };
        self.send_command(command, cancel, "全片擦除")?;
        self.write_all(&[0xFF, 0xFF], cancel)?;
        match self.wait_ack(Duration::from_secs(120), cancel, "全片擦除") {
            Ok(()) => Ok(()),
            Err(error) if error.contains("NACK") => Err(
                "全片擦除：STM32 返回 NACK。若芯片启用了读保护（RDP）或写保护（WRP），请先在“保护与恢复”页解除保护。"
                    .into(),
            ),
            Err(error) => Err(error),
        }
    }

    fn write_unprotect(&mut self, cancel: &AtomicBool) -> Result<(), String> {
        if let Err(error) = self.send_command(CMD_WRITE_UNPROTECT, cancel, "解除写保护") {
            return Err(if error.contains("NACK") {
                "解除写保护：STM32 返回 NACK，芯片可能启用了读保护或不支持 0x73 命令。".into()
            } else {
                error
            });
        }
        self.wait_ack(Duration::from_secs(30), cancel, "解除写保护")
    }

    fn readout_protect(&mut self, cancel: &AtomicBool) -> Result<(), String> {
        if let Err(error) = self.send_command(CMD_READOUT_PROTECT, cancel, "启用读保护") {
            return Err(if error.contains("NACK") {
                "启用读保护：STM32 返回 NACK，芯片可能已启用读保护或不支持 0x82 命令。".into()
            } else {
                error
            });
        }
        self.wait_ack(Duration::from_secs(30), cancel, "启用读保护")
    }

    fn readout_unprotect(&mut self, cancel: &AtomicBool) -> Result<(), String> {
        if let Err(error) = self.send_command(CMD_READOUT_UNPROTECT, cancel, "解除读保护") {
            return Err(if error.contains("NACK") {
                "解除读保护：STM32 返回 NACK。若芯片处于 RDP Level 2（0xCC），该保护不可解除；也可能是不支持 0x92 命令。"
                    .into()
            } else {
                error
            });
        }
        match self.wait_ack(Duration::from_secs(120), cancel, "解除读保护并全片擦除") {
            Ok(()) => Ok(()),
            Err(error) if error.contains("NACK") => {
                Err("解除读保护：芯片未接受 0x92 命令或处于不可解除的 RDP Level 2（0xCC）。".into())
            }
            Err(error) => Err(error),
        }
    }

    fn read_memory(
        &mut self,
        address: u32,
        length: usize,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        let mut output = Vec::with_capacity(length);
        let mut remaining = length;
        let mut current_address = address;
        while remaining > 0 {
            check_cancel(cancel)?;
            let chunk = remaining.min(256);
            self.send_command(CMD_READ_MEMORY, cancel, "读取 STM32 内存")?;
            self.send_address(current_address, cancel, "读取 STM32 内存")?;
            let count = (chunk - 1) as u8;
            self.write_all(&[count, !count], cancel)?;
            self.wait_ack(Duration::from_secs(3), cancel, "读取 STM32 内存")?;
            let bytes = self.read_exact(chunk, Duration::from_secs(8), cancel)?;
            output.extend_from_slice(&bytes);
            remaining -= chunk;
            current_address = current_address.wrapping_add(chunk as u32);
        }
        Ok(output)
    }

    fn read_u16(&mut self, address: u32, cancel: &AtomicBool) -> Result<u32, String> {
        let bytes = self.read_memory(address, 2, cancel)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]) as u32)
    }

    fn write_memory(
        &mut self,
        address: u32,
        data: &[u8],
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        if data.is_empty() {
            return Ok(());
        }
        if data.len() > 256 {
            return Err("内部错误：STM32 写入块超过 256 字节。".into());
        }
        if address % 4 != 0 || data.len() % 4 != 0 {
            return Err("STM32 系统 BootLoader 写入要求地址和长度按 4 字节对齐。".into());
        }
        self.send_command(CMD_WRITE_MEMORY, cancel, "写入 STM32 FLASH")?;
        self.send_address(address, cancel, "写入 STM32 FLASH")?;
        let count = (data.len() - 1) as u8;
        self.write_all(&[count, !count], cancel)?;
        self.wait_ack(Duration::from_secs(3), cancel, "写入 STM32 FLASH")?;
        let mut frame = Vec::with_capacity(data.len() + 1);
        frame.extend_from_slice(data);
        frame.push(xor_bytes(data));
        self.write_all(&frame, cancel)?;
        self.wait_ack(Duration::from_secs(10), cancel, "写入 STM32 FLASH")
    }

    fn go(&mut self, address: u32, cancel: &AtomicBool) -> Result<(), String> {
        self.send_command(CMD_GO, cancel, "运行用户程序")?;
        self.send_address(address, cancel, "运行用户程序")
    }
}

fn xor_bytes(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |acc, byte| acc ^ byte)
}

#[derive(Debug)]
struct FirmwareImage {
    file_name: String,
    start: u32,
    data: Vec<u8>,
}

fn load_firmware(path: &Path) -> Result<FirmwareImage, String> {
    let bytes =
        fs::read(path).map_err(|error| format!("无法读取固件 {}：{}", path.display(), error))?;
    if bytes.is_empty() {
        return Err("固件文件大小为 0。".into());
    }
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "firmware".into());
    let extension = path
        .extension()
        .map(|value| value.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let image = match extension.as_str() {
        "hex" => parse_intel_hex(&bytes)?,
        "s19" | "srec" | "mot" => parse_s_records(&bytes)?,
        "bin" => FirmwareImage {
            file_name: file_name.clone(),
            start: STM32_FLASH_BASE,
            data: bytes,
        },
        _ => {
            let trimmed = bytes
                .iter()
                .copied()
                .find(|byte| !byte.is_ascii_whitespace());
            match trimmed {
                Some(b':') => parse_intel_hex(&bytes)?,
                Some(b'S') => parse_s_records(&bytes)?,
                _ => FirmwareImage {
                    file_name: file_name.clone(),
                    start: STM32_FLASH_BASE,
                    data: bytes,
                },
            }
        }
    };
    Ok(FirmwareImage { file_name, ..image })
}

fn parse_intel_hex(bytes: &[u8]) -> Result<FirmwareImage, String> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| "Intel HEX 文件不是有效文本。".to_string())?;
    let mut upper = 0u32;
    let mut segment = 0u32;
    let mut segments = Vec::<(u32, Vec<u8>)>::new();
    let mut saw_eof = false;

    for (line_number, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Some(record) = line.strip_prefix(':') else {
            return Err(format!("Intel HEX 第 {} 行缺少冒号。", line_number + 1));
        };
        let record = decode_hex(record)
            .map_err(|error| format!("Intel HEX 第 {} 行：{}", line_number + 1, error))?;
        if record.len() < 5 {
            return Err(format!("Intel HEX 第 {} 行长度不足。", line_number + 1));
        }
        let count = record[0] as usize;
        if record.len() != count + 5 {
            return Err(format!(
                "Intel HEX 第 {} 行长度与字节计数不一致。",
                line_number + 1
            ));
        }
        if record.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte)) != 0 {
            return Err(format!("Intel HEX 第 {} 行校验和错误。", line_number + 1));
        }
        let offset = u16::from_be_bytes([record[1], record[2]]) as u32;
        let record_type = record[3];
        let data = &record[4..4 + count];
        match record_type {
            0x00 => {
                if !data.is_empty() {
                    segments.push((upper + segment + offset, data.to_vec()));
                }
            }
            0x01 => {
                saw_eof = true;
                break;
            }
            0x02 => {
                if data.len() != 2 {
                    return Err(format!(
                        "Intel HEX 第 {} 行扩展段地址长度错误。",
                        line_number + 1
                    ));
                }
                segment = (u16::from_be_bytes([data[0], data[1]]) as u32) << 4;
            }
            0x04 => {
                if data.len() != 2 {
                    return Err(format!(
                        "Intel HEX 第 {} 行扩展线性地址长度错误。",
                        line_number + 1
                    ));
                }
                upper = (u16::from_be_bytes([data[0], data[1]]) as u32) << 16;
                segment = 0;
            }
            0x03 | 0x05 => {}
            other => {
                return Err(format!(
                    "Intel HEX 第 {} 行包含不支持的记录类型 0x{:02X}。",
                    line_number + 1,
                    other
                ));
            }
        }
    }
    if !saw_eof {
        return Err("Intel HEX 文件缺少 EOF 记录。".into());
    }
    dense_image("固件", segments)
}

fn parse_s_records(bytes: &[u8]) -> Result<FirmwareImage, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "S-Record 文件不是有效文本。".to_string())?;
    let mut segments = Vec::<(u32, Vec<u8>)>::new();
    for (line_number, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with('S') || line.len() < 4 {
            return Err(format!("S-Record 第 {} 行格式错误。", line_number + 1));
        }
        let record_type = &line[1..2];
        let record = decode_hex(&line[2..])
            .map_err(|error| format!("S-Record 第 {} 行：{}", line_number + 1, error))?;
        if record.is_empty() {
            return Err(format!("S-Record 第 {} 行为空。", line_number + 1));
        }
        let count = record[0] as usize;
        if record.len() != count + 1 {
            return Err(format!(
                "S-Record 第 {} 行长度与字节计数不一致。",
                line_number + 1
            ));
        }
        if record.iter().fold(0u32, |sum, byte| sum + *byte as u32) & 0xFF != 0xFF {
            return Err(format!("S-Record 第 {} 行校验和错误。", line_number + 1));
        }
        let (address_length, has_data) = match record_type {
            "1" => (2, true),
            "2" => (3, true),
            "3" => (4, true),
            "0" | "5" | "6" | "7" | "8" | "9" => (0, false),
            other => {
                return Err(format!(
                    "S-Record 第 {} 行包含不支持的类型 {}。",
                    line_number + 1,
                    other
                ));
            }
        };
        if !has_data {
            continue;
        }
        if record.len() < address_length + 2 {
            return Err(format!(
                "S-Record 第 {} 行地址或数据不完整。",
                line_number + 1
            ));
        }
        let mut address = 0u32;
        for byte in &record[1..1 + address_length] {
            address = (address << 8) | *byte as u32;
        }
        let data_start = 1 + address_length;
        let data_end = record.len() - 1;
        if data_end > data_start {
            segments.push((address, record[data_start..data_end].to_vec()));
        }
    }
    if segments.is_empty() {
        return Err("S-Record 文件不包含可烧录数据。".into());
    }
    dense_image("固件", segments)
}

fn dense_image(
    file_name: &str,
    mut segments: Vec<(u32, Vec<u8>)>,
) -> Result<FirmwareImage, String> {
    if segments.is_empty() {
        return Err(format!("{}不包含可烧录数据。", file_name));
    }
    segments.sort_by_key(|(address, _)| *address);
    let start = segments[0].0;
    let end = segments
        .iter()
        .map(|(address, data)| address.saturating_add(data.len() as u32))
        .max()
        .unwrap_or(start);
    let span = end.saturating_sub(start) as usize;
    if span > MAX_FIRMWARE_SPAN {
        return Err(format!("固件地址跨度过大（{} 字节），拒绝载入。", span));
    }
    let mut data = vec![0xFFu8; span];
    for (address, bytes) in segments {
        let offset = address.saturating_sub(start) as usize;
        data[offset..offset + bytes.len()].copy_from_slice(&bytes);
    }
    Ok(FirmwareImage {
        file_name: file_name.into(),
        start,
        data,
    })
}

fn decode_hex(text: &str) -> Result<Vec<u8>, String> {
    if !text.len().is_multiple_of(2) {
        return Err("十六进制字符数量不是偶数。".into());
    }
    let bytes = text.as_bytes();
    let mut output = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let high = decode_nibble(pair[0])
            .ok_or_else(|| format!("非法十六进制字符 '{}'。", pair[0] as char))?;
        let low = decode_nibble(pair[1])
            .ok_or_else(|| format!("非法十六进制字符 '{}'。", pair[1] as char))?;
        output.push((high << 4) | low);
    }
    Ok(output)
}

fn decode_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_isp_mode_maps_all_thirteen_flymcu_options() {
        assert_eq!(ResetIspMode::ALL.len(), 13);
        assert_eq!(
            ResetIspMode::default(),
            ResetIspMode::ResetDtrHighIspRtsHigh
        );
        assert_eq!(
            ResetIspMode::from_index(12),
            ResetIspMode::ResetRtsHighIspDtrHigh
        );
        assert_eq!(
            ResetIspMode::ResetDtrLowIspRtsHigh.reset_control(),
            Some((Line::Dtr, false))
        );
        assert_eq!(
            ResetIspMode::ResetDtrLowIspRtsHigh.isp_control(),
            Some((Line::Rts, true))
        );
        assert_eq!(ResetIspMode::None.reset_control(), None);
        for mode in ResetIspMode::ALL {
            let label = mode.label();
            if mode != ResetIspMode::None {
                assert!(label.contains("电平"), "label lost level wording: {label}");
            }
            if mode.isp_control().is_some() {
                assert!(
                    label.contains("BootLoader"),
                    "label lost BootLoader wording: {label}"
                );
            }
        }
        assert_eq!(
            ResetIspMode::default().label(),
            "DTR 高电平复位，RTS 高电平进 BootLoader"
        );
    }

    #[test]
    fn intel_hex_parser_handles_extended_linear_address() {
        let hex = concat!(
            ":020000040800F2\n",
            ":0400000001020304F2\n",
            ":00000001FF\n"
        );
        let image = parse_intel_hex(hex.as_bytes()).unwrap();
        assert_eq!(image.start, 0x0800_0000);
        assert_eq!(image.data, vec![1, 2, 3, 4]);
    }

    #[test]
    fn intel_hex_parser_fills_address_gaps_with_erased_value() {
        let hex = concat!(
            ":020000040800F2\n",
            ":02000000AABB99\n",
            ":020008001122C3\n",
            ":00000001FF\n"
        );
        let image = parse_intel_hex(hex.as_bytes()).unwrap();
        assert_eq!(image.data.len(), 10);
        assert_eq!(&image.data[..2], &[0xAA, 0xBB]);
        assert!(image.data[2..8].iter().all(|byte| *byte == 0xFF));
        assert_eq!(&image.data[8..], &[0x11, 0x22]);
    }

    #[test]
    fn s_record_parser_reads_s1_data() {
        let srec = "S107080001020304E6\n";
        let image = parse_s_records(srec.as_bytes()).unwrap();
        assert_eq!(image.start, 0x0800);
        assert_eq!(image.data, [1, 2, 3, 4]);
    }

    #[test]
    fn option_bytes_match_flymcu_default_values() {
        assert_eq!(
            default_f1_option_bytes(),
            [
                0xA5, 0x5A, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00,
                0xFF, 0x00
            ]
        );
    }

    #[test]
    fn v2188_f4_revision_uses_correct_address_and_unprotect_sequence() {
        assert_eq!(F4_OPTION_BYTES, 0x1FFF_C000);
        assert_eq!(CMD_WRITE_UNPROTECT, 0x73);
        assert_eq!(CMD_READOUT_PROTECT, 0x82);
        assert_eq!(CMD_READOUT_UNPROTECT, 0x92);

        let protected_f4 = DeviceInfo {
            family: Family::F4,
            pid: 0x413,
            model: "STM32F40x / F41x",
            flash_size_kb: 1024,
            option_address: F4_OPTION_BYTES,
            rdp_byte: 0xFF,
            read_protected: true,
        };
        let level2_f4 = DeviceInfo {
            family: Family::F4,
            pid: 0x413,
            model: "STM32F40x / F41x",
            flash_size_kb: 1024,
            option_address: F4_OPTION_BYTES,
            rdp_byte: 0xCC,
            read_protected: true,
        };
        let protected_f2 = DeviceInfo {
            family: Family::F2,
            pid: 0x411,
            model: "STM32F20x / F21x",
            flash_size_kb: 1024,
            option_address: F4_OPTION_BYTES,
            rdp_byte: 0xBB,
            read_protected: true,
        };
        let protected_f1 = DeviceInfo {
            family: Family::F1,
            pid: 0x410,
            model: "STM32F10x 中容量",
            flash_size_kb: 128,
            option_address: F1_OPTION_BYTES,
            rdp_byte: 0xFF,
            read_protected: true,
        };
        let unlocked_f4 = DeviceInfo {
            rdp_byte: 0xAA,
            read_protected: false,
            ..protected_f4
        };
        assert!(protected_f4.needs_f4_unprotect());
        assert!(protected_f2.needs_f4_unprotect());
        assert!(!level2_f4.needs_f4_unprotect());
        assert!(level2_f4.is_rdp_level2());
        assert!(!protected_f1.needs_f4_unprotect());
        assert!(!unlocked_f4.needs_f4_unprotect());
    }

    #[test]
    fn extended_pid_table_covers_f1_f2_and_f4() {
        assert_eq!(detect_family(0x410).unwrap().0, Family::F1);
        assert_eq!(detect_family(0x411).unwrap().0, Family::F2);
        assert_eq!(detect_family(0x413).unwrap().0, Family::F4);
        assert_eq!(detect_family(0x434).unwrap().0, Family::F4);
        assert_eq!(detect_family(0x441).unwrap().0, Family::F4);
        assert_eq!(detect_family(0x458).unwrap().0, Family::F4);
        assert_eq!(detect_family(0x463).unwrap().0, Family::F4);
    }

    #[test]
    fn f1_option_bytes_parse_and_expand_round_trip() {
        let raw = parse_f1_option_hex("A5FFFFFFFFFFFFFF").unwrap();
        let expanded = expand_f1_option_bytes(raw);
        assert_eq!(expanded, default_f1_option_bytes());
        assert_eq!(compress_f1_option_bytes_to_hex(&expanded), "A5FFFFFFFFFFFFFF");
        let parsed_from_16 = parse_f1_option_hex("A5 5A FF 00 FF 00 FF 00 FF 00 FF 00 FF 00 FF 00").unwrap();
        assert_eq!(parsed_from_16, raw);
        assert!(parse_f1_option_hex("ABCD").is_err());
    }
}
