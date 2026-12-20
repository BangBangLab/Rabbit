//! A layout preference expressed in logical points or a share of the usable
//! pane. No document text, font size or export settings participate.
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Default, Debug, PartialEq, Eq, Copy, Clone, Serialize, Deserialize)]
pub(super) enum Width {
    #[default]
    Auto,
    Reading,
    Wide,
    Percent(u8),
}

impl Width {
    pub const MIN: u8 = 30;
    pub const PRESETS: [(Self, &'static str); 4] = [
        (Self::Auto, "自适应"),
        (Self::Reading, "阅读"),
        (Self::Wide, "宽幅"),
        (Self::Percent(100), "铺满"),
    ];

    // Accept the old "wide" switch as well as the new preference.
    pub fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Width(Width),
            Legacy(bool),
        }
        Stored::deserialize(d).map(|value| match value {
            Stored::Legacy(true) => Self::Wide,
            Stored::Legacy(false) => Self::Auto,
            Stored::Width(Self::Percent(n)) => Self::Percent(n.clamp(Self::MIN, 100)),
            Stored::Width(width) => width,
        })
    }

    pub fn fit(self, pane: f32, available: f32, zoom: f32, source: bool) -> f32 {
        let reading = 770. * zoom.clamp(1., 1.14);
        let desired = match self {
            Self::Auto if source => available,
            Self::Auto => (reading + (pane - 1000.).max(0.) * 0.60).min(1920. * zoom.max(1.)),
            Self::Reading => reading,
            Self::Wide => (available * 0.9).max(1250.),
            Self::Percent(percent) => available * f32::from(percent.clamp(Self::MIN, 100)) / 100.,
        };
        // Very small split panes should remain usable at any preference.
        desired.max(320.).min(available).max(1.)
    }
}
