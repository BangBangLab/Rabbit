//! Design tokens for OpenUI SVG rendering in light and dark modes.

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub bg: &'static str,
    pub card: &'static str,
    pub sunk: &'static str,
    pub border: &'static str,
    pub divider: &'static str,
    pub ink: &'static str,
    pub text: &'static str,
    pub muted: &'static str,
    pub accent: &'static str,
    pub accent_soft: &'static str,
    pub accent_fg: &'static str,
    pub info_bg: &'static str,
    pub info_fg: &'static str,
    pub info_border: &'static str,
    pub success_bg: &'static str,
    pub success_fg: &'static str,
    pub success_border: &'static str,
    pub warning_bg: &'static str,
    pub warning_fg: &'static str,
    pub warning_border: &'static str,
    pub danger_bg: &'static str,
    pub danger_fg: &'static str,
    pub danger_border: &'static str,
    pub chart: [&'static str; 8],
}

impl Theme {
    pub const fn new(dark: bool) -> Self {
        if dark {
            Self {
                bg: "#1B1C26",
                card: "#232534",
                sunk: "#1E202C",
                border: "#36384C",
                divider: "#2F3144",
                ink: "#F1F3FC",
                text: "#D9DDF0",
                muted: "#959AB4",
                accent: "#8E82F7",
                accent_soft: "#302D4B",
                accent_fg: "#FFFFFF",
                info_bg: "#212D46",
                info_fg: "#8EC5FF",
                info_border: "#36507A",
                success_bg: "#1D342C",
                success_fg: "#76DBAE",
                success_border: "#2E604E",
                warning_bg: "#3A2F1C",
                warning_fg: "#F3C669",
                warning_border: "#6C5228",
                danger_bg: "#3D222B",
                danger_fg: "#FF929B",
                danger_border: "#6E3545",
                chart: [
                    "#8E82F7", "#52C7B8", "#F4A261", "#64B5F6", "#E57399", "#AED581", "#FFD54F",
                    "#BA68C8",
                ],
            }
        } else {
            Self {
                bg: "#F8F8FC",
                card: "#FFFFFF",
                sunk: "#F3F4FA",
                border: "#E0E2EE",
                divider: "#EAEBF4",
                ink: "#1E2235",
                text: "#353950",
                muted: "#6B708A",
                accent: "#5D4EC8",
                accent_soft: "#EEECFC",
                accent_fg: "#FFFFFF",
                info_bg: "#EEF5FF",
                info_fg: "#2563EB",
                info_border: "#C3DCFD",
                success_bg: "#ECFDF5",
                success_fg: "#0F8A5F",
                success_border: "#B7EBD6",
                warning_bg: "#FFFBEB",
                warning_fg: "#B4690E",
                warning_border: "#F7DC94",
                danger_bg: "#FEF2F2",
                danger_fg: "#C8323F",
                danger_border: "#F8C2C6",
                chart: [
                    "#5D4EC8", "#1CA69A", "#E67E22", "#3B82F6", "#D9468F", "#65A30D", "#D97706",
                    "#8B5CF6",
                ],
            }
        }
    }

    pub fn semantic(&self, variant: &str) -> (&'static str, &'static str, &'static str) {
        match variant.to_ascii_lowercase().as_str() {
            "info" => (self.info_bg, self.info_fg, self.info_border),
            "success" => (self.success_bg, self.success_fg, self.success_border),
            "warning" => (self.warning_bg, self.warning_fg, self.warning_border),
            "error" | "danger" | "destructive" => {
                (self.danger_bg, self.danger_fg, self.danger_border)
            }
            _ => (self.sunk, self.muted, self.border),
        }
    }

    pub fn chart_color(&self, index: usize) -> &'static str {
        self.chart[index % self.chart.len()]
    }
}
