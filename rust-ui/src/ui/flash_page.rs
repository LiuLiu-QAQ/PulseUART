use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt as _;
use gpui_kit::base::animation::{EffectTransition, ease_out_cubic};
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, Sizable,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    h_flex,
    input::Input,
    progress::Progress,
    scroll::ScrollableElement,
    select::Select,
    spinner::Spinner,
    tab::{Tab, TabBar},
    tag::Tag,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::backend;
use crate::model::{program_log_path, read_program_log_lines};
use crate::ui::{classify_flash_line_color, field};
use crate::{ActiveResize, IspSubTab, Page, PendingDangerAction, PulseUartApp};

impl PulseUartApp {
    pub(crate) fn render_firmware_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let path = self.settings.firmware_path.trim();
        let use_isp_formats =
            self.page == Page::WiredFlash && self.settings.wired_protocol == 1;
        let expected_format = if use_isp_formats {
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
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                        this.handle_dropped_firmware(paths.paths(), cx);
                    }))
                    .bg(cx.theme().muted.opacity(0.35))
                    .child(div().text_sm().font_medium().truncate().child(name))
                    .child(div().text_xs().text_color(muted).truncate().child(detail))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(muted.opacity(0.8))
                            .child(if use_isp_formats {
                                "支持拖入 .hex / .bin / .s19 固件文件"
                            } else {
                                "支持拖入 .bin 固件文件"
                            }),
                    ),
            )
            .when(!use_isp_formats, |this| {
                this.child(field(
                    "数据分包",
                    muted,
                    Select::new(&self.packet_size_select)
                        .w_full()
                        .disabled(self.flash_running),
                ))
            })
    }

    pub(crate) fn render_flash_output_card(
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
        let fg = cx.theme().foreground;
        let danger_fg = cx.theme().danger;
        let warning_fg = cx.theme().warning;
        let green_fg = cx.theme().green;
        let zebra_bg = cx.theme().muted.opacity(0.32);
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
                        let line_color = classify_flash_line_color(
                            &line, fg, danger_fg, warning_fg, green_fg,
                        );
                        let row_bg = if index % 2 == 1 {
                            zebra_bg
                        } else {
                            gpui_kit::hsla(0.0, 0.0, 0.0, 0.0)
                        };
                        Some(
                            h_flex()
                                .h(px(23.))
                                .w_full()
                                .px_2()
                                .items_center()
                                .bg(row_bg)
                                .font_family("Cascadia Mono")
                                .text_xs()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(line_color)
                                        .child(line),
                                ),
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
                    .child(Tag::secondary().outline().rounded_full().child(packet_text))
                    .child(
                        Button::new("copy-flash-log")
                            .ghost()
                            .small()
                            .icon(IconName::Copy)
                            .label("复制")
                            .tooltip("复制烧录日志")
                            .disabled(self.flash_log.is_empty())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.copy_flash_log(cx);
                            })),
                    )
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
                    .rounded(px(10.))
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().muted.opacity(0.32))
                    .child(
                        h_flex()
                            .items_end()
                            .gap_3()
                            .child(
                                div()
                                    .font_family("Cascadia Mono")
                                    .text_size(px(28.))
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
                                        h_flex()
                                            .items_center()
                                            .gap_1()
                                            .when(self.flash_running, |this| {
                                                this.child(
                                                    Spinner::new()
                                                        .xsmall()
                                                        .color(cx.theme().primary),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_xs()
                                                    .text_color(muted)
                                                    .truncate()
                                                    .child(self.flash_status.clone()),
                                            ),
                                    )
                                    .child(
                                        Progress::new("flash-progress")
                                            .value(percent)
                                            .loading(
                                                self.flash_running && self.flash_total_packets == 0,
                                            )
                                            .w_full(),
                                    )
                                    .when(self.flash_bytes_total > 0, |this| {
                                        let elapsed = if self.flash_running {
                                            self.flash_started_at
                                                .map(|t| t.elapsed().as_secs_f32())
                                                .unwrap_or(self.flash_elapsed_secs)
                                        } else {
                                            self.flash_elapsed_secs
                                        };
                                        let speed_text = if self.flash_speed_bps > 0.0 {
                                            backend::format_rate(self.flash_speed_bps)
                                        } else {
                                            "-- B/s".into()
                                        };
                                        let bytes_text = format!(
                                            "{} / {}",
                                            backend::format_bytes(self.flash_bytes_done as u64),
                                            backend::format_bytes(self.flash_bytes_total as u64)
                                        );
                                        let eta_text = self
                                            .flash_eta_secs
                                            .filter(|_| self.flash_running && percent < 100.0)
                                            .map(|s| format!(" · 剩余 ~{s:.1}s"));
                                        this.child(
                                            h_flex()
                                                .items_center()
                                                .gap_2()
                                                .font_family("Cascadia Mono")
                                                .text_size(px(11.))
                                                .child(
                                                    div()
                                                        .font_semibold()
                                                        .text_color(cx.theme().primary)
                                                        .child(speed_text),
                                                )
                                                .child(
                                                    div()
                                                        .text_color(muted)
                                                        .child(bytes_text),
                                                )
                                                .child(div().flex_1())
                                                .child(
                                                    div()
                                                        .text_color(muted)
                                                        .child(format!(
                                                            "已用 {:.1}s{}",
                                                            elapsed,
                                                            eta_text.unwrap_or_default()
                                                        )),
                                                ),
                                        )
                                    }),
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

    pub(crate) fn render_wired_flash_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.settings.wired_protocol == 1 {
            return self.render_stm_isp_page(window, cx);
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
            .gap_0()
            .p_4()
            .child(
                v_flex()
                    .w(px(self.settings.wired_sidebar_w))
                    .h_full()
                    .flex_shrink_0()
                    .gap_3()
                    .p_3()
                    .pr(px(16.))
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
                                    .tooltip("刷新串口列表")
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
            .child(self.render_v_splitter(
                "splitter-wired-sidebar",
                ActiveResize::WiredSidebar,
                ("split-wired-len", "split-wired-thick", "split-wired-t"),
                window,
                cx,
            ))
            .child(self.render_flash_output_card(
                "有线烧录进度",
                "WHEELTEC BootLoader · CRC16-XMODEM",
                "包",
                cx,
            ))
            .into_any_element()
    }

    pub(crate) fn render_stm_isp_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let running = self.flash_running;
        let entity = cx.entity();
        let sub_tabs = TabBar::new("stm-isp-sub-tabs")
            .underline()
            .selected_index(self.isp_sub_tab.index())
            .on_click(move |index, _, cx| {
                if let Some(tab) = IspSubTab::ALL.get(*index).copied() {
                    entity.update(cx, |this, cx| {
                        this.isp_sub_tab = tab;
                        this.pending_danger = None;
                        if tab == IspSubTab::History {
                            this.program_logs = read_program_log_lines(200);
                        }
                        cx.notify();
                    });
                }
            })
            .children(
                IspSubTab::ALL
                    .into_iter()
                    .map(|tab| Tab::new().label(tab.label())),
            );

        let danger_banner = self.pending_danger.clone().map(|action| {
            let is_high_risk = matches!(action, PendingDangerAction::ReadoutProtect);
            let accent = if is_high_risk {
                cx.theme().danger
            } else {
                cx.theme().warning
            };
            v_flex()
                .gap_2()
                .p_2()
                .rounded(px(8.))
                .border_1()
                .border_color(accent.opacity(0.65))
                .bg(accent.opacity(0.12))
                .child(
                    h_flex()
                        .items_center()
                        .gap_1()
                        .child(Icon::new(IconName::TriangleAlert).size_4().text_color(accent))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(accent)
                                .child(action.title()),
                        ),
                )
                .child(div().text_xs().text_color(muted).child(action.warning()))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("confirm-danger-action")
                                .danger()
                                .small()
                                .label(action.confirm_label())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.confirm_danger_action(cx);
                                })),
                        )
                        .child(
                            Button::new("cancel-danger-action")
                                .outline()
                                .small()
                                .label("取消")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_danger_action(cx);
                                })),
                        ),
                )
        });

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

        let body: AnyElement = match self.isp_sub_tab {
            IspSubTab::Basic => v_flex()
                .flex_1()
                .min_h_0()
                .gap_3()
                .pr(px(16.))
                .overflow_y_scrollbar()
                .child(field(
                    "烧录协议",
                    muted,
                    Select::new(&self.wired_protocol_select)
                        .w_full()
                        .disabled(running),
                ))
                .child(self.render_firmware_picker(cx))
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Checkbox::new("isp-reload-before-flash")
                                .label("编程前自动重载固件")
                                .checked(self.settings.isp_reload_before_flash)
                                .disabled(running)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    this.settings.isp_reload_before_flash = *checked;
                                    this.settings.save();
                                    cx.notify();
                                })),
                        )
                        .child(div().flex_1())
                        .child(
                            Button::new("import-flymcu-ini")
                                .outline()
                                .small()
                                .icon(IconName::FolderOpen)
                                .label("导入 INI")
                                .disabled(running)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.import_flymcu_ini(window, cx);
                                })),
                        ),
                )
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
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    this.settings.isp_verify = *checked;
                                    this.settings.save();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Checkbox::new("isp-run-after")
                                .label("编程后执行")
                                .checked(self.settings.isp_run_after)
                                .disabled(running)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    this.settings.isp_run_after = *checked;
                                    this.settings.save();
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    Checkbox::new("isp-write-options")
                        .label("写入选项字节（仅 STM32F1，使用“选项字节”页配置）")
                        .checked(self.settings.isp_write_default_options)
                        .disabled(running)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            this.settings.isp_write_default_options = *checked;
                            this.settings.save();
                            cx.notify();
                        })),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(px(8.))
                        .bg(cx.theme().muted.opacity(0.45))
                        .text_xs()
                        .text_color(muted)
                        .child("8E1 自动同步 0x7F；兼容 STM32F1 / F2 / F4 系统 BootLoader")
                        .child("F2/F4 检测到 RDP Level 1 时自动执行 0x92 恢复并重新同步；Level 2（0xCC）会提前拦截。")
                        .child("支持导入原版 FlyMcu2188Config.ini 参数，并在“烧录历史”页查看 ProgramLogs.txt。"),
                )
                .into_any_element(),
            IspSubTab::Options => {
                let chip_label = if self.last_option_model.is_empty() {
                    "尚未读取器件选项字节（点击下方“读取选项字节”或“读器件”）".to_string()
                } else {
                    format!(
                        "{}（{}，PID 0x{:04X}）",
                        self.last_option_model,
                        self.last_option_family,
                        self.last_option_pid.unwrap_or(0)
                    )
                };
                let rdp_label = match self.last_option_rdp {
                    Some(rdp) if self.last_option_family == "STM32F1" => {
                        if rdp == 0xA5 {
                            format!("RDP = 0x{rdp:02X}（未保护）")
                        } else {
                            format!("RDP = 0x{rdp:02X}（已启用读保护）")
                        }
                    }
                    Some(0xAA) => "RDP = 0xAA（Level 0，未保护）".to_string(),
                    Some(0xCC) => "RDP = 0xCC（Level 2，永久锁定不可解除）".to_string(),
                    Some(rdp) => format!("RDP = 0x{rdp:02X}（Level 1，已保护）"),
                    None => "RDP：未读取".to_string(),
                };
                let raw_hex = if self.last_option_bytes.is_empty() {
                    "—".to_string()
                } else {
                    self.last_option_bytes
                        .iter()
                        .map(|b| format!("{:02X}", b))
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .pr(px(16.))
                    .overflow_y_scrollbar()
                    .child(
                        v_flex()
                            .gap_1()
                            .p_2()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(cx.theme().border)
                            .bg(cx.theme().muted.opacity(0.35))
                            .child(div().text_xs().font_semibold().child("最近读取状态"))
                            .child(div().text_xs().text_color(muted).child(chip_label))
                            .child(div().text_xs().child(rdp_label))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(format!("原始 16 字节：{raw_hex}")),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .p_2()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(cx.theme().border)
                            .child(div().text_xs().font_semibold().child("STM32F1 选项字节（8 字节逻辑值，写入时自动补反码）"))
                            .child(div().text_xs().text_color(muted).child("顺序：RDP USER DATA0 DATA1 WRP0 WRP1 WRP2 WRP3"))
                            .child(Input::new(&self.isp_f1_option_input).w_full().disabled(running))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        Button::new("opt-f1-default")
                                            .outline()
                                            .small()
                                            .label("设为默认 A5")
                                            .disabled(running)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let val = "A5FFFFFFFFFFFFFF".to_string();
                                                this.settings.isp_f1_option_hex = val.clone();
                                                this.settings.save();
                                                this.isp_f1_option_input.update(cx, |s, cx| {
                                                    s.set_value(val, window, cx);
                                                });
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("opt-f1-read")
                                            .outline()
                                            .small()
                                            .label("读取选项字节")
                                            .disabled(running)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.start_stm_isp_read_options(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("opt-f1-write")
                                            .primary()
                                            .small()
                                            .label("写入 F1")
                                            .disabled(running)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.start_stm_isp_write_f1_options(cx);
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
                            .text_xs()
                            .text_color(muted)
                            .child("STM32F2 / F4 安全策略：")
                            .child("为避免误写导致芯片进入不可逆的 Level 2（0xCC），本页对 F2/F4 仅提供选项字节读取与状态解析。")
                            .child("如需修改 F2/F4 的读/写保护，请切换到“保护与恢复”子页使用标准 AN3155 命令（0x92 / 0x82 / 0x73）。")
                            .child(format!("INI 参考 F2/F4 值：{}", self.settings.isp_f4_option_hex)),
                    )
                    .into_any_element()
            }
            IspSubTab::Protection => v_flex()
                .flex_1()
                .min_h_0()
                .gap_2()
                .pr(px(16.))
                .overflow_y_scrollbar()
                .child(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(cx.theme().border)
                        .child(div().text_xs().font_semibold().child("全片擦除（F1: 0x43 / F2,F4: 0x44）"))
                        .child(div().text_xs().text_color(muted).child("清空全部主 FLASH。若 F2/F4 处于 RDP Level 1，将自动走 V0.2188 的 0x92 恢复流程。"))
                        .child(
                            Button::new("prot-erase")
                                .outline()
                                .small()
                                .label("执行全片擦除")
                                .disabled(running)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.request_danger_action(PendingDangerAction::EraseChip, cx);
                                })),
                        ),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(cx.theme().border)
                        .child(div().text_xs().font_semibold().child("解除读保护（READOUT_UNPROTECT 0x92）"))
                        .child(div().text_xs().text_color(muted).child("解除 Level 1 读保护并自动全片擦除，完成后自动复位并重新同步 0x7F。Level 2（0xCC）不可解除。"))
                        .child(
                            Button::new("prot-read-unprotect")
                                .outline()
                                .small()
                                .label("解除读保护（0x92）")
                                .disabled(running)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.request_danger_action(PendingDangerAction::UnprotectChip, cx);
                                })),
                        ),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(cx.theme().border)
                        .child(div().text_xs().font_semibold().child("解除写保护（WRITE_UNPROTECT 0x73）"))
                        .child(div().text_xs().text_color(muted).child("清除全部扇区写保护（WRP），芯片完成后会自动复位并重新同步。"))
                        .child(
                            Button::new("prot-write-unprotect")
                                .outline()
                                .small()
                                .label("解除写保护（0x73）")
                                .disabled(running)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.request_danger_action(PendingDangerAction::WriteUnprotect, cx);
                                })),
                        ),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(cx.theme().danger.opacity(0.45))
                        .bg(cx.theme().danger.opacity(0.06))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(cx.theme().danger)
                                .child("启用读保护 Level 1（READOUT_PROTECT 0x82）"),
                        )
                        .child(div().text_xs().text_color(muted).child("启用后将禁止读取芯片 FLASH。以后若需重烧或读取，必须先解除读保护并全片擦除。"))
                        .child(
                            Button::new("prot-read-protect")
                                .danger()
                                .small()
                                .label("启用读保护（0x82）")
                                .disabled(running)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.request_danger_action(PendingDangerAction::ReadoutProtect, cx);
                                })),
                        ),
                )
                .into_any_element(),
            IspSubTab::History => {
                let path_text = program_log_path().display().to_string();
                let mut list = v_flex().gap_1();
                if self.program_logs.is_empty() {
                    list = list.child(
                        div()
                            .p_2()
                            .text_xs()
                            .text_color(muted)
                            .child("暂无烧录历史记录。成功或失败的编程操作会自动追加到 ProgramLogs.txt。"),
                    );
                } else {
                    for line in self.program_logs.iter().take(120) {
                        let color = if line.contains("Program Success") {
                            cx.theme().green
                        } else if line.contains("Program Failed") {
                            cx.theme().danger
                        } else {
                            cx.theme().foreground
                        };
                        list = list.child(
                            div()
                                .p_1()
                                .rounded(px(6.))
                                .bg(cx.theme().muted.opacity(0.35))
                                .text_xs()
                                .text_color(color)
                                .child(line.clone()),
                        );
                    }
                }
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().text_xs().text_color(muted).truncate().child(path_text))
                            .child(
                                Button::new("prog-log-refresh")
                                    .outline()
                                    .small()
                                    .icon(IconName::RefreshCw)
                                    .label("刷新")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.reload_program_logs(cx);
                                    })),
                            )
                            .child(
                                Button::new("prog-log-open")
                                    .outline()
                                    .small()
                                    .icon(IconName::Folder)
                                    .label("定位")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_program_log_folder(cx);
                                    })),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_h_0()
                            .pr(px(16.))
                            .overflow_y_scrollbar()
                            .child(list),
                    )
                    .into_any_element()
            }
        };

        let mut left_panel = v_flex()
            .w(px(self.settings.wired_sidebar_w))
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
                                    .child("FlyMcu V0.2188 全功能兼容 · USART ISP"),
                            ),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("refresh-stm-isp-ports")
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .tooltip("刷新串口列表")
                            .disabled(running)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.refresh_ports(window, cx);
                            })),
                    ),
            )
            .child(sub_tabs)
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .mr(px(-12.))
                    .overflow_hidden()
                    .child(if self.settings.reduced_motion {
                        v_flex()
                            .size_full()
                            .min_h_0()
                            .overflow_hidden()
                            .child(body)
                            .into_any_element()
                    } else {
                        EffectTransition::new(Duration::from_millis(180))
                            .ease(ease_out_cubic)
                            .slide_y(px(5.), px(0.))
                            .fade(0.0, 1.0)
                            .apply(
                                v_flex()
                                    .size_full()
                                    .min_h_0()
                                    .overflow_hidden()
                                    .child(body),
                                ("isp-sub-tab-transition", self.isp_sub_tab.index() as u64),
                            )
                            .into_any_element()
                    }),
            );

        if let Some(banner) = danger_banner {
            left_panel = left_panel.child(banner);
        }

        if self.isp_sub_tab == IspSubTab::Basic {
            left_panel = left_panel
                .child(
                    h_flex()
                        .w_full()
                        .gap_1p5()
                        .child(
                            Button::new("isp-chip-info")
                                .outline()
                                .small()
                                .flex_1()
                                .icon(IconName::Cpu)
                                .label("读器件")
                                .disabled(running)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.start_stm_isp_chip_info(cx);
                                })),
                        )
                        .child(
                            Button::new("isp-run-app")
                                .outline()
                                .small()
                                .flex_1()
                                .icon(IconName::Play)
                                .label("运行 GO")
                                .disabled(running)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.start_stm_isp_run_app(cx);
                                })),
                        )
                        .child(
                            Button::new("isp-read-flash")
                                .outline()
                                .small()
                                .flex_1()
                                .icon(IconName::HardDrive)
                                .label("读 FLASH")
                                .disabled(running)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.start_stm_isp_read_flash(cx);
                                })),
                        )
                        .child(
                            Button::new("isp-erase-chip")
                                .danger()
                                .outline()
                                .small()
                                .flex_1()
                                .icon(IconName::Eraser)
                                .label("清芯片")
                                .disabled(running)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.request_danger_action(PendingDangerAction::EraseChip, cx);
                                })),
                        ),
                )
                .child(primary_control);
        }

        h_flex()
            .size_full()
            .min_h_0()
            .items_start()
            .gap_0()
            .p_4()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.handle_dropped_firmware(paths.paths(), cx);
            }))
            .child(left_panel)
            .child(self.render_v_splitter(
                "splitter-isp-sidebar",
                ActiveResize::WiredSidebar,
                ("split-isp-len", "split-isp-thick", "split-isp-t"),
                window,
                cx,
            ))
            .child(self.render_flash_output_card(
                "STM32 ISP 进度",
                "FlyMcu V0.2188 兼容 · 0x7F 同步 · 8E1 · F1/F2/F4",
                "块",
                cx,
            ))
            .into_any_element()
    }

    pub(crate) fn render_wireless_flash_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
            .gap_0()
            .p_4()
            .child(
                v_flex()
                    .w(px(self.settings.wireless_sidebar_w))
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
                                    .tooltip("刷新串口列表")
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
                            .mr(px(-12.))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_h_0()
                                    .gap_3()
                                    .pr(px(16.))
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
                            ),
                    )
                    .child(controls),
            )
            .child(self.render_v_splitter(
                "splitter-wireless-sidebar",
                ActiveResize::WirelessSidebar,
                ("split-wl-len", "split-wl-thick", "split-wl-t"),
                window,
                cx,
            ))
            .child(self.render_flash_output_card(
                "无线烧录进度",
                "经典蓝牙 SPP + Wi-Fi TCP · 同一 BootLoader 协议",
                "包",
                cx,
            ))
    }

}
