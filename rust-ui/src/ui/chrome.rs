use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable, TitleBar,
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    spinner::Spinner,
    tab::{Tab, TabBar},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::backend;
use crate::{Page, PulseUartApp};

impl PulseUartApp {
    pub(crate) fn render_title_bar(&self, _cx: &mut Context<Self>) -> impl IntoElement {
        TitleBar::new().child(
            h_flex()
                .w_full()
                .h_full()
                .items_center()
                .gap_2()
                .pr(px(6.))
                .child(img(self.app_icon.clone()).size(px(20.)).flex_shrink_0())
                .child(div().text_sm().font_semibold().child("PulseUART"))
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
                }),
        )
    }

    pub(crate) fn render_error_banner(&self, cx: &mut Context<Self>) -> impl IntoElement {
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


    pub(crate) fn render_nav_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .gap_2()
                    .child(
                        Button::new("theme-toggle")
                            .ghost()
                            .small()
                            .icon(if cx.theme().mode.is_dark() {
                                IconName::Sun
                            } else {
                                IconName::Moon
                            })
                            .tooltip("切换浅色 / 深色主题")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_theme(window, cx);
                            })),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .px_2p5()
                            .py_1()
                            .rounded_full()
                            .border_1()
                            .border_color(cx.theme().border)
                            .bg(cx.theme().background)
                            .text_xs()
                            .text_color(cx.theme().foreground)
                            .when(self.flash_running || self.opening, |this| {
                                this.child(Spinner::new().xsmall().color(status_color))
                            })
                            .when(!self.flash_running && !self.opening, |this| {
                                this.child(div().size(px(7.)).rounded_full().bg(status_color))
                            })
                            .child(status_text),
                    ),
            )
    }


    pub(crate) fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .when(self.flash_running || self.opening, |this| {
                        this.child(Spinner::new().xsmall().color(status_color))
                    })
                    .when(!self.flash_running && !self.opening, |this| {
                        this.child(div().size(px(7.)).rounded_full().bg(status_color))
                    })
                    .child(status_text),
            )
            .child(div().w_px().h(px(14.)).bg(cx.theme().border))
            .child(div().flex_1().min_w_0().truncate().child(center_status))
            .child(div().w_px().h(px(14.)).bg(cx.theme().border))
            .child(div().font_family("Cascadia Mono").child(metrics))
            .when(!flash_page, |this| {
                this.child(div().w_px().h(px(14.)).bg(cx.theme().border))
                    .child(div().max_w(px(260.)).truncate().child(log_summary))
            })
    }
}
