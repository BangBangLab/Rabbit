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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LogoColors {
    pub tile: [u32; 3],
    pub paper: [u32; 2],
    pub curl: [u32; 2],
    pub face: u32,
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

    pub const fn index(self) -> usize {
        match self {
            Self::Classic => 0,
            Self::Mist => 1,
            Self::Leaf => 2,
            Self::Almond => 3,
            Self::Rose => 4,
            Self::Graphite => 5,
        }
    }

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

    pub const fn logo_colors(self, dark: bool) -> LogoColors {
        match (self, dark) {
            // Canonical Rabbit icon colors (must match assets/rabbit.svg).
            (Self::Classic, false) => LogoColors {
                tile: [0x7368ff, 0x5b44dd, 0x4229ab],
                paper: [0xffffff, 0xe9e6ff],
                curl: [0xc6bcff, 0x9d8ef6],
                face: 0x33265f,
            },
            (Self::Classic, true) => LogoColors {
                tile: [0x8175ff, 0x6450df, 0x472fb0],
                paper: [0xf4f3ff, 0xdbd6ff],
                curl: [0xb5a9ff, 0x8d7ef0],
                face: 0x2d2254,
            },
            (Self::Mist, false) => LogoColors {
                tile: [0x5d97d4, 0x3e70a7, 0x254d7a],
                paper: [0xffffff, 0xe7f1fc],
                curl: [0xb9d7f6, 0x7faee0],
                face: 0x1b3654,
            },
            (Self::Mist, true) => LogoColors {
                tile: [0x5a94d1, 0x3b6ea6, 0x244a75],
                paper: [0xf2f7fd, 0xd4e6fa],
                curl: [0x9ccafa, 0x6fa2d8],
                face: 0x1a3350,
            },
            (Self::Leaf, false) => LogoColors {
                tile: [0x529c7a, 0x377558, 0x21513b],
                paper: [0xffffff, 0xe6f5ee],
                curl: [0xb3dfc9, 0x79bd9d],
                face: 0x163a2a,
            },
            (Self::Leaf, true) => LogoColors {
                tile: [0x4e9876, 0x357455, 0x204f39],
                paper: [0xf2faf6, 0xd2efe0],
                curl: [0x99d7b6, 0x69b08e],
                face: 0x153827,
            },
            (Self::Almond, false) => LogoColors {
                tile: [0xc98047, 0x9e5a29, 0x733b14],
                paper: [0xffffff, 0xf9efe6],
                curl: [0xeac8aa, 0xcf9a6e],
                face: 0x4c260d,
            },
            (Self::Almond, true) => LogoColors {
                tile: [0xc98149, 0x99592a, 0x6d3a15],
                paper: [0xfcf6f0, 0xf4dfc9],
                curl: [0xf0bb83, 0xc98f58],
                face: 0x4a250c,
            },
            (Self::Rose, false) => LogoColors {
                tile: [0xd07190, 0xa94f6c, 0x7a3149],
                paper: [0xffffff, 0xfaebf0],
                curl: [0xebbac9, 0xd18aa1],
                face: 0x511e30,
            },
            (Self::Rose, true) => LogoColors {
                tile: [0xcf708f, 0xa14e69, 0x752f46],
                paper: [0xfcf3f6, 0xf5d7e1],
                curl: [0xf0abc1, 0xc97d96],
                face: 0x4e1c2e,
            },
            (Self::Graphite, false) => LogoColors {
                tile: [0x728799, 0x526473, 0x374552],
                paper: [0xffffff, 0xebf0f4],
                curl: [0xc2cfd9, 0x91a5b5],
                face: 0x24303b,
            },
            (Self::Graphite, true) => LogoColors {
                tile: [0x758a9c, 0x556676, 0x3b4957],
                paper: [0xf4f7f9, 0xd8e2ea],
                curl: [0xb8c8d7, 0x8ca1b3],
                face: 0x232e39,
            },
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

    #[test]
    fn logo_palettes_cover_all_themes_and_keep_contrast() {
        let mut indices = [false; ColorTheme::ALL.len()];
        for theme in ColorTheme::ALL {
            assert!(!indices[theme.index()], "duplicate index for {theme:?}");
            indices[theme.index()] = true;
            let light = theme.logo_colors(false);
            let dark = theme.logo_colors(true);
            assert_ne!(light, dark, "{theme:?} light/dark logos should both adapt");
            for (is_dark, colors) in [(false, light), (true, dark)] {
                let p = theme.palette(is_dark);
                let face = rgb(colors.face);
                let paper_top = rgb(colors.paper[0]);
                let paper_bot = rgb(colors.paper[1]);
                let tile_top = rgb(colors.tile[0]);
                let tile_mid = rgb(colors.tile[1]);
                assert!(
                    contrast(face, paper_top) >= 9.0 && contrast(face, paper_bot) >= 7.0,
                    "{theme:?} dark={is_dark} face contrast too low"
                );
                assert!(
                    contrast(paper_top, tile_mid) >= 4.0,
                    "{theme:?} dark={is_dark} rabbit/tile contrast too low"
                );
                assert!(
                    contrast(tile_mid, p.side) >= 2.8,
                    "{theme:?} dark={is_dark} tile/sidebar contrast too low"
                );
                assert!(
                    contrast(tile_top, p.panel) >= 3.0 || contrast(tile_mid, p.panel) >= 3.0,
                    "{theme:?} dark={is_dark} tile/panel contrast too low"
                );
            }
        }
        for dark in [false, true] {
            for (i, a) in ColorTheme::ALL.iter().enumerate() {
                for b in &ColorTheme::ALL[i + 1..] {
                    assert_ne!(
                        a.logo_colors(dark),
                        b.logo_colors(dark),
                        "{a:?} and {b:?} share logo colors (dark={dark})"
                    );
                }
            }
        }
    }
}
