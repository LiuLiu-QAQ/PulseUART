use std::sync::Arc;

use gpui_kit::RenderImage;

pub const AVATAR_LIULIU_JPG: &[u8] = include_bytes!("../assets/avatar-liuliu.jpg");
pub const AVATAR_KOALA_JPG: &[u8] = include_bytes!("../assets/avatar-koala.jpg");
pub const LIULIU_CARD_LIGHT_SVG: &[u8] = include_bytes!("../assets/liuliu-qaq-light.svg");
pub const LIULIU_CARD_DARK_SVG: &[u8] = include_bytes!("../assets/liuliu-qaq-dark.svg");
pub const KOALA_CARD_LIGHT_SVG: &[u8] = include_bytes!("../assets/noxiouskoala1-light.svg");
pub const KOALA_CARD_DARK_SVG: &[u8] = include_bytes!("../assets/noxiouskoala1-dark.svg");

pub struct AuroraBlob {
    pub image: Arc<RenderImage>,
    pub cx: f32,
    pub cy: f32,
    pub r: f32,
    pub dx: f32,
    pub dx_period: f32,
    pub dy: f32,
    pub dy_period: f32,
    pub scale_delta: f32,
    pub scale_period: f32,
}

pub struct AuthorCardAssets {
    pub dark: bool,
    pub ll_overlay: Arc<RenderImage>,
    pub nk_overlay: Arc<RenderImage>,
    pub ll_blobs: Vec<AuroraBlob>,
    pub nk_blobs: Vec<AuroraBlob>,
    pub nk_waves: [Arc<RenderImage>; 2],
}

pub fn aurora_wave(t: f32, period: f32) -> f32 {
    if period <= 0.0 {
        return 0.0;
    }
    0.5 * (1.0 - (std::f32::consts::PI * t / period).cos())
}

pub const ABOUT_CARD_EXPAND_SECS: f32 = 0.48;
pub const ABOUT_CARD_COLLAPSE_SECS: f32 = 0.40;
pub const ABOUT_CARD_WRITE_EXPAND_SECS: f32 = 1.05;
pub const ABOUT_CARD_WRITE_DELAY_SECS: f32 = 0.16;
pub const ABOUT_CARD_WRITE_COLLAPSE_SECS: f32 = 0.30;

/// Normalized exponential ease-out (k = -6.0, close to cubic-bezier(0.22, 1, 0.36, 1)).
/// Quick, responsive lift with a long, graceful deceleration tail.
pub fn ease_out_expo(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 {
        1.0
    } else {
        let max = 1.0 - 2.0_f32.powf(-6.0);
        (1.0 - 2.0_f32.powf(-6.0 * t)) / max
    }
}

/// Smooth symmetric cubic ease-in-out for a calm, composed collapse back to resting height.
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        let inv = -2.0 * t + 2.0;
        1.0 - inv * inv * inv * 0.5
    }
}

pub fn interpolate_card_expand(from: f32, target: f32, u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    if u >= 1.0 {
        return target;
    }
    let eased = if target >= from {
        ease_out_expo(u)
    } else {
        ease_in_out_cubic(u)
    };
    from + (target - from) * eased
}

fn strip_balanced_group(input: &str, open_marker: &str) -> String {
    let Some(start) = input.find(open_marker) else {
        return input.to_string();
    };
    let mut depth = 0usize;
    let mut pos = start;
    while pos < input.len() {
        let rest = &input[pos..];
        if rest.starts_with("<g")
            && rest
                .as_bytes()
                .get(2)
                .is_some_and(|b| matches!(b, b' ' | b'>' | b'\n' | b'\r' | b'\t'))
        {
            depth += 1;
            pos += 2;
        } else if rest.starts_with("</g>") {
            depth = depth.saturating_sub(1);
            pos += 4;
            if depth == 0 {
                let mut out = String::with_capacity(input.len());
                out.push_str(&input[..start]);
                out.push_str(&input[pos..]);
                return out;
            }
        } else {
            let step = rest.chars().next().map_or(1, char::len_utf8);
            pos += step;
        }
    }
    input.to_string()
}

