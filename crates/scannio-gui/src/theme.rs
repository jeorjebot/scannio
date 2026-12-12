//! Sistema visivo: una palette, una scala di spaziature, una tipografia e
//! pochi componenti riusati da tutte le viste.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Response, RichText, Sense, Stroke, Ui, Vec2,
};

pub const BG: Color32 = Color32::from_rgb(14, 16, 21);
pub const SURFACE: Color32 = Color32::from_rgb(22, 25, 32);
pub const CARD: Color32 = Color32::from_rgb(30, 34, 43);
pub const CARD_HI: Color32 = Color32::from_rgb(40, 45, 57);
pub const LINE: Color32 = Color32::from_rgb(44, 49, 61);
pub const TEXT: Color32 = Color32::from_rgb(230, 233, 239);
pub const MUTED: Color32 = Color32::from_rgb(139, 147, 167);
pub const ACCENT: Color32 = Color32::from_rgb(77, 163, 255);
pub const ON_ACCENT: Color32 = Color32::from_rgb(8, 20, 36);
pub const OK: Color32 = Color32::from_rgb(81, 207, 102);
pub const WARN: Color32 = Color32::from_rgb(255, 196, 61);
pub const ERR: Color32 = Color32::from_rgb(255, 107, 107);

/// Scala delle spaziature.
pub const S1: f32 = 4.0;
pub const S2: f32 = 8.0;
pub const S3: f32 = 12.0;
pub const S4: f32 = 16.0;
pub const S5: f32 = 24.0;

pub const RADIUS: f32 = 10.0;

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = SURFACE;
    v.window_fill = SURFACE;
    v.extreme_bg_color = BG;
    v.faint_bg_color = CARD;
    v.override_text_color = Some(TEXT);
    v.window_stroke = Stroke::new(1.0_f32, LINE);
    v.window_rounding = RADIUS.into();
    v.menu_rounding = RADIUS.into();
    v.window_shadow = egui::epaint::Shadow { offset: Vec2::new(0.0, 8.0), blur: 32.0, spread: 0.0, color: Color32::from_black_alpha(140) };
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.rounding = 8.0.into();
    }
    v.widgets.noninteractive.bg_fill = SURFACE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.inactive.bg_fill = CARD;
    v.widgets.inactive.weak_bg_fill = CARD;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.bg_fill = CARD_HI;
    v.widgets.hovered.weak_bg_fill = CARD_HI;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.active.bg_fill = CARD_HI;
    v.widgets.active.weak_bg_fill = CARD_HI;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.selection.bg_fill = ACCENT.linear_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.slider_trailing_fill = true;
    ctx.set_visuals(v);

    let mut s = (*ctx.style()).clone();
    s.spacing.item_spacing = Vec2::new(S2, S2);
    s.spacing.button_padding = Vec2::new(S3, 6.0);
    s.spacing.interact_size.y = 30.0;
    s.spacing.slider_width = 170.0;
    use egui::{FontFamily::Proportional, TextStyle::*};
    s.text_styles = [
        (Heading, FontId::new(20.0, Proportional)),
        (Body, FontId::new(14.0, Proportional)),
        (Button, FontId::new(14.0, Proportional)),
        (Small, FontId::new(12.0, Proportional)),
        (Monospace, FontId::new(13.0, egui::FontFamily::Monospace)),
    ]
    .into();
    ctx.set_style(s);
}

/// Etichetta di sezione: piccola, maiuscola, attenuata.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(S2);
    ui.label(RichText::new(title.to_uppercase()).size(11.0).color(MUTED).strong());
    ui.add_space(S1 / 2.0);
}

pub fn primary(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text.into()).color(ON_ACCENT).strong())
            .fill(ACCENT)
            .rounding(8.0)
            .min_size(Vec2::new(0.0, 34.0)),
    )
}

pub fn button(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add(egui::Button::new(text.into()).fill(CARD).rounding(8.0).min_size(Vec2::new(0.0, 30.0)))
}

pub fn danger(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add(egui::Button::new(RichText::new(text.into()).color(ERR)).fill(CARD).rounding(8.0).min_size(Vec2::new(0.0, 30.0)))
}

