//! Reading palettes affect the editor only. Document styles and exports are independent.
use super::{Palette, rgb};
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
            Self::Classic => tr!("默认紫"),
            Self::Mist => tr!("雾蓝"),
            Self::Leaf => tr!("浅绿"),
            Self::Almond => tr!("杏茶"),
            Self::Rose => tr!("蔷薇"),
            Self::Graphite => tr!("石墨"),
        }
    }

    pub fn palette(self, dark: bool) -> Palette {
        let mut p = Palette::new(dark);
        // All themes share the original paper, sidebars, text and code surfaces.
        // Only interactive states and inline emphasis use the chosen hue.
        let (accent, button) = match (self, dark) {
            (Self::Classic, _) => return p,
            (Self::Mist, false) => (0x3268a0, 0x3e70a7),
            (Self::Mist, true) => (0x9ccafa, 0x376da6),
            (Self::Leaf, false) => (0x28694f, 0x377558),
            (Self::Leaf, true) => (0x99d7b6, 0x357455),
            (Self::Almond, false) => (0x905020, 0x9e5a29),
            (Self::Almond, true) => (0xf0bb83, 0x99592a),
            (Self::Rose, false) => (0x9c4863, 0xa94f6c),
            (Self::Rose, true) => (0xf0abc1, 0xa14e69),
            (Self::Graphite, false) => (0x465768, 0x526473),
            (Self::Graphite, true) => (0xb8c8d7, 0x556676),
        };
        p.color_theme = self;
        p.accent = rgb(accent);
        p.button = rgb(button);
        p.selected = p
            .paper
            .lerp_to_gamma(p.accent, if dark { 0.19 } else { 0.12 });
        p.code = p.accent.lerp_to_gamma(p.text, 0.1);
        p.marker = p.paper.lerp_to_gamma(p.accent, 0.59);
        p.selection = p.accent.gamma_multiply(if dark { 0.32 } else { 0.22 });
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;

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
    fn every_accent_keeps_the_original_reading_surfaces() {
        for dark in [false, true] {
            let old = Palette::new(dark);
            for theme in ColorTheme::ALL {
                let p = theme.palette(dark);
                assert_eq!(
                    [
                        p.paper, p.side, p.panel, p.quote, p.code_bg, p.hover, p.border
                    ],
                    [
                        old.paper,
                        old.side,
                        old.panel,
                        old.quote,
                        old.code_bg,
                        old.hover,
                        old.border
                    ]
                );
                assert_eq!(
                    [p.ink, p.text, p.minor, p.muted],
                    [old.ink, old.text, old.minor, old.muted]
                );
                if theme != ColorTheme::Classic {
                    assert_ne!(p.accent, old.accent);
                    assert_ne!(p.button, old.button);
                }
            }
        }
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
