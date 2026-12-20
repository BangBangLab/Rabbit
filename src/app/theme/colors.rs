//! Reading palettes affect the editor only. Document styles and exports are independent.
use super::{Color32, Palette, rgb};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorTheme {
    Mist,
    Leaf,
    Almond,
    Rose,
    Graphite,
    #[default]
    #[serde(other)]
    Classic,
}

impl ColorTheme {
    pub const ALL: [Self; 6] = [
        Self::Classic,
        Self::Mist,
        Self::Leaf,
        Self::Almond,
        Self::Rose,
        Self::Graphite,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "默认紫",
            Self::Mist => "雾蓝",
            Self::Leaf => "浅绿",
            Self::Almond => "杏茶",
            Self::Rose => "蔷薇",
            Self::Graphite => "石墨",
        }
    }

    pub fn palette(self, dark: bool) -> Palette {
        let mut p = Palette::new(dark);
        // Choose the page and ink together, then derive subtle surfaces from the
        // same pair. A separate, darker button color keeps white labels legible.
        let (paper, text, accent, button) = match (self, dark) {
            (Self::Classic, _) => return p,
            (Self::Mist, false) => (0xeff6fc, 0x374d60, 0x246196, 0x326eaa),
            (Self::Mist, true) => (0x19232f, 0xcedeea, 0x90c7fc, 0x376da6),
            (Self::Leaf, false) => (0xeff7ee, 0x394f43, 0x27694d, 0x377558),
            (Self::Leaf, true) => (0x192722, 0xcde0d4, 0x8cd5ad, 0x357455),
            (Self::Almond, false) => (0xfcf5e7, 0x594734, 0x905020, 0x9e5a29),
            (Self::Almond, true) => (0x2b241f, 0xe6d9c5, 0xf0bb83, 0x99592a),
            (Self::Rose, false) => (0xfff2f4, 0x5c414d, 0x9e405e, 0xac4b6b),
            (Self::Rose, true) => (0x2c2028, 0xead4de, 0xf7a6bf, 0xa4496b),
            (Self::Graphite, false) => (0xf4f5f6, 0x464a51, 0x465768, 0x526473),
            (Self::Graphite, true) => (0x222426, 0xdcdfe1, 0xb8c8d7, 0x556676),
        };
        p.color_theme = self;
        p.paper = rgb(paper);
        p.text = rgb(text);
        p.accent = rgb(accent);
        p.button = rgb(button);
        let shade = |amount| p.paper.lerp_to_gamma(p.accent, amount);
        p.panel = p
            .paper
            .lerp_to_gamma(Color32::WHITE, if dark { 0.055 } else { 0.62 });
        p.side = if dark {
            p.paper.lerp_to_gamma(Color32::BLACK, 0.19)
        } else {
            shade(0.055)
        };
        p.ink = p
            .text
            .lerp_to_gamma(if dark { Color32::WHITE } else { Color32::BLACK }, 0.38);
        p.minor = p.text.lerp_to_gamma(p.paper, 0.17);
        p.muted = p.text.lerp_to_gamma(p.paper, 0.37);
        p.border = shade(if dark { 0.23 } else { 0.19 });
        p.selected = shade(if dark { 0.20 } else { 0.14 });
        p.hover = shade(if dark { 0.12 } else { 0.09 });
        p.code = p.accent.lerp_to_gamma(p.text, 0.15);
        p.code_bg = shade(0.065);
        p.quote = shade(0.04);
        p.marker = shade(0.57);
        p.selection = p.accent.gamma_multiply(if dark { 0.32 } else { 0.22 });
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color32, b: Color32) -> f32 {
        let luminance = |c: Color32| {
            let linear = eframe::egui::Rgba::from(c);
            0.2126 * linear.r() + 0.7152 * linear.g() + 0.0722 * linear.b()
        };
        let a = luminance(a);
        let b = luminance(b);
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn soft_surfaces_preserve_text_and_control_contrast() {
        for theme in ColorTheme::ALL {
            for dark in [false, true] {
                let t = theme.palette(dark);
                assert_eq!(t.color_theme, theme);
                assert_eq!(t.dark, dark);
                for (ink, fill) in [
                    (t.text, t.paper),
                    (t.text, t.side),
                    (t.ink, t.panel),
                    (t.code, t.code_bg),
                    (t.accent, t.paper),
                    (t.minor, t.panel),
                    (Color32::WHITE, t.button),
                ] {
                    let ratio = contrast(ink, fill);
                    assert!(
                        ratio >= 4.5,
                        "{theme:?} dark={dark} {ink:?} on {fill:?}: {ratio:.2}"
                    );
                }
            }
        }
    }
}
