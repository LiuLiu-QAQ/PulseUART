use std::time::Instant;

use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, Sizable,
    button::{Button, ButtonVariants},
    chart::AreaChart,
    checkbox::Checkbox,
    h_flex,
    input::{Input, Textarea},
    scroll::ScrollableElement,
    select::Select,
    spinner::Spinner,
    tag::Tag,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::PulseUartApp;
use crate::backend;
use crate::model::{self, DisplayMode};
use crate::ui::{build_sparkline_points, classify_serial_line_color, field};

impl PulseUartApp {
    pub(crate) fn render_log_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = self.visible_snapshot.clone();
        let count = entries.len();
        let fg = cx.theme().foreground;
        let muted = cx.theme().muted_foreground;
        let zebra_bg = cx.theme().muted.opacity(0.32);
        let danger_fg = cx.theme().danger;
        let warning_fg = cx.theme().warning;
        let green_fg = cx.theme().green;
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
                        let line_color = classify_serial_line_color(
                            &message, fg, danger_fg, warning_fg, green_fg,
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
                                .gap_2()
                                .bg(row_bg)
                                .font_family("Cascadia Mono")
                                .text_xs()
                                .child(
                                    div()
                                        .w(px(172.))
                                        .flex_shrink_0()
                                        .text_color(muted)
                                        .child(timestamp),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(line_color)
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

    pub(crate) fn render_send_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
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
                            .child("支持文本 / HEX / 定时发送（Ctrl+Enter 发送）"),
                    )
                    .child(div().flex_1())
                    .child(div().text_xs().text_color(muted).child(timed_status)),
            )
            .when(!self.settings.send_history.is_empty(), |this| {
                let history_items: Vec<String> =
                    self.settings.send_history.iter().take(5).cloned().collect();
                this.child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .overflow_x_hidden()
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(10.5))
                                .text_color(muted)
                                .child("历史："),
                        )
                        .children(history_items.into_iter().enumerate().map(|(idx, cmd)| {
                            let preview: String = if cmd.chars().count() > 16 {
                                let head: String = cmd.chars().take(15).collect();
                                format!("{head}…")
                            } else {
                                cmd.replace('\n', "↵")
                            };
                            Button::new(("send-history-chip", idx))
                                .outline()
                                .small()
                                .label(preview)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let value = cmd.clone();
                                    this.send_input.update(cx, |state, cx| {
                                        state.set_value(value, window, cx);
                                    });
                                    cx.notify();
                                }))
                        })),
                )
            })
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

    pub(crate) fn render_config_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .when(
                        self.ports
                            .iter()
                            .all(|port| port.name != self.settings.port_name),
                        |this| {
                            this.child(
                                div()
                                    .px_2p5()
                                    .py_1p5()
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .bg(cx.theme().muted.opacity(0.28))
                                    .text_size(px(11.))
                                    .text_color(muted)
                                    .child("未检测到串口 · 插入设备后自动识别型号、VID:PID 与挂载路径"),
                            )
                        },
                    )
                    .when_some(
                        self.ports
                            .iter()
                            .find(|port| port.name == self.settings.port_name)
                            .cloned(),
                        |this, port| {
                            let chip_or_kind = port
                                .chip_hint
                                .clone()
                                .unwrap_or_else(|| port.kind.clone());
                            let chain_text = if port.parent_chain.is_empty() {
                                None
                            } else {
                                Some(port.parent_chain.join(" → "))
                            };
                            this.child(
                                v_flex()
                                    .gap_1()
                                    .px_2p5()
                                    .py_2()
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .bg(cx.theme().muted.opacity(0.35))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_medium()
                                                    .text_color(cx.theme().foreground)
                                                    .truncate()
                                                    .child(chip_or_kind),
                                            )
                                            .child(div().flex_1())
                                            .when_some(port.vid_pid.clone(), |row, vp| {
                                                row.child(
                                                    div()
                                                        .font_family("Cascadia Mono")
                                                        .text_size(px(10.5))
                                                        .text_color(cx.theme().primary)
                                                        .child(vp),
                                                )
                                            }),
                                    )
                                    .when_some(port.serial_number.clone(), |card, sn| {
                                        card.child(
                                            div()
                                                .font_family("Cascadia Mono")
                                                .text_size(px(10.))
                                                .text_color(muted)
                                                .truncate()
                                                .child(format!("SN: {sn}")),
                                        )
                                    })
                                    .when_some(chain_text, |card, chain| {
                                        card.child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(muted)
                                                .child(format!("↳ {chain}")),
                                        )
                                    }),
                            )
                        },
                    )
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


    pub(crate) fn render_telemetry_strip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let card_bg = cx.theme().background;
        let border = cx.theme().border;
        let rx_color = cx.theme().primary;
        let tx_color = cx.theme().green;
        let rx_points = build_sparkline_points(&self.rx_history, 32);
        let tx_points = build_sparkline_points(&self.tx_history, 32);
        let rx_chart = AreaChart::new(rx_points)
            .id("debug-rx-sparkline")
            .x(|p| p.idx.clone())
            .y(|p| p.val)
            .stroke(rx_color)
            .fill(rx_color.opacity(0.18))
            .x_axis(false)
            .y_axis(false)
            .grid(false)
            .interactive(false)
            .appear(false)
            .linear();
        let tx_chart = AreaChart::new(tx_points)
            .id("debug-tx-sparkline")
            .x(|p| p.idx.clone())
            .y(|p| p.val)
            .stroke(tx_color)
            .fill(tx_color.opacity(0.18))
            .x_axis(false)
            .y_axis(false)
            .grid(false)
            .interactive(false)
            .appear(false)
            .linear();

        let (link_title, link_sub, link_color, link_active) = if self.opening {
            ("连接中".to_string(), "正在打开串口…".to_string(), cx.theme().yellow, true)
        } else if let Some(active) = &self.active {
            (
                active.info.port_label.clone(),
                active.info.serial_summary.clone(),
                cx.theme().green,
                false,
            )
        } else {
            (
                "未连接".to_string(),
                format!(
                    "{} · {} · {}",
                    self.settings.baud,
                    self.settings.encoding.label(),
                    if self.settings.display_mode == DisplayMode::Hex {
                        "HEX"
                    } else {
                        "文本"
                    }
                ),
                muted,
                false,
            )
        };

        let filter_active = self.compiled_filter.is_some();

        h_flex()
            .w_full()
            .gap_3()
            .flex_shrink_0()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h(px(74.))
                    .px_3()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(border)
                    .bg(card_bg)
                    .child(
                        v_flex()
                            .flex_shrink_0()
                            .w(px(108.))
                            .gap_0()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(div().size(px(6.)).rounded_full().bg(rx_color))
                                    .child(div().text_xs().text_color(muted).child("接收速率")),
                            )
                            .child(
                                div()
                                    .font_family("Cascadia Mono")
                                    .text_base()
                                    .font_semibold()
                                    .child(backend::format_rate(self.rx_rate)),
                            )
                            .child(
                                div()
                                    .font_family("Cascadia Mono")
                                    .text_xs()
                                    .text_color(muted)
                                    .child(format!("累计 {}", backend::format_bytes(self.received_bytes))),
                            ),
                    )
                    .child(div().flex_1().min_w_0().h(px(50.)).child(rx_chart)),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h(px(74.))
                    .px_3()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(border)
                    .bg(card_bg)
                    .child(
                        v_flex()
                            .flex_shrink_0()
                            .w(px(108.))
                            .gap_0()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(div().size(px(6.)).rounded_full().bg(tx_color))
                                    .child(div().text_xs().text_color(muted).child("发送速率")),
                            )
                            .child(
                                div()
                                    .font_family("Cascadia Mono")
                                    .text_base()
                                    .font_semibold()
                                    .child(backend::format_rate(self.tx_rate)),
                            )
                            .child(
                                div()
                                    .font_family("Cascadia Mono")
                                    .text_xs()
                                    .text_color(muted)
                                    .child(format!("累计 {}", backend::format_bytes(self.sent_bytes))),
                            ),
                    )
                    .child(div().flex_1().min_w_0().h(px(50.)).child(tx_chart)),
            )
            .child(
                v_flex()
                    .w(px(164.))
                    .flex_shrink_0()
                    .h(px(74.))
                    .px_3()
                    .py_2()
                    .justify_between()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(border)
                    .bg(card_bg)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child("日志缓存"))
                            .child(div().flex_1())
                            .when(filter_active, |this| {
                                this.child(Tag::primary().outline().rounded_full().child("筛选中"))
                            }),
                    )
                    .child(
                        div()
                            .font_family("Cascadia Mono")
                            .text_base()
                            .font_semibold()
                            .child(format!("{} / {}", self.visible.len(), self.history.len())),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(format!("总计 {} 条", self.total_entries)),
                    ),
            )
            .child(
                v_flex()
                    .w(px(210.))
                    .flex_shrink_0()
                    .h(px(74.))
                    .px_3()
                    .py_2()
                    .justify_between()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(border)
                    .bg(card_bg)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child("链路状态"))
                            .child(div().flex_1())
                            .when(link_active, |this| {
                                this.child(Spinner::new().xsmall().color(link_color))
                            })
                            .when(!link_active, |this| {
                                this.child(div().size(px(7.)).rounded_full().bg(link_color))
                            }),
                    )
                    .child(div().text_sm().font_semibold().truncate().child(link_title))
                    .child(div().text_xs().text_color(muted).truncate().child(link_sub)),
            )
    }

    pub(crate) fn render_debug_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .child(self.render_telemetry_strip(cx))
                    .child(self.render_log_card(cx))
                    .child(self.render_send_card(cx)),
            )
            .child(self.render_config_card(cx))
    }

}