/// Selettore a segmenti; restituisce `true` se il valore cambia.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)], width: f32) -> bool {
    let h = 32.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
    ui.painter().rect_filled(rect, 9.0, BG);
    let seg = (width - 4.0) / options.len() as f32;
    let mut changed = false;
    for (i, (v, label)) in options.iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(rect.left() + 2.0 + seg * i as f32, rect.top() + 2.0), Vec2::new(seg, h - 4.0));
        let resp = ui.interact(r, ui.id().with(("seg", i, label)), Sense::click());
        let on = *value == *v;
        if on {
            ui.painter().rect_filled(r, 7.0, CARD_HI);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 7.0, CARD);
        }
        ui.painter().text(r.center(), Align2::CENTER_CENTER, *label, FontId::proportional(13.0), if on { TEXT } else { MUTED });
        if resp.clicked() && !on {
            *value = *v;
            changed = true;
        }
    }
    changed
}

/// Interruttore con etichetta a sinistra, allineato a tutta larghezza.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let size = Vec2::new(38.0, 22.0);
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            if resp.clicked() {
                *on = !*on;
                changed = true;
            }
            let t = ui.ctx().animate_bool(resp.id, *on);
            let fill = lerp_color(LINE, ACCENT, t);
            ui.painter().rect_filled(rect, 11.0, fill);
            let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
            ui.painter().circle_filled(Pos2::new(x, rect.center().y), 8.0, Color32::WHITE);
        });
    });
    changed
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Pillola di testo centrata in `center`, con icona opzionale a sinistra.
pub fn pill(painter: &egui::Painter, center: Pos2, text: &str, fg: Color32, bg: Color32) -> Rect {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(17.0), fg);
    let size = galley.size() + Vec2::new(S5 * 1.5, S3 * 1.4);
    let rect = Rect::from_center_size(center, size);
    painter.rect_filled(rect, size.y / 2.0, bg);
    painter.galley(rect.center() - galley.size() / 2.0, galley, fg);
    rect
}

/// Anello di avanzamento (0..1) che parte da ore 12.
pub fn ring(painter: &egui::Painter, center: Pos2, r: f32, frac: f32, color: Color32) {
    painter.circle_stroke(center, r, Stroke::new(3.0_f32, color.linear_multiply(0.25)));
    let n = 48;
    let end = (frac.clamp(0.0, 1.0) * n as f32).round() as usize;
    if end == 0 {
        return;
    }
    let pts: Vec<Pos2> = (0..=end)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 / n as f32 * std::f32::consts::TAU;
            center + Vec2::new(a.cos(), a.sin()) * r
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(3.0_f32, color)));
}

/// Stato vuoto: titolo e suggerimento centrati nel rettangolo.
pub fn empty_state(painter: &egui::Painter, rect: Rect, icon: &str, title: &str, hint: &str) {
    let c = rect.center();
    painter.text(c - Vec2::new(0.0, 34.0), Align2::CENTER_CENTER, icon, FontId::proportional(36.0), MUTED.linear_multiply(0.7));
    painter.text(c + Vec2::new(0.0, 6.0), Align2::CENTER_CENTER, title, FontId::proportional(17.0), TEXT);
    painter.text(c + Vec2::new(0.0, 30.0), Align2::CENTER_CENTER, hint, FontId::proportional(13.0), MUTED);
}

/// Etichetta "tasto" per le scorciatoie.
pub fn kbd(ui: &mut Ui, key: &str) {
    egui::Frame::default()
        .fill(BG)
        .rounding(5.0)
        .stroke(Stroke::new(1.0_f32, LINE))
        .inner_margin(egui::Margin::symmetric(5.0, 1.0))
        .show(ui, |ui| ui.label(RichText::new(key).size(11.0).color(MUTED)));
}

/// Rettangolo che contiene `size` adattato a `outer` mantenendo le proporzioni.
pub fn fit(outer: Rect, size: Vec2) -> Rect {
    let s = (outer.width() / size.x.max(1.0)).min(outer.height() / size.y.max(1.0));
    Rect::from_center_size(outer.center(), size * s)
}

/// Spinner discreto per elementi in elaborazione.
pub fn spinner(painter: &egui::Painter, center: Pos2, r: f32, time: f64) {
    let start = (time * 4.0) as f32;
    let pts: Vec<Pos2> = (0..=20)
        .map(|i| {
            let a = start + i as f32 / 20.0 * 4.2;
            center + Vec2::new(a.cos(), a.sin()) * r
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(2.5_f32, ACCENT)));
}
