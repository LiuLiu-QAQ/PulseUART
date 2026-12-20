use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Selectable, StyledExt as _, Transition, transition};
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
    pub(crate) fn render_title_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let search_focused = self.filter_input.read(cx).focus_handle(cx).is_focused(window);
        let search_has_text = !self.settings.filter_pattern.is_empty();
        let search_expanded = search_focused || search_has_text;
        let target_w = if search_expanded { px(440.) } else { px(372.) };
        let target_focus = if search_focused { 1.0_f32 } else { 0.0_f32 };
        let (search_w, focus_t) = if self.settings.reduced_motion {
            (target_w, target_focus)
        } else {
            let motion = cx.theme().motion_tokens();
            let size_policy =
                Transition::new(Duration::from_millis(240)).easing(motion.easing_move.clone());
            let focus_policy =
                Transition::new(Duration::from_millis(190)).easing(motion.easing_move.clone());
            (
                transition("titlebar-search-w", target_w, size_policy, window, cx),
                transition("titlebar-search-focus", target_focus, focus_policy, window, cx)
                    .clamp(0.0, 1.0),
            )
        };
        let mix_hsla = |a: Hsla, b: Hsla, t: f32| -> Hsla {
            let h = if a.s < 0.18 {
                b.h
            } else if b.s < 0.18 {
                a.h
            } else {
                a.h + (b.h - a.h) * t
            };
            gpui_kit::hsla(
                h,
                a.s + (b.s - a.s) * t,
                a.l + (b.l - a.l) * t,
                a.a + (b.a - a.a) * t,
            )
        };
        let idle_bg = cx.theme().muted.opacity(0.62);
        let focus_bg = cx.theme().background;
        let search_bg = mix_hsla(idle_bg, focus_bg, focus_t);
        let search_border = mix_hsla(cx.theme().border, cx.theme().primary, focus_t);
        let search_icon_color = mix_hsla(cx.theme().muted_foreground, cx.theme().primary, focus_t);
        let halo_color = cx.theme().primary.opacity(0.14 * focus_t);
        let hint_opacity = (1.0 - focus_t).clamp(0.0, 1.0);
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let chip_bg = cx.theme().background.opacity(0.8);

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
                        div()
                            .relative()
                            .w(search_w)
                            .h(px(30.))
                            .rounded_full()
                            .p(px(2.))
                            .bg(halo_color)
                            .child(
                                h_flex()
                                    .size_full()
                                    .items_center()
                                    .gap_1p5()
                                    .pl_2p5()
                                    .pr_1p5()
                                    .rounded_full()
                                    .border_1()
                                    .border_color(search_border)
                                    .bg(search_bg)
                                    .child(
                                        Icon::new(IconName::Search)
                                            .size(px(13.))
                                            .text_color(search_icon_color)
                                            .flex_shrink_0(),
                                    )
                                    .child(
                                        div().flex_1().min_w_0().child(
                                            Input::new(&self.filter_input)
                                                .small()
                                                .appearance(false)
                                                .focus_bordered(false)
                                                .cleanable(true)
                                                .w_full(),
                                        ),
                                    )
                                    .when(!search_has_text && hint_opacity > 0.04, |row| {
                                        row.child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(5.))
                                                .py(px(1.))
                                                .rounded(px(4.))
                                                .border_1()
                                                .border_color(border)
                                                .bg(chip_bg)
                                                .font_family("Cascadia Mono")
                                                .text_size(px(9.5))
                                                .text_color(muted)
                                                .opacity(hint_opacity)
                                                .child("Ctrl+F"),
                                        )
                                    }),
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
                    .tooltip("关闭提示")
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
                        Button::new("open-settings")
                            .ghost()
                            .small()
                            .selected(self.page == Page::Settings)
                            .icon(IconName::Settings)
                            .tooltip("设置")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.page == Page::Settings {
                                    let back = this.previous_page;
                                    this.set_page(back, cx);
                                } else {
                                    this.set_page(Page::Settings, cx);
                                }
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
                let hover_fg = cx.theme().primary;
                this.child(div().w_px().h(px(14.)).bg(cx.theme().border))
                    .child(
                        div()
                            .id("status-log-link")
                            .max_w(px(260.))
                            .truncate()
                            .cursor_pointer()
                            .hover(move |s| s.text_color(hover_fg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_log_folder(cx);
                            }))
                            .child(log_summary),
                    )
            })
    }
}