pub fn strip_svg_aurora_layer(svg: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(svg).ok()?;
    let mut out = text.to_string();
    // Remove solid card background and static wash rects so live GPUI aurora blobs shine through
    for prefix in [
        r##"<rect width="720" height="192" fill="#"##,
        r#"<rect width="720" height="192" fill="url(#pu-ll-wash)"#,
        r#"<rect width="720" height="192" fill="url(#pu-nk-wash)"#,
    ] {
        if let Some(bg_pos) = out.find(prefix) {
            if let Some(end_rel) = out[bg_pos..].find("/>") {
                let end = bg_pos + end_rel + 2;
                out.replace_range(bg_pos..end, "");
            }
        }
    }
    out = strip_balanced_group(&out, r#"<g class="ll-ambient">"#);
    out = strip_balanced_group(&out, r#"<g class="nk-ambient">"#);
    // Strip static wave paths on Koala card so live scrolling ribbons animate cleanly
    for wave_prefix in [r#"<path d="M0 166 "#, r#"<path d="M0 176 "#] {
        if let Some(wp) = out.find(wave_prefix) {
            if let Some(end_rel) = out[wp..].find("/>") {
                let end = wp + end_rel + 2;
                out.replace_range(wp..end, "");
            }
        }
    }
    // Strip embedded JPEG avatar so GPUI renders a single shared-element avatar
    // that smoothly morphs (position + scale) between compact and full states.
    if let Some(av_pos) = out.find(r#"<image href="data:image/jpeg;base64,"#) {
        if let Some(end_rel) = out[av_pos..].find("/>") {
            let end = av_pos + end_rel + 2;
            out.replace_range(av_pos..end, "");
        }
    }
    // Strip small text badges/subtitles/chips so GPUI renders them with crisp native DirectWrite ClearType
    for group_marker in [
        r#"<g transform="translate(178 25)">"#,
        r#"<g transform="translate(34 25)">"#,
        r#"<g transform="translate(460 142)">"#,
        r#"<g transform="translate(316 142)">"#,
    ] {
        out = strip_balanced_group(&out, group_marker);
    }
    for text_prefix in [
        r#"<text x="178" y="162""#,
        r#"<text x="34" y="162""#,
        r#"<text x="178" y="121""#,
        r#"<text x="178" y="114""#,
        r#"<text x="34" y="114""#,
    ] {
        if let Some(tp) = out.find(text_prefix) {
            if let Some(end_rel) = out[tp..].find("</text>") {
                let end = tp + end_rel + 7;
                out.replace_range(tp..end, "");
            }
        }
    }
    Some(out.into_bytes())
}

pub fn make_scrolling_wave_svg(color: &str, opacity: &str, stroke_w: &str, base_y: f32, amp: f32, phase: f32) -> Vec<u8> {
    // Seamless 1440px-wide ribbon containing two identical 720px periods.
    let mut d = String::with_capacity(2048);
    let steps = 96usize;
    for i in 0..=steps {
        let x = (i as f32 / steps as f32) * 1440.0;
        let angle = (x / 720.0) * std::f32::consts::TAU + phase;
        let y = base_y + angle.sin() * amp + (angle * 2.0 + 0.8).sin() * (amp * 0.28);
        if i == 0 {
            d.push_str(&format!("M{x:.1} {y:.1}"));
        } else {
            d.push_str(&format!(" L{x:.1} {y:.1}"));
        }
    }
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="192" viewBox="0 0 1440 192"><path d="{d}" fill="none" stroke="{color}" stroke-width="{stroke_w}" stroke-linecap="round" stroke-linejoin="round" opacity="{opacity}"/></svg>"#
    )
    .into_bytes()
}

pub fn make_aurora_blob_svg(color: &str, stops: [(&str, &str); 4]) -> Vec<u8> {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256"><defs><radialGradient id="g"><stop offset="{}" stop-color="{color}" stop-opacity="{}"/><stop offset="{}" stop-color="{color}" stop-opacity="{}"/><stop offset="{}" stop-color="{color}" stop-opacity="{}"/><stop offset="{}" stop-color="{color}" stop-opacity="{}"/></radialGradient></defs><circle cx="128" cy="128" r="128" fill="url(#g)"/></svg>"#,
        stops[0].0,
        stops[0].1,
        stops[1].0,
        stops[1].1,
        stops[2].0,
        stops[2].1,
        stops[3].0,
        stops[3].1,
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::{
        KOALA_CARD_DARK_SVG, KOALA_CARD_LIGHT_SVG, LIULIU_CARD_DARK_SVG, LIULIU_CARD_LIGHT_SVG,
        ease_in_out_cubic, ease_out_expo, interpolate_card_expand, strip_svg_aurora_layer,
    };
    #[test]
    fn strip_aurora_layer_removes_static_bg_and_preserves_content() {
        let renderer = gpui_kit::SvgRenderer::new(std::sync::Arc::new(()));
        for (raw, name_marker) in [
            (LIULIU_CARD_LIGHT_SVG, "LiuLiu-QAQ"),
            (LIULIU_CARD_DARK_SVG, "LiuLiu-QAQ"),
            (KOALA_CARD_LIGHT_SVG, "NoxiousKoala1"),
            (KOALA_CARD_DARK_SVG, "NoxiousKoala1"),
        ] {
            let stripped = strip_svg_aurora_layer(raw).expect("valid utf8 svg");
            let text = std::str::from_utf8(&stripped).expect("utf8 output");
            assert!(!text.contains(r#"<g class="ll-ambient">"#));
            assert!(!text.contains(r#"<g class="nk-ambient">"#));
            assert!(!text.contains(r#"<g class="fl">"#));
            assert!(!text.contains(r#"id="fg""#));
            assert!(!text.contains(r#"id="fc""#));
            assert!(!text.contains(r#"id="fp""#));
            assert!(!text.contains(r##"<rect width="720" height="192" fill="#"##));
            assert!(!text.contains("项目起草"));
            assert!(!text.contains("图标设计"));
            assert!(!text.contains(&format!(">{name_marker}</text>")));
            assert!(!text.contains(r#"<image href="data:image/jpeg;base64,"#));
            assert!(text.contains("</svg>"));
            renderer
                .render_single_frame(&stripped, 0.5)
                .expect("overlay svg must rasterize cleanly");
        }
        let blob = super::make_aurora_blob_svg(
            "#5d8ed6",
            [("0", "0.84"), (".35", "0.60"), (".7", "0.22"), ("1", "0")],
        );
        renderer
            .render_single_frame(&blob, 1.0)
            .expect("aurora blob svg must rasterize cleanly");
        let wave = super::make_scrolling_wave_svg("#60a5fa", "0.42", "2.2", 156., 14., 0.0);
        renderer
            .render_single_frame(&wave, 1.0)
            .expect("scrolling wave svg must rasterize cleanly");
    }

    #[test]
    fn author_card_easing_curves_are_monotonic_and_nonlinear() {
        assert!((ease_out_expo(0.0) - 0.0).abs() < 1e-6);
        assert!((ease_out_expo(1.0) - 1.0).abs() < 1e-6);
        assert!(ease_out_expo(0.25) > 0.60, "expand should launch briskly");
        assert!(ease_out_expo(0.50) > 0.85, "expand should have a long deceleration tail");

        assert!((ease_in_out_cubic(0.0) - 0.0).abs() < 1e-6);
        assert!((ease_in_out_cubic(0.5) - 0.5).abs() < 1e-6);
        assert!((ease_in_out_cubic(1.0) - 1.0).abs() < 1e-6);
        assert!(ease_in_out_cubic(0.25) < 0.15, "collapse should start softly");
        assert!(ease_in_out_cubic(0.75) > 0.85, "collapse should land softly");

        let mut prev_up = 0.0_f32;
        let mut prev_down = 1.0_f32;
        for step in 1..=20 {
            let u = step as f32 / 20.0;
            let up = interpolate_card_expand(0.0, 1.0, u);
            let down = interpolate_card_expand(1.0, 0.0, u);
            assert!(up >= prev_up);
            assert!(down <= prev_down);
            prev_up = up;
            prev_down = down;
        }
        assert!((prev_up - 1.0).abs() < 1e-6);
        assert!((prev_down - 0.0).abs() < 1e-6);
    }
}
