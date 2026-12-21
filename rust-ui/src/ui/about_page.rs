use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Icon,
    h_flex, scroll::ScrollableElement, tooltip::Tooltip, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::PulseUartApp;
use crate::author_cards::{AuroraBlob, aurora_wave};

impl PulseUartApp {
    pub(crate) fn render_about_page(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let dark = cx.theme().mode.is_dark();
        let anim_t = self.about_anim_start.elapsed().as_secs_f32();
        let vp_w = f32::from(window.viewport_size().width);
        let content_w = (vp_w - 40.0).clamp(640.0, 1120.0);
        let card_w = (content_w - 12.0) / 2.0;
        let card_h = card_w * (192.0 / 720.0);
        let scale = card_w / 720.0;
        let ui_scale = (card_w / 440.0).clamp(0.95, 1.24);
        let (liuliu_source, koala_source, ll_blobs, nk_blobs, nk_waves): (
            Option<ImageSource>,
            Option<ImageSource>,
            &[AuroraBlob],
            &[AuroraBlob],
            Option<&[Arc<RenderImage>; 2]>,
        ) = if let Some(assets) = self.card_assets.as_ref().filter(|a| a.dark == dark) {
            (
                Some(assets.ll_overlay.clone().into()),
                Some(assets.nk_overlay.clone().into()),
                &assets.ll_blobs,
                &assets.nk_blobs,
                Some(&assets.nk_waves),
            )
        } else {
            (None, None, &[], &[], None)
        };
        let ll_base: Hsla = if dark {
            gpui_kit::rgb(0x0e0f12).into()
        } else {
            gpui_kit::rgb(0xfbfbfa).into()
        };
        let nk_base: Hsla = if dark {
            gpui_kit::rgb(0x0f1116).into()
        } else {
            gpui_kit::rgb(0xf8f9fc).into()
        };
        let (btn_bg, btn_hover_bg, btn_border, btn_fg): (Hsla, Hsla, Hsla, Hsla) = if dark {
            (
                gpui_kit::rgba(0x0f172a88).into(),
                gpui_kit::rgba(0xffffff2e).into(),
                gpui_kit::rgba(0xffffff38).into(),
                gpui_kit::rgba(0xffffffe6).into(),
            )
        } else {
            (
                gpui_kit::rgba(0xffffffb8).into(),
                gpui_kit::rgba(0xffffffff).into(),
                gpui_kit::rgba(0x0f172a28).into(),
                gpui_kit::rgba(0x1e293be6).into(),
            )
        };
        let (pill_bg, pill_border, title_fg, role_fg, chip_bg, chip_bd, chip_fg): (
            Hsla,
            Hsla,
            Hsla,
            Hsla,
            Hsla,
            Hsla,
            Hsla,
        ) = if dark {
            (
                gpui_kit::rgba(0x0f172a80).into(),
                gpui_kit::rgba(0xffffff2e).into(),
                gpui_kit::rgb(0xf8fafc).into(),
                gpui_kit::rgb(0xe2e8f0).into(),
                gpui_kit::rgba(0x38bdf828).into(),
                gpui_kit::rgba(0x38bdf85e).into(),
                gpui_kit::rgb(0x7dd3fc).into(),
            )
        } else {
            (
                gpui_kit::rgba(0xffffffc8).into(),
                gpui_kit::rgba(0x0f172a1c).into(),
                gpui_kit::rgb(0x0f172a).into(),
                gpui_kit::rgb(0x1e293b).into(),
                gpui_kit::rgba(0x0067c01a).into(),
                gpui_kit::rgba(0x0067c042).into(),
                gpui_kit::rgb(0x005aa7).into(),
            )
        };
        let app_icon = self.app_icon.clone();
        let compact_h = 66.0_f32;
        let card_bg = cx.theme().background;
        let page_bg = cx.theme().muted;
        let card_border = cx.theme().border;
        let card_fg = cx.theme().foreground;
        let expand_pair = self.about_card_expand;
        let write_pair = self.about_card_write;
        let primary = cx.theme().primary;
        let hover_repo_bg = cx.theme().muted.opacity(0.45);
        let icon_badge_bg = cx.theme().muted.opacity(0.65);
        let avatar_liuliu = self.avatar_liuliu.clone();
        let avatar_koala = self.avatar_koala.clone();
        let author_card =
            |card_idx: usize,
             wrap_id: &'static str,
             link_id: &'static str,
             source: Option<ImageSource>,
             avatar: Arc<Image>,
             base_bg: Hsla,
             blobs: &[AuroraBlob],
             waves: Option<&[Arc<RenderImage>; 2]>,
             text_left_px: f32,
             compact_badge_left: f32,
             role_label: &'static str,
             display_name: &'static str,
             name_font: &'static str,
             name_size: f32,
             name_bold: bool,
             name_pt: f32,
             name_pb: f32,
             subtitle: &'static str,
             chips: &'static [&'static str],
             github_url: &'static str,
             tooltip_text: &'static str| {
                let eased = expand_pair[card_idx].clamp(0.0, 1.0);
                let write_t = write_pair[card_idx].clamp(0.0, 1.0);
                let cur_h = compact_h + (card_h - compact_h) * eased;
                let cur_radius = 10.0 + 4.0 * eased;
                let compact_fade = 1.0 - (eased / 0.36).clamp(0.0, 1.0);
                let compact_opacity = compact_fade * compact_fade;
                let rich_opacity = ((eased - 0.05) / 0.70).clamp(0.0, 1.0);
                let rich_top = (cur_h - card_h) * 0.5;
                let show_rich = eased > 0.005;
                let has_overlay_mode = !blobs.is_empty();
                // Handwriting left-to-right clip reveal on its own unhurried ~1.05s timeline
                // (fixed font size => zero glyph-atlas churn, crisp ClearType edges!).
                let name_full_w = (card_w - text_left_px - 18.0).max(160.0);
                let name_reveal_w = if write_t >= 0.999 {
                    name_full_w
                } else {
                    name_full_w * write_t
                };
                // Single shared badge capsule: starts as the compact [role] pill beside
                // the compact name, then smoothly glides up/left, pads up, and expands
                // leftward to reveal "[icon] PulseUART |" right inside the same capsule!
                let badge_left = compact_badge_left + (text_left_px - compact_badge_left) * eased;
                let badge_top = 10.0 + (12.0 * ui_scale - 10.0) * eased;
                let badge_px = 6.0 + (8.0 - 6.0) * eased;
                let badge_py = 1.0 + (2.5 - 1.0) * eased;
                let prefix_full_w = 88.0 * ui_scale;
                let prefix_t = ((eased - 0.06) / 0.74).clamp(0.0, 1.0);
                let prefix_w = prefix_full_w * prefix_t;
                let prefix_opacity = ((eased - 0.14) / 0.60).clamp(0.0, 1.0);
                let badge_bg: Hsla = if show_rich && eased > 0.18 {
                    pill_bg
                } else {
                    card_bg
                };
                let badge_border: Hsla = if show_rich && eased > 0.18 {
                    pill_border
                } else {
                    card_border
                };
                let badge_role_fg: Hsla = if show_rich && eased > 0.18 {
                    role_fg
                } else {
                    muted
                };
                // Shared subtitle + staggered chips anchored to card bottom
                let sub_left = 58.0 + (text_left_px - 58.0) * eased;
                let sub_bottom = 10.0 + (12.0 * ui_scale - 10.0) * eased;
                let chip_opacity = ((eased - 0.44) / 0.50).clamp(0.0, 1.0);
                let chip_offset_y = (1.0 - chip_opacity) * 5.0;
                // Single shared-element avatar: smoothly morphs position + size along
                // the non-linear curve (no double-avatar ghosting cross-fade!).
                // Compact: left=12, size=36, vertically centered.
                // Full SVG: left=40*scale, size=108*scale, vertically centered (cy=96*scale).
                let avatar_t_size = eased;
                let cur_avatar_size = 36.0 + (108.0 * scale - 36.0) * avatar_t_size;
                let cur_avatar_left = 12.0 + (40.0 * scale - 12.0) * eased;
                let cur_avatar_top = (cur_h - cur_avatar_size) * 0.5;
                let avatar_ring_color: Hsla = if dark {
                    gpui_kit::rgba(0xffffff00).into()
                } else {
                    card_border
                };
                let avatar_border_color: Hsla = if show_rich && !dark {
                    gpui_kit::rgba(0xffffffff).into()
                } else if dark {
                    gpui_kit::rgba(0xffffff66).into()
                } else {
                    avatar_ring_color
                };
                let morph_avatar = div()
                    .absolute()
                    .left(px(cur_avatar_left))
                    .top(px(cur_avatar_top))
                    .size(px(cur_avatar_size))
                    .rounded_full()
                    .border_1()
                    .border_color(avatar_border_color)
                    .child(
                        img(avatar)
                            .size_full()
                            .rounded_full()
                            .object_fit(ObjectFit::Cover),
                    );
                // Calm pure fade-out for compact plain name (no strong horizontal slide)
                let compact_name = div()
                    .text_sm()
                    .font_semibold()
                    .text_color(card_fg)
                    .child(display_name);
                let morph_badge = h_flex()
                    .absolute()
                    .left(px(badge_left))
                    .top(px(badge_top))
                    .items_center()
                    .px(px(badge_px))
                    .py(px(badge_py))
                    .rounded_full()
                    .border_1()
                    .bg(badge_bg)
                    .border_color(badge_border)
                    .when(prefix_w > 0.5, |this| {
                        this.child(
                            h_flex()
                                .w(px(prefix_w))
                                .flex_shrink_0()
                                .overflow_hidden()
                                .items_center()
                                .gap_1p5()
                                .pr(px(6.0 * prefix_t))
                                .opacity(prefix_opacity)
                                .child(
                                    img(app_icon.clone())
                                        .size(px(13.0 * ui_scale))
                                        .flex_shrink_0(),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0 * ui_scale))
                                        .font_semibold()
                                        .whitespace_nowrap()
                                        .text_color(title_fg)
                                        .child("PulseUART"),
                                )
                                .child(
                                    div()
                                        .w_px()
                                        .h(px(10.0 * ui_scale))
                                        .flex_shrink_0()
                                        .bg(pill_border),
                                ),
                        )
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(10.5 * ui_scale))
                            .font_medium()
                            .whitespace_nowrap()
                            .text_color(badge_role_fg)
                            .child(role_label),
                    );
                let sub_fg = if show_rich && eased > 0.25 {
                    role_fg
                } else {
                    muted
                };
                let morph_subtitle_row = h_flex()
                    .absolute()
                    .left(px(sub_left))
                    .bottom(px(sub_bottom))
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .text_size(px(11.5 * ui_scale))
                            .font_medium()
                            .whitespace_nowrap()
                            .text_color(sub_fg)
                            .child(subtitle),
                    )
                    .when(chip_opacity > 0.01 && !chips.is_empty(), |row| {
                        row.children(chips.iter().map(|chip| {
                            div()
                                .mt(px(chip_offset_y))
                                .px(px(6.0 * ui_scale))
                                .py(px(1.0 * ui_scale))
                                .rounded_full()
                                .border_1()
                                .bg(chip_bg)
                                .border_color(chip_bd)
                                .text_size(px(9.5 * ui_scale))
                                .font_semibold()
                                .text_color(chip_fg)
                                .opacity(chip_opacity)
                                .child(*chip)
                        }))
                    });
                let mask_t = 18.0_f32;
                div()
                    .id(wrap_id)
                    .relative()
                    .w(px(card_w))
                    .h(px(cur_h))
                    .flex_shrink_0()
                    .rounded(px(cur_radius))
                    .overflow_hidden()
                    .bg(card_bg)
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if this.settings.reduced_motion {
                            return;
                        }
                        if this.about_card_hovered[card_idx] != *hovered {
                            this.about_card_hovered[card_idx] = *hovered;
                            let now = Instant::now();
                            let intro_active = this
                                .about_intro_started
                                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(2600));
                            let target = if intro_active || *hovered { 1.0 } else { 0.0 };
                            this.set_about_card_target(card_idx, target, now);
                            this.ensure_about_anim_loop(cx);
                            cx.notify();
                        }
                    }))
                    // Clean native flat card name (calm pure fade, anchored in place)
                    .when(compact_opacity > 0.01, |this| {
                        this.child(
                            div()
                                .absolute()
                                .top(px(10.))
                                .left(px(58.))
                                .opacity(compact_opacity)
                                .child(compact_name),
                        )
                    })
                    // Full dynamic aurora + avatar + calligraphic name card (center-blooms smoothly!)
                    .when(show_rich, |this| {
                        this.child(
                            div()
                                .absolute()
                                .top(px(rich_top))
                                .left_0()
                                .w(px(card_w))
                                .h(px(card_h))
                                .rounded(px(cur_radius))
                                .overflow_hidden()
                                .opacity(rich_opacity)
                                .when(!blobs.is_empty(), |this| {
                                    this.child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .w(px(card_w))
                                            .h(px(card_h))
                                            .rounded(px(14.))
                                            .overflow_hidden()
                                            .bg(base_bg)
                                            .children(blobs.iter().map(|blob| {
                                                let bx = blob.cx + blob.dx * aurora_wave(anim_t, blob.dx_period);
                                                let by = blob.cy + blob.dy * aurora_wave(anim_t, blob.dy_period);
                                                let br = blob.r * (1.0 + blob.scale_delta * aurora_wave(anim_t, blob.scale_period));
                                                let d = br * 2.0 * scale;
                                                let left = (bx - br) * scale;
                                                let top = (by - br) * scale;
                                                img(blob.image.clone())
                                                    .absolute()
                                                    .left(px(left))
                                                    .top(px(top))
                                                    .w(px(d))
                                                    .h(px(d))
                                            }))
                                            .when_some(waves, |this, wave_imgs| {
                                                let shift1 = -((anim_t / 8.5) % 1.0) * card_w;
                                                let shift2 = -((anim_t / 12.5 + 0.35) % 1.0) * card_w;
                                                this.child(
                                                    img(wave_imgs[0].clone())
                                                        .absolute()
                                                        .top_0()
                                                        .left(px(shift1))
                                                        .w(px(card_w * 2.0))
                                                        .h(px(card_h)),
                                                )
                                                .child(
                                                    img(wave_imgs[1].clone())
                                                        .absolute()
                                                        .top_0()
                                                        .left(px(shift2))
                                                        .w(px(card_w * 2.0))
                                                        .h(px(card_h)),
                                                )
                                            }),
                                    )
                                })
                                .when_some(source, |this, src| {
                                    this.child(
                                        img(src)
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .w(px(card_w))
                                            .h(px(card_h))
                                            .object_fit(ObjectFit::Contain)
                                            .rounded(px(14.)),
                                    )
                                })
                                .when(has_overlay_mode, |this| {
                                    this.child(
                                        v_flex()
                                            .absolute()
                                            .top(px(12.0 * ui_scale))
                                            .bottom(px(12.0 * ui_scale))
                                            .left(px(text_left_px))
                                            .w(px(name_full_w))
                                            .justify_between()
                                            // Top slot reserved for shared morph_badge expanding from compact pill
                                            .child(div().h(px(22.0 * ui_scale)))
                                            // Slow, graceful handwriting left-to-right clip reveal
                                            .child(
                                                div()
                                                    .w(px(name_reveal_w))
                                                    .overflow_hidden()
                                                    .child(
                                                        div()
                                                            .pt(px(name_pt * ui_scale))
                                                            .pb(px(name_pb * ui_scale))
                                                            .font_family(name_font)
                                                            .text_size(px(name_size * ui_scale))
                                                            .line_height(px(name_size * ui_scale * 1.05))
                                                            .whitespace_nowrap()
                                                            .when(name_bold, |d| d.font_bold())
                                                            .when(!name_bold, |d| d.font_semibold())
                                                            .text_color(title_fg)
                                                            .child(display_name),
                                                    ),
                                            )
                                            // Bottom slot reserved for shared morph_subtitle_row
                                            .child(div().h(px(18.0 * ui_scale))),
                                    )
                                }),
                        )
                    })
                    // Shared-element avatar, expanding role capsule, and subtitle row
                    .child(morph_avatar)
                    .child(morph_badge)
                    .child(morph_subtitle_row)
                    // Exact SDF rounded-corner mask: GPUI's overflow_mask clips children to
                    // an axis-aligned rect, so during center-bloom animations (when the
                    // inner card extends past 0..cur_h) or when aurora blobs/waves touch a
                    // corner, this border ring masks all 4 corners back to cur_radius with
                    // clean anti-aliasing on every single frame.
                    .child(
                        div()
                            .absolute()
                            .top(px(-mask_t))
                            .left(px(-mask_t))
                            .right(px(-mask_t))
                            .bottom(px(-mask_t))
                            .rounded(px(cur_radius + mask_t))
                            .border(px(mask_t))
                            .border_color(page_bg),
                    )
                    // Outer crisp 1px border drawn on top of the masked card surface
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(cur_radius))
                            .border_1()
                            .border_color(card_border),
                    )
                    // GitHub external link button (always accessible)
                    .child(
                        div()
                            .id(link_id)
                            .absolute()
                            .top(px(6. + (1.0 - eased) * 16.0))
                            .right(px(6. + (1.0 - eased) * 4.0))
                            .size(px(22.))
                            .rounded_full()
                            .border_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .bg(if show_rich { btn_bg } else { card_bg })
                            .border_color(if show_rich { btn_border } else { card_border })
                            .text_color(if show_rich { btn_fg } else { muted })
                            .hover(move |s| {
                                if show_rich {
                                    s.bg(btn_hover_bg)
                                } else {
                                    s.text_color(card_fg).border_color(primary.opacity(0.5))
                                }
                            })
                            .tooltip(move |window, cx| Tooltip::new(tooltip_text).build(window, cx))
                            .on_click(move |_, _, cx| {
                                cx.open_url(github_url);
                            })
                            .child(
                                Icon::new(IconName::ExternalLink)
                                    .size(px(11.))
                                    .text_color(if show_rich { btn_fg } else { muted }),
                            ),
                    )
            };
        let feature_card = |title: &'static str, lines: Vec<&'static str>, cx: &Context<Self>| {
            v_flex()
                .flex_1()
                .h_full()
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
                            .flex_shrink_0()
                            .items_center()
                            .gap_3()
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
                                    .gap_3()
                                    .child(
                                        div()
                                            .size(px(40.))
                                            .flex_shrink_0()
                                            .rounded(px(10.))
                                            .border_1()
                                            .border_color(card_border)
                                            .bg(card_bg)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(img(app_icon.clone()).size(px(28.))),
                                    )
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_0()
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .text_xl()
                                                            .font_semibold()
                                                            .child({
                                                                let major = env!("CARGO_PKG_VERSION")
                                                                    .split('.')
                                                                    .next()
                                                                    .unwrap_or("2");
                                                                format!("PulseUART {major}")
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("about-version-pill")
                                                            .px_2()
                                                            .py(px(1.5))
                                                            .rounded_full()
                                                            .border_1()
                                                            .border_color(primary.opacity(0.32))
                                                            .bg(primary.opacity(0.10))
                                                            .font_family("Cascadia Mono")
                                                            .text_size(px(11.))
                                                            .font_medium()
                                                            .text_color(primary)
                                                            .cursor_pointer()
                                                            .hover(move |s| {
                                                                s.bg(primary.opacity(0.18))
                                                                    .border_color(
                                                                        primary.opacity(0.55),
                                                                    )
                                                            })
                                                            .tooltip(|window, cx| {
                                                                Tooltip::new(
                                                                    "当前版本（点击前往 GitHub Releases 查看更新）",
                                                                )
                                                                .build(window, cx)
                                                            })
                                                            .on_click(|_, _, cx| {
                                                                cx.open_url("https://github.com/LiuLiu-QAQ/PulseUART/releases");
                                                            })
                                                            .child(concat!(
                                                                "v",
                                                                env!("CARGO_PKG_VERSION")
                                                            )),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(muted)
                                                    .child(
                                                        "Rust + GPUI Kit 构建的串口日志、调试与 STM32 烧录工作台",
                                                    ),
                                            ),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .id("open-repo-github")
                                    .flex_shrink_0()
                                    .px_3()
                                    .py_2()
                                    .gap_2p5()
                                    .items_center()
                                    .rounded(px(10.))
                                    .border_1()
                                    .border_color(card_border)
                                    .bg(card_bg)
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.border_color(primary.opacity(0.5))
                                            .bg(hover_repo_bg)
                                    })
                                    .tooltip(|window, cx| {
                                        Tooltip::new("访问官方仓库：github.com/LiuLiu-QAQ/PulseUART")
                                            .build(window, cx)
                                    })
                                    .on_click(|_, _, cx| {
                                        cx.open_url("https://github.com/LiuLiu-QAQ/PulseUART");
                                    })
                                    .child(
                                        div()
                                            .size(px(34.))
                                            .flex_shrink_0()
                                            .rounded(px(8.))
                                            .border_1()
                                            .border_color(card_border)
                                            .bg(icon_badge_bg)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                Icon::new(IconName::Github)
                                                    .size(px(18.))
                                                    .text_color(card_fg),
                                            ),
                                    )
                                    .child(
                                        v_flex()
                                            .gap_0p5()
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .font_semibold()
                                                            .text_color(card_fg)
                                                            .child("GitHub 仓库"),
                                                    )
                                                    .child(
                                                        div()
                                                            .px(px(5.))
                                                            .py(px(1.))
                                                            .rounded(px(4.))
                                                            .border_1()
                                                            .border_color(primary.opacity(0.28))
                                                            .bg(primary.opacity(0.10))
                                                            .text_size(px(9.5))
                                                            .font_medium()
                                                            .text_color(primary)
                                                            .child("GPL-3.0"),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .font_family("Cascadia Mono")
                                                    .text_size(px(11.))
                                                    .text_color(muted)
                                                    .child("LiuLiu-QAQ/PulseUART"),
                                            ),
                                    )
                                    .child(
                                        Icon::new(IconName::ExternalLink)
                                            .size(px(14.))
                                            .text_color(muted),
                                    ),
                            ),
                    )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_stretch()
                    .gap_3()
                    .child(feature_card(
                        "串口调试",
                        vec![
                            "USB-TTL、UART 与经典蓝牙 SPP COM 口",
                            "实时 RX/TX GPU 波形图与 KPI 遥测卡片",
                            "逐行时间戳、空闲断行、文本 / HEX",
                            "包含、排除与正则筛选，定时发送与 RAW",
                        ],
                        cx,
                    ))
                    .child(feature_card(
                        "有线烧录",
                        vec![
                            "STM32 系统 BootLoader（AN3155，F1 / F2 / F4）",
                            "基础编程 / 选项字节 / 保护与恢复 / 烧录历史",
                            "0x73 解除写保护、0x82/0x92 读保护与自动重同步",
                            "支持标准 YMODEM / XMODEM-1K / XMODEM-CRC",
                        ],
                        cx,
                    ))
                    .child(feature_card(
                        "无线烧录",
                        vec![
                            "经典蓝牙 SPP 复用 Windows 传出 COM 口",
                            "支持标准 YMODEM / XMODEM（8N1 通用）",
                            "支持 ST AN3155 透传（需蓝牙模块支持 8E1）",
                            "异步线程隔离，完成统计耗时、重传与丢包率",
                        ],
                        cx,
                    )),
            )
            .child(
                v_flex()
                    .flex_shrink_0()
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
                                "有线页基于公开 ST AN3155 规范实现 STM32F1/F2/F4 系统 BootLoader 流程，并提供标准 YMODEM / XMODEM 串口传输；蓝牙无线页复用同一套公开协议。固件是否适用仍取决于开发板和 BootLoader，请先使用对应板型的固件验证。",
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(
                                "程序本身只使用标准 Windows 串口接口，所有设置自动保存至本地并在下次启动恢复；所有名片与图标均内嵌于单个 Rust 原生 EXE，不依赖 Python 解释器或额外运行库。",
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().warning)
                            .child(
                                "说明：部分型号开发板、串口芯片及无线模块烧录链路尚未在全部真实硬件环境下逐一实测；在生产或关键设备上操作前，请先结合实际硬件与官方固件验证。",
                            ),
                    ),
            )
            .child(
                v_flex()
                    .flex_shrink_0()
                    .gap_2()
                    .mt_1()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_sm().font_semibold().child("作者与致谢"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child("悬停名片展开动态效果，点击右上角 ↗ 访问 GitHub"),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .w_full()
                            .items_start()
                            .gap_3()
                            .child(author_card(
                                0,
                                "liuliu-card",
                                "liuliu-github",
                                liuliu_source,
                                avatar_liuliu,
                                ll_base,
                                ll_blobs,
                                None,
                                178.0 * scale,
                                148.0,
                                "主作者",
                                "LiuLiu-QAQ",
                                "Gabriola",
                                36.0,
                                false,
                                0.0,
                                9.0,
                                "项目起草 · 架构设计 · 协议集成",
                                &[],
                                "https://github.com/LiuLiu-QAQ",
                                "访问 GitHub：github.com/LiuLiu-QAQ",
                            ))
                            .child(author_card(
                                1,
                                "koala-card",
                                "koala-github",
                                koala_source,
                                avatar_koala,
                                nk_base,
                                nk_blobs,
                                nk_waves,
                                178.0 * scale,
                                172.0,
                                "协作者",
                                "NoxiousKoala1",
                                "Segoe Script",
                                26.5,
                                true,
                                2.0,
                                2.0,
                                "界面优化 · 图标设计 · 协作维护",
                                &["UI", "GPUI"],
                                "https://github.com/NoxiousKoala1",
                                "访问 GitHub：github.com/NoxiousKoala1",
                            )),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(
                        "界面视觉参考 Argus；导航、波形与状态采用 GPUI Kit 的 TabBar、EffectTransition、AreaChart、Select、Progress 等原生组件。",
                    ),
            ),
            )
    }

}
