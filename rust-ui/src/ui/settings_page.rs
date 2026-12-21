use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable,
    button::{Button, ButtonVariants},
    h_flex,
    scroll::ScrollableElement,
    switch::Switch,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::PulseUartApp;
use crate::model::{self, LOG_BUFFER_OPTIONS, TimestampFormat};
use crate::ui::wired_protocol_label_index;

impl PulseUartApp {
    pub(crate) fn render_settings_page(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let card_bg = cx.theme().background;
        let card_border = cx.theme().border;
        let primary = cx.theme().primary;
        let danger = cx.theme().danger;
        let warning = cx.theme().warning;
        let fg = cx.theme().foreground;
        let hover_bg = cx.theme().muted.opacity(0.65);
        let vp_w = f32::from(window.viewport_size().width);
        let content_w = (vp_w - 40.0).clamp(640.0, 920.0);
        let dark = cx.theme().mode.is_dark();
        let reduced_motion = self.settings.reduced_motion;
        let show_grid = self.settings.show_rate_chart_grid;
        let confirm_danger = self.settings.confirm_danger_actions;
        let save_raw = self.save_raw;
        let auto_scroll = self.auto_scroll;
        let log_limit = self.settings.log_buffer_limit;
        let ts_fmt = self.settings.timestamp_format;
        let wired_proto = self.settings.wired_protocol;
        let settings_file = model::settings_path().to_string_lossy().to_string();
        let export_dir = self.settings.export_dir.clone();

        let section_card =
            |icon: IconName, title: &'static str, subtitle: &'static str, body: Vec<AnyElement>| {
                v_flex()
                    .w_full()
                    .gap_3()
                    .p_4()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(card_border)
                    .bg(card_bg)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2p5()
                            .child(
                                div()
                                    .size(px(30.))
                                    .flex_shrink_0()
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(card_border)
                                    .bg(hover_bg)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Icon::new(icon).size(px(15.)).text_color(primary)),
                            )
                            .child(
                                v_flex()
                                    .gap_0()
                                    .child(div().text_sm().font_semibold().text_color(fg).child(title))
                                    .child(div().text_xs().text_color(muted).child(subtitle)),
                            ),
                    )
                    .child(div().h_px().w_full().bg(card_border))
                    .children(body)
            };

        let row = |title: &'static str, desc: &'static str, control: AnyElement| -> AnyElement {
            h_flex()
                .w_full()
                .items_center()
                .gap_4()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(div().text_sm().font_medium().text_color(fg).child(title))
                        .child(div().text_xs().text_color(muted).child(desc)),
                )
                .child(control)
                .into_any_element()
        };

        let pill_btn = move |id: (&'static str, usize), label: String, active: bool| {
            div()
                .id(id)
                .px_2p5()
                .py_1()
                .rounded(px(6.))
                .cursor_pointer()
                .text_xs()
                .when(active, |s| {
                    s.font_semibold()
                        .bg(card_bg)
                        .text_color(primary)
                        .border_1()
                        .border_color(primary.opacity(0.35))
                })
                .when(!active, |s| {
                    s.text_color(muted)
                        .border_1()
                        .border_color(gpui_kit::hsla(0.0, 0.0, 0.0, 0.0))
                        .hover(move |h| h.text_color(fg))
                })
                .child(label)
        };

        // --- Card 1: 外观与性能 ---
        let appearance_card = section_card(
            IconName::Palette,
            "外观与性能",
            "主题配色、动效开销与窗口分栏偏好",
            vec![
                row(
                    "深色主题",
                    "与顶部导航栏主题按钮实时同步",
                    Switch::new("settings-dark-theme")
                        .checked(dark)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_theme(window, cx);
                        }))
                        .into_any_element(),
                ),
                row(
                    "精简动效（低开销）",
                    "关闭页面切换、搜索框展开、分隔条与名片过渡，进一步降低 GPU 开销",
                    Switch::new("settings-reduced-motion")
                        .checked(reduced_motion)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.reduced_motion = !this.settings.reduced_motion;
                            this.settings.save();
                            this.status = if this.settings.reduced_motion {
                                "已启用精简动效模式。".into()
                            } else {
                                "已恢复标准动效模式。".into()
                            };
                            cx.notify();
                        }))
                        .into_any_element(),
                ),
                row(
                    "窗口与分栏布局",
                    "将调试、有线烧录与无线烧录的侧边栏宽度及发送区高度恢复为默认",
                    Button::new("settings-reset-layout")
                        .outline()
                        .small()
                        .icon(IconName::RotateCw)
                        .label("恢复默认布局")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reset_layout_defaults(cx);
                        }))
                        .into_any_element(),
                ),
            ],
        );

        // --- Card 2: 串口与日志 ---
        let buffer_pills = h_flex()
            .gap_0p5()
            .p_0p5()
            .rounded(px(8.))
            .border_1()
            .border_color(card_border)
            .bg(cx.theme().muted.opacity(0.6))
            .children(LOG_BUFFER_OPTIONS.into_iter().enumerate().map(|(i, limit)| {
                pill_btn(("set-buf", i), format!("{limit}"), log_limit == limit).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.settings.log_buffer_limit = limit;
                        this.settings.save();
                        this.trim_history_to_limit();
                        this.status = format!("日志缓存上限已设为 {limit} 条。");
                        cx.notify();
                    }),
                )
            }));

        let ts_pills = h_flex()
            .gap_0p5()
            .p_0p5()
            .rounded(px(8.))
            .border_1()
            .border_color(card_border)
            .bg(cx.theme().muted.opacity(0.6))
            .children(TimestampFormat::ALL.into_iter().enumerate().map(|(i, fmt)| {
                pill_btn(("set-ts", i), fmt.label().to_string(), ts_fmt == fmt).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.settings.timestamp_format = fmt;
                        this.settings.save();
                        cx.notify();
                    }),
                )
            }));

        let serial_card = section_card(
            IconName::Terminal,
            "串口与日志",
            "控制内存占用、日志显示格式与默认保存位置",
            vec![
                row(
                    "日志缓存上限",
                    "超出上限时自动丢弃最早记录，避免长时间抓包占用过多内存",
                    buffer_pills.into_any_element(),
                ),
                row(
                    "时间戳格式",
                    "切换接收日志左侧时间戳的显示精度或隐藏以节省横向空间",
                    ts_pills.into_any_element(),
                ),
                row(
                    "速率卡片网格与峰值",
                    "在接收 / 发送速率背景中显示任务管理器风格网格线与峰值标签",
                    Switch::new("settings-rate-grid")
                        .checked(show_grid)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.show_rate_chart_grid =
                                !this.settings.show_rate_chart_grid;
                            this.settings.save();
                            cx.notify();
                        }))
                        .into_any_element(),
                ),
                row(
                    "同时保存原始数据（.bin）",
                    "打开串口时额外记录未经编码转换的原始字节流",
                    Switch::new("settings-save-raw")
                        .checked(save_raw)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.save_raw = !this.save_raw;
                            this.settings.save_raw = this.save_raw;
                            this.settings.save();
                            cx.notify();
                        }))
                        .into_any_element(),
                ),
                row(
                    "自动滚动到最新日志",
                    "收到新数据时自动定位到接收日志底部",
                    Switch::new("settings-auto-scroll")
                        .checked(auto_scroll)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.auto_scroll = !this.auto_scroll;
                            this.settings.auto_scroll = this.auto_scroll;
                            this.settings.save();
                            if this.auto_scroll {
                                this.log_scroll.scroll_to_bottom();
                            }
                            cx.notify();
                        }))
                        .into_any_element(),
                ),
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_medium()
                            .text_color(fg)
                            .child("默认日志导出目录"),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .px_2p5()
                                    .py_1p5()
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(card_border)
                                    .bg(cx.theme().muted.opacity(0.45))
                                    .font_family("Cascadia Mono")
                                    .text_xs()
                                    .text_color(muted)
                                    .child(export_dir),
                            )
                            .child(
                                Button::new("settings-choose-export")
                                    .outline()
                                    .small()
                                    .icon(IconName::FolderOpen)
                                    .label("选择")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.choose_export_dir(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("settings-open-export")
                                    .ghost()
                                    .small()
                                    .icon(IconName::Folder)
                                    .tooltip("打开日志目录")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_log_folder(cx);
                                    })),
                            )
                            .child(
                                Button::new("settings-default-export")
                                    .ghost()
                                    .small()
                                    .label("默认")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings.export_dir = model::default_export_dir()
                                            .to_string_lossy()
                                            .to_string();
                                        this.settings.save();
                                        this.status = format!(
                                            "导出目录已恢复为：{}",
                                            this.settings.export_dir
                                        );
                                        cx.notify();
                                    })),
                            ),
                    )
                    .into_any_element(),
            ],
        );

        // --- Card 3: 烧录与安全 ---
        let proto_pills = h_flex()
            .gap_0p5()
            .p_0p5()
            .rounded(px(8.))
            .border_1()
            .border_color(card_border)
            .bg(cx.theme().muted.opacity(0.6))
            .child(
                pill_btn(("set-proto", 1), "STM32 ISP / FlyMcu".into(), wired_proto == 1)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.settings.wired_protocol = 1;
                        this.settings.save();
                        this.wired_protocol_select.update(cx, |state, cx| {
                            state.set_selected_index(
                                Some(gpui_kit::component::IndexPath::new(
                                    wired_protocol_label_index(1),
                                )),
                                window,
                                cx,
                            );
                        });
                        cx.notify();
                    })),
            )
            .child(
                pill_btn(("set-proto", 0), "IAP（WHEELTEC 兼容）".into(), wired_proto == 0).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.settings.wired_protocol = 0;
                        this.settings.save();
                        this.wired_protocol_select.update(cx, |state, cx| {
                            state.set_selected_index(
                                Some(gpui_kit::component::IndexPath::new(
                                    wired_protocol_label_index(0),
                                )),
                                window,
                                cx,
                            );
                        });
                        cx.notify();
                    }),
                ),
            );

        let mut flash_rows = vec![
            row(
                "默认有线烧录协议",
                "决定打开“有线烧录”页面时默认显示的协议面板",
                proto_pills.into_any_element(),
            ),
            row(
                "高危操作二次确认",
                "在全片擦除、启用/解除读写保护或写入选项字节前弹出确认栏（建议开启）",
                Switch::new("settings-confirm-danger")
                    .checked(confirm_danger)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.confirm_danger_actions =
                            !this.settings.confirm_danger_actions;
                        this.settings.save();
                        cx.notify();
                    }))
                    .into_any_element(),
            ),
        ];
        if !confirm_danger {
            flash_rows.push(
                h_flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(warning.opacity(0.45))
                    .bg(warning.opacity(0.10))
                    .child(Icon::new(IconName::TriangleAlert).small().text_color(warning))
                    .child(
                        div()
                            .text_xs()
                            .text_color(warning)
                            .child("已关闭二次确认：点击擦除或保护按钮将直接下发硬件指令，请谨慎操作。"),
                    )
                    .into_any_element(),
            );
        }
        let flash_card = section_card(
            IconName::Plug,
            "烧录与安全",
            "默认烧录模式与硬件高危指令防误触保护",
            flash_rows,
        );

        // --- Card 4: 配置与数据 ---
        let mut data_rows = vec![
            v_flex()
                .w_full()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_medium()
                        .text_color(fg)
                        .child("本地配置文件"),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .px_2p5()
                                .py_1p5()
                                .rounded(px(8.))
                                .border_1()
                                .border_color(card_border)
                                .bg(cx.theme().muted.opacity(0.45))
                                .font_family("Cascadia Mono")
                                .text_xs()
                                .text_color(muted)
                                .child(settings_file),
                        )
                        .child(
                            Button::new("settings-open-dir")
                                .outline()
                                .small()
                                .icon(IconName::FolderOpen)
                                .label("打开配置目录")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_settings_folder(cx);
                                })),
                        ),
                )
                .into_any_element(),
            row(
                "恢复默认设置",
                "仅重置软件偏好设置与布局尺寸，不会删除已保存的串口日志或烧录记录",
                Button::new("settings-reset-all")
                    .danger()
                    .outline()
                    .small()
                    .icon(IconName::Eraser)
                    .label("恢复默认设置")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.confirm_reset_settings = true;
                        cx.notify();
                    }))
                    .into_any_element(),
            ),
        ];
        if self.confirm_reset_settings {
            data_rows.push(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(danger.opacity(0.45))
                    .bg(danger.opacity(0.08))
                    .child(Icon::new(IconName::TriangleAlert).small().text_color(danger))
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(danger)
                            .child("确认将全部偏好设置恢复为默认值？已保存的日志不受影响。"),
                    )
                    .child(
                        Button::new("settings-reset-cancel")
                            .outline()
                            .small()
                            .label("取消")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_reset_settings = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("settings-reset-confirm")
                            .danger()
                            .small()
                            .label("确认恢复")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.reset_all_settings(window, cx);
                            })),
                    )
                    .into_any_element(),
            );
        }
        let data_card = section_card(
            IconName::FolderOpen,
            "配置与数据",
            "定位本地配置 JSON 与一键重置偏好",
            data_rows,
        );

        v_flex()
            .size_full()
            .min_h_0()
            .items_center()
            .px_4()
            .py_5()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .w(px(content_w))
                    .flex_shrink_0()
                    .gap_3()
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(38.))
                                    .flex_shrink_0()
                                    .rounded(px(10.))
                                    .border_1()
                                    .border_color(card_border)
                                    .bg(card_bg)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::Settings)
                                            .size(px(20.))
                                            .text_color(primary),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0()
                                    .child(div().text_xl().font_semibold().child("设置"))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child("所有更改会自动保存到本地，重启后依然生效"),
                                    ),
                            )
                            .child(
                                Button::new("settings-back")
                                    .outline()
                                    .small()
                                    .icon(IconName::ArrowLeft)
                                    .label("返回")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let back = this.previous_page;
                                        this.set_page(back, cx);
                                    })),
                            ),
                    )
                    .child(appearance_card)
                    .child(serial_card)
                    .child(flash_card)
                    .child(data_card),
            )
    }
}
