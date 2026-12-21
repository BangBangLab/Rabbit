use eframe::egui::{self, *};
use rabbit_markdown::media::{self, Face};
mod colors;
pub use colors::ColorTheme;

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Bold".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}
pub fn icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Icon".into()))
}
pub fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
pub fn bounds(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(0.), h.max(0.)))
}
pub fn stroke(p: &Painter, r: Rect, radius: u8, color: Color32) {
    p.rect_stroke(r, radius, Stroke::new(1., color), StrokeKind::Inside);
}
pub fn glyph(p: &Painter, pos: Pos2, s: &str, size: f32, c: Color32) {
    p.text(pos, Align2::CENTER_CENTER, s, icon(size), c);
}
pub fn label(p: &Painter, pos: Pos2, s: &str, f: FontId, c: Color32) {
    p.text(pos, Align2::LEFT_CENTER, s, f, c);
}
pub fn text_width(p: &Painter, text: &str, face: FontId) -> f32 {
    p.layout_no_wrap(text.to_owned(), face, Color32::WHITE)
        .size()
        .x
        .ceil()
}

/// Keep the caption centered. If a translation only fits without its icon,
/// retain the full text. The narrowest buttons still have a tooltip.
pub fn caption(p: &Painter, r: Rect, symbol: &str, name: &str, face: FontId, color: Color32) {
    let width = text_width(p, name, face.clone());
    let center = r.center();
    if width + 31. <= r.width() {
        glyph(p, center - vec2(width / 2. + 3., 0.), symbol, 16.5, color);
        label(p, center + vec2(11. - width / 2., 0.), name, face, color);
    } else if width + 5. <= r.width() {
        p.text(center, Align2::CENTER_CENTER, name, face, color);
    } else {
        glyph(p, center, symbol, 17., color);
    }
}

pub fn short(p: &Painter, pos: Pos2, s: &str, f: FontId, c: Color32, max: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_owned(), f, c);
    job.wrap.max_width = max.max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = p.layout_job(job);
    p.galley(pos2(pos.x, pos.y - g.size().y * 0.5), g, c);
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut install = |key: &str, face| {
        media::shared_font(face).map(|b| {
            fonts
                .font_data
                .insert(key.to_owned(), FontData::from_static(b).into());
            key.to_owned()
        })
    };
    let latin = install("UI", Face::Latin);
    let body = install("CJK", Face::Body);
    let strong = install("Semibold", Face::LatinBold);
    let cjk_bold = install("CJK Bold", Face::Bold);
    let code = install("Code", Face::Mono);
    let symbols = install("Symbols", Face::Symbols);
    let mut normal = vec![];
    normal.extend(latin);
    normal.extend(body.clone());
    normal.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    // Include keyboard symbols such as ⌥ without displacing the body font.
    normal.extend(symbols);
    let mut emphasis = vec![];
    emphasis.extend(strong);
    emphasis.extend(cjk_bold);
    emphasis.extend(normal.iter().cloned());
    let mut mono = vec![];
    mono.extend(code);
    mono.extend(
        fonts
            .families
            .get(&FontFamily::Monospace)
            .cloned()
            .unwrap_or_default(),
    );
    mono.extend(normal.iter().cloned());
    fonts.font_data.insert(
        "Phosphor".into(),
        FontData::from_static(egui_phosphor::Variant::Regular.font_bytes()).into(),
    );
    fonts.families.insert(FontFamily::Proportional, normal);
    fonts
        .families
        .insert(FontFamily::Name("Bold".into()), emphasis);
    fonts.families.insert(FontFamily::Monospace, mono);
    fonts
        .families
        .insert(FontFamily::Name("Icon".into()), vec!["Phosphor".into()]);
    ctx.set_fonts(fonts);
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub color_theme: ColorTheme,
    pub paper: Color32,
    pub side: Color32,
    pub panel: Color32,
    pub border: Color32,
    pub ink: Color32,
    pub text: Color32,
    pub minor: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub button: Color32,
    pub selected: Color32,
    pub hover: Color32,
    pub code: Color32,
    pub code_bg: Color32,
    pub quote: Color32,
    pub marker: Color32,
    pub selection: Color32,
    pub found: Color32,
    pub error: Color32,
    pub ok: Color32,
}
impl Palette {
    pub fn new(dark: bool) -> Self {
        let pick = |day, night| rgb(if dark { night } else { day });
        Self {
            dark,
            color_theme: ColorTheme::Classic,
            paper: pick(0xffffff, 0x1d1e26),
            side: pick(0xf7f8fc, 0x181920),
            panel: pick(0xffffff, 0x262831),
            border: pick(0xe6e7ee, 0x353742),
            ink: pick(0x202337, 0xf2f3fb),
            text: pick(0x373b50, 0xd8dbe9),
            minor: pick(0x62687d, 0xb0b4c9),
            muted: pick(0x878da1, 0x8a90a6),
            accent: pick(0x6756d8, 0xb5a9ff),
            button: pick(0x6c59df, 0x735de2),
            selected: pick(0xebe8ff, 0x363251),
            hover: pick(0xeff0f6, 0x30323d),
            code: pick(0x6951bd, 0xc6afff),
            code_bg: pick(0xf5f6fa, 0x252731),
            quote: pick(0xf8f8fe, 0x262635),
            marker: pick(0x9f95e7, 0x8476db),
            selection: if dark {
                Color32::from_rgba_unmultiplied(127, 113, 236, 112)
            } else {
                Color32::from_rgba_unmultiplied(137, 122, 248, 74)
            },
            found: if dark {
                Color32::from_rgba_unmultiplied(252, 183, 74, 83)
            } else {
                Color32::from_rgba_unmultiplied(255, 211, 73, 123)
            },
            error: pick(0xc14857, 0xff9096),
            ok: pick(0x339473, 0x6cd4b3),
        }
    }
    pub fn apply(self, ctx: &egui::Context) {
        let mut visuals = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.panel_fill = self.paper;
        visuals.window_fill = self.panel;
        visuals.extreme_bg_color = self.code_bg;
        visuals.window_stroke = Stroke::new(1., self.border);
        visuals.widgets.noninteractive.fg_stroke.color = self.text;
        visuals.widgets.inactive.fg_stroke.color = self.text;
        visuals.widgets.hovered.fg_stroke.color = self.accent;
        visuals.widgets.active.fg_stroke.color = self.accent;
        visuals.selection.bg_fill = self.selected;
        visuals.selection.stroke = Stroke::new(1.5, self.accent);
        visuals.hyperlink_color = self.accent;
        ctx.set_visuals(visuals);
        ctx.global_style_mut(|style| {
            style.text_styles.insert(TextStyle::Body, font(14.));
            style.text_styles.insert(TextStyle::Button, font(14.));
            style.text_styles.insert(TextStyle::Heading, bold(20.));
            style.spacing.item_spacing = vec2(8., 6.);
        });
    }
}

pub fn hover(ui: &Ui, id: impl std::hash::Hash + std::fmt::Debug, r: Rect, tip: &str) -> Response {
    let response = ui
        .interact(r, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if tip.is_empty() {
        response
    } else {
        response.on_hover_text(tip)
    }
}
pub fn icon_button(
    ui: &Ui,
    theme: Palette,
    id: impl std::hash::Hash + std::fmt::Debug,
    r: Rect,
    s: &str,
    tip: &str,
    active: bool,
) -> bool {
    let resp = hover(ui, id, r, tip);
    let c = if active {
        theme.accent
    } else if resp.hovered() {
        theme.ink
    } else {
        theme.minor
    };
    if active || resp.hovered() {
        ui.painter()
            .rect_filled(r, 6, if active { theme.selected } else { theme.hover });
    }
    glyph(ui.painter(), r.center(), s, 19., c);
    resp.clicked()
}

/// Place a cancel button and primary action from the right edge of a dialog.
pub fn dialog_buttons(p: &Painter, right: Pos2, action: &str) -> (Rect, Rect) {
    let w = (text_width(p, action, bold(13.)) + 22.).max(96.);
    let c = (text_width(p, tr!("取消"), bold(13.)) + 20.).max(74.);
    let apply = bounds(right.x - w, right.y - 17., w, 34.);
    let cancel = bounds(apply.left() - c - 10., apply.top(), c, 34.);
    (cancel, apply)
}

pub fn button(
    ui: &Ui,
    t: Palette,
    id: &str,
    r: Rect,
    text: &str,
    solid: bool,
    enabled: bool,
) -> bool {
    let resp = ui.interact(
        r,
        ui.scope_id().with(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let over = resp.hovered() && enabled;
    let fill = if !enabled {
        t.hover
    } else if solid {
        if over {
            t.button.gamma_multiply(0.88)
        } else {
            t.button
        }
    } else if over {
        t.hover
    } else {
        t.panel
    };
    ui.painter().rect_filled(r, 7, fill);
    if !solid {
        stroke(ui.painter(), r, 7, t.border);
    }
    let c = if !enabled {
        t.muted
    } else if solid {
        Color32::WHITE
    } else {
        t.text
    };
    ui.painter()
        .text(r.center(), Align2::CENTER_CENTER, text, bold(13.), c);
    enabled && resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
