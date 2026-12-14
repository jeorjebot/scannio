//! Vista Editor: angoli trascinabili con lente, prima/dopo, effetto, tono,
//! rotazione. Durante il trascinamento si rielabora un'anteprima a 1400 px;
//! al rilascio la pagina a piena risoluzione (sempre in background).

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Stroke, TextureHandle, Vec2};
use scannio_core::geom::{Quad, P};
use scannio_core::types::{Effect, Tone};
use scannio_scan::project::{Page, Project};

use crate::theme::*;
use crate::workers::DISPLAY;
use crate::{to_color, App, View};

const ORIGINAL: u32 = 2400;

pub struct Editor {
    pub page: u64,
    work: Page,
    /// Render all'apertura: il "prima" del confronto.
    before: String,
    after: Option<TextureHandle>,
    seq: u64,
    drag: Option<usize>,
    pending: bool,
    split: f32,
    orig_size: Vec2,
}

impl Editor {
    pub fn new(project: &Project, id: u64) -> Self {
        let work = project.page(id).cloned().expect("pagina");
        let orig_size = image::image_dimensions(project.path(&work.original)).map(|(w, h)| Vec2::new(w as f32, h as f32)).unwrap_or(Vec2::new(4.0, 3.0));
        Self { page: id, before: work.rendered.clone(), work, after: None, seq: 1, drag: None, pending: false, split: 0.5, orig_size }
    }

    /// Dopo un annulla o una modifica esterna: riparte dallo stato del progetto.
    pub fn resync(&mut self, project: &Project) {
        if let Some(p) = project.page(self.page) {
            self.work = p.clone();
            self.pending = false;
            self.after = None;
            self.seq += 1;
        }
    }

    pub fn on_preview(&mut self, ctx: &egui::Context, page: u64, seq: u64, image: &scannio_core::image::Rgb) {
        if page == self.page && seq == self.seq {
            match &mut self.after {
                Some(t) => t.set(to_color(image), egui::TextureOptions::LINEAR),
                None => self.after = Some(ctx.load_texture("editor-after", to_color(image), egui::TextureOptions::LINEAR)),
            }
        }
    }

    pub fn on_rendered(&mut self, project: &Project, id: u64) {
        if id == self.page && !self.pending {
            if let Some(p) = project.page(id) {
                self.work.rendered = p.rendered.clone();
                self.work.size = p.size;
                self.after = None;
            }
        }
    }

    fn changed(&mut self, app: &mut App) {
        self.seq += 1;
        self.pending = true;
        app.request_preview(&self.work, self.seq);
    }

    /// Scrive le modifiche nel progetto e chiede il render definitivo.
    fn commit(&mut self, app: &mut App) {
        self.pending = false;
        self.seq += 1;
        app.checkpoint();
        if let Some(p) = app.project.page_mut(self.page) {
            p.quad = self.work.quad;
            p.edit = self.work.edit;
        }
        app.rerender(self.page);
    }
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut ed) = app.editor.take() else { return };
    // Rilascio del mouse: la modifica diventa definitiva.
    if ed.pending && !ctx.input(|i| i.pointer.any_down()) {
        ed.commit(app);
    }
    let nav = controls(app, &mut ed, ctx);
    egui::CentralPanel::default().frame(egui::Frame::default().fill(BG).inner_margin(egui::Margin::same(S4))).show(ctx, |ui| {
        let full = ui.available_rect_before_wrap();
        let gap = S4;
        let left = Rect::from_min_max(full.min, Pos2::new(full.center().x - gap / 2.0, full.bottom()));
        let right = Rect::from_min_max(Pos2::new(full.center().x + gap / 2.0, full.top()), full.max);
        original_pane(app, &mut ed, ui, left);
        result_pane(app, &mut ed, ui, right);
    });
    if app.editor.is_none() {
        app.editor = Some(ed);
    }
    match nav {
        Some(Nav::Step(d)) => step(app, d),
        Some(Nav::Delete) => delete_current(app),
        Some(Nav::Undo) => app.undo(),
        Some(Nav::Retake(id)) => app.retake(id),
        None => {}
    }
}

enum Nav {
    Step(i32),
    Delete,
    Undo,
    Retake(u64),
}

fn pane_title(painter: &egui::Painter, rect: Rect, title: &str, hint: &str) {
    painter.text(rect.left_top() + Vec2::new(S4, S4), Align2::LEFT_TOP, title, FontId::proportional(14.0), TEXT);
    painter.text(rect.right_top() + Vec2::new(-S4, S4 + 1.0), Align2::RIGHT_TOP, hint, FontId::proportional(12.0), MUTED);
}

fn original_pane(app: &mut App, ed: &mut Editor, ui: &mut egui::Ui, rect: Rect) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, RADIUS + 4.0, SURFACE);
    pane_title(&painter, rect, "Originale", "trascina gli angoli");
    let area = Rect::from_min_max(rect.min + Vec2::new(S4, 44.0), rect.max - Vec2::splat(S4));
    let Some(tex) = app.texture(&ed.work.original, ORIGINAL) else {
        spinner(&painter, area.center(), 12.0, ui.input(|i| i.time));
        return;
    };
    let img = fit(area, ed.orig_size);
    painter.image(tex.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    let s = img.width() / ed.orig_size.x;
    let to_screen = |p: P| img.min + Vec2::new(p.x, p.y) * s;
    let to_frame = |p: Pos2| {
        let v = (p - img.min) / s;
        P::new(v.x.clamp(0.0, ed.orig_size.x), v.y.clamp(0.0, ed.orig_size.y))
    };
    let auto = ed.work.quad.is_none();
    let quad = ed.work.quad.unwrap_or_else(|| {
        let (w, h) = (ed.orig_size.x, ed.orig_size.y);
        let m = 0.03 * w.min(h);
        Quad::new(P::new(m, m), P::new(w - m, m), P::new(w - m, h - m), P::new(m, h - m))
    });
    let mut corners = quad.corners();
    let pts: Vec<Pos2> = corners.iter().map(|c| to_screen(*c)).collect();
    // Fuori dal foglio: velo scuro.
    painter.add(egui::Shape::convex_polygon(pts.clone(), ACCENT.linear_multiply(0.06), Stroke::NONE));
    if auto {
        let mut closed = pts.clone();
        closed.push(pts[0]);
        painter.add(egui::Shape::dashed_line(&closed, Stroke::new(2.0_f32, ACCENT), 10.0, 6.0));
    } else {
        painter.add(egui::Shape::closed_line(pts.clone(), Stroke::new(2.0_f32, ACCENT)));
    }
    let mut moved = false;
    for (i, p) in pts.iter().enumerate() {
        let id = ui.id().with(("corner", i));
        let r = ui.interact(Rect::from_center_size(*p, Vec2::splat(30.0)), id, egui::Sense::drag());
        if r.drag_started() {
            ed.drag = Some(i);
        }
        if r.dragged() {
            if let Some(pos) = ui.ctx().pointer_interact_pos() {
                corners[i] = to_frame(pos);
                moved = true;
            }
        }
        if r.drag_stopped() {
            ed.drag = None;
        }
        let hot = r.hovered() || ed.drag == Some(i);
        painter.circle_filled(*p, if hot { 9.0 } else { 7.0 }, Color32::WHITE);
        painter.circle_stroke(*p, if hot { 9.0 } else { 7.0 }, Stroke::new(2.5_f32, ACCENT));
        if hot {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
    }
    if moved {
        ed.work.quad = Some(Quad::new(corners[0], corners[1], corners[2], corners[3]));
        ed.changed(app);
    }
    if auto {
        painter.text(area.center_bottom() + Vec2::new(0.0, -6.0), Align2::CENTER_BOTTOM, "foglio non rilevato: sposta gli angoli", FontId::proportional(12.0), WARN);
    }

    // Lente sull'angolo trascinato.
    let lens = ed.drag.or(app.loupe_demo.then_some(0));
    if let Some(i) = lens {
        let c = to_screen(corners[i]);
        let size = 150.0;
        let zoom = 4.0;
        // Nell'angolo del riquadro più lontano dal punto: non copre mai il bordo.
        let inner = area.shrink(S2);
        let x = if c.x < area.center().x { inner.right() - size } else { inner.left() };
        let y = if c.y < area.center().y { inner.bottom() - size } else { inner.top() };
        let lr = Rect::from_min_size(Pos2::new(x, y), Vec2::splat(size));
        let uv_half = Vec2::splat(size / zoom / 2.0) / img.size();
        let uc = (c - img.min) / img.size();
        let uv = Rect::from_min_max(Pos2::new(uc.x - uv_half.x, uc.y - uv_half.y), Pos2::new(uc.x + uv_half.x, uc.y + uv_half.y));
        let fg = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("loupe")));
        fg.rect_filled(lr.expand(3.0), 12.0, BG);
        fg.image(tex.id(), lr, uv, Color32::WHITE);
        fg.line_segment([lr.center_top(), lr.center_bottom()], Stroke::new(1.0_f32, ACCENT.linear_multiply(0.8)));
        fg.line_segment([lr.left_center(), lr.right_center()], Stroke::new(1.0_f32, ACCENT.linear_multiply(0.8)));
        fg.rect_stroke(lr, 10.0, Stroke::new(2.0_f32, ACCENT));
    }
}

fn result_pane(app: &mut App, ed: &mut Editor, ui: &mut egui::Ui, rect: Rect) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, RADIUS + 4.0, SURFACE);
    pane_title(&painter, rect, "Risultato", "trascina per confrontare");
    let area = Rect::from_min_max(rect.min + Vec2::new(S4, 44.0), rect.max - Vec2::splat(S4));
    let after = ed.after.clone().or_else(|| app.texture(&ed.work.rendered, DISPLAY));
    let before = app.texture(&ed.before, DISPLAY);
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    let Some(after) = after else {
        spinner(&painter, area.center(), 12.0, ui.input(|i| i.time));
        return;
    };
    let resp = ui.interact(area, ui.id().with("split"), egui::Sense::click_and_drag());
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            ed.split = ((pos.x - area.left()) / area.width()).clamp(0.0, 1.0);
        }
    }
    let x = area.left() + area.width() * ed.split;
    let a = fit(area, after.size_vec2());
    painter.with_clip_rect(Rect::from_min_max(Pos2::new(x, area.top()), area.max)).image(after.id(), a, uv, Color32::WHITE);
    if let Some(b) = &before {
        let br = fit(area, b.size_vec2());
        painter.with_clip_rect(Rect::from_min_max(area.min, Pos2::new(x, area.bottom()))).image(b.id(), br, uv, Color32::WHITE);
    }
    painter.line_segment([Pos2::new(x, area.top()), Pos2::new(x, area.bottom())], Stroke::new(2.0_f32, Color32::WHITE));
    let knob = Pos2::new(x, area.center().y);
    painter.circle_filled(knob, 14.0, Color32::WHITE);
    painter.text(knob, Align2::CENTER_CENTER, "◀▶", FontId::proportional(10.0), BG);
    let chip = |pos: Pos2, align: Align2, text: &str| {
        let g = painter.layout_no_wrap(text.to_string(), FontId::proportional(12.0), TEXT);
        let r = align.anchor_size(pos, g.size() + Vec2::new(14.0, 8.0));
        painter.rect_filled(r, 6.0, Color32::from_black_alpha(170));
        painter.galley(r.center() - g.size() / 2.0, g, TEXT);
    };
    chip(area.left_top() + Vec2::new(8.0, 8.0), Align2::LEFT_TOP, "Prima");
    chip(area.right_top() + Vec2::new(-8.0, 8.0), Align2::RIGHT_TOP, "Dopo");
    if ed.pending || app.busy.contains(&ed.page) {
        spinner(&painter, area.right_bottom() + Vec2::new(-20.0, -20.0), 8.0, ui.input(|i| i.time));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
}

fn controls(app: &mut App, ed: &mut Editor, ctx: &egui::Context) -> Option<Nav> {
    let mut nav = None;
    egui::SidePanel::right("editor-side")
        .exact_width(300.0)
        .resizable(false)
        .frame(egui::Frame::default().fill(SURFACE).inner_margin(egui::Margin::same(S4)))
        .show(ctx, |ui| {
            let w = ui.available_width();
            // Navigazione tra le pagine.
            let (doc_name, idx, count) = app
                .project
                .locate(ed.page)
                .and_then(|(d, i)| app.project.doc(d).map(|doc| (doc.name.clone(), i, doc.pages.len())))
                .unwrap_or_default();
            ui.horizontal(|ui| {
                if button(ui, "◀").on_hover_text("Pagina precedente (←)").clicked() {
                    nav = Some(Nav::Step(-1));
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(format!("Pagina {} di {}", idx + 1, count)).strong());
                    ui.label(RichText::new(doc_name).small().color(MUTED));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, "▶").on_hover_text("Pagina successiva (→)").clicked() {
                        nav = Some(Nav::Step(1));
                    }
                });
            });

            section(ui, "Effetto");
            let mut effect = ed.work.edit.effect;
            if segmented(ui, &mut effect, &[(Effect::Color, "Colore"), (Effect::Grayscale, "Grigi"), (Effect::BlackAndWhite, "B/N"), (Effect::Photo, "Foto")], w) {
                ed.work.edit.effect = effect;
                ed.changed(app);
            }

            section(ui, "Tono");
            let mut tone = ed.work.edit.tone;
            let slider = |ui: &mut egui::Ui, v: &mut f32, range: std::ops::RangeInclusive<f32>, label: &str| {
                ui.label(RichText::new(label).color(MUTED));
                ui.spacing_mut().slider_width = w - 64.0;
                ui.add(egui::Slider::new(v, range).fixed_decimals(2)).changed()
            };
            let mut t = false;
            t |= slider(ui, &mut tone.brightness, -0.5..=0.5, "Luminosità");
            t |= slider(ui, &mut tone.contrast, 0.5..=2.0, "Contrasto");
            t |= slider(ui, &mut tone.gamma, 0.4..=2.5, "Gamma");
            if !tone.is_neutral() && button(ui, "Ripristina tono").clicked() {
                tone = Tone::default();
                t = true;
            }
            if t {
                ed.work.edit.tone = tone;
                ed.changed(app);
            }

            section(ui, "Orientamento e ritaglio");
            ui.horizontal(|ui| {
                if button(ui, "⟲ Sinistra").clicked() {
                    ed.work.edit.rotate = (ed.work.edit.rotate + 3) % 4;
                    ed.changed(app);
                }
                if button(ui, "⟳ Destra").clicked() {
                    ed.work.edit.rotate = (ed.work.edit.rotate + 1) % 4;
                    ed.changed(app);
                }
            });
            ui.horizontal(|ui| {
                if button(ui, "Rileva foglio").on_hover_text("Angoli dal rilevamento automatico").clicked() {
                    ed.work.quad = None;
                    ed.changed(app);
                }
                if button(ui, "Inquadratura intera").clicked() {
                    let (w, h) = (ed.orig_size.x, ed.orig_size.y);
                    ed.work.quad = Some(Quad::new(P::new(0.0, 0.0), P::new(w, 0.0), P::new(w, h), P::new(0.0, h)));
                    ed.changed(app);
                }
            });

            section(ui, "Documento");
            if ui.add_sized([w, 32.0], egui::Button::new("Applica effetto e tono a tutto il documento").fill(CARD)).clicked() {
                apply_to_document(app, ed);
            }

            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                ui.horizontal(|ui| {
                    kbd(ui, &format!("{}+Z", crate::CMD));
                    ui.label(RichText::new("annulla ·").small().color(MUTED));
                    kbd(ui, "R");
                    ui.label(RichText::new("ruota ·").small().color(MUTED));
                    kbd(ui, "Esc");
                    ui.label(RichText::new("griglia").small().color(MUTED));
                });
                ui.add_space(S2);
                ui.horizontal(|ui| {
                    if danger(ui, "Elimina").on_hover_text("Canc").clicked() {
                        nav = Some(Nav::Delete);
                    }
                    if button(ui, "Riscatta").on_hover_text("Il prossimo scatto sostituisce questa pagina").clicked() {
                        nav = Some(Nav::Retake(ed.page));
                    }
                    if button(ui, "Annulla").clicked() {
                        nav = Some(Nav::Undo);
                    }
                });
            });
        });
    nav
}

fn apply_to_document(app: &mut App, ed: &mut Editor) {
    if ed.pending {
        ed.commit(app);
    }
    let Some((doc, _)) = app.project.locate(ed.page) else { return };
    app.checkpoint();
    let ids: Vec<u64> = app.project.doc(doc).unwrap().pages.iter().map(|p| p.id).filter(|id| *id != ed.page).collect();
    for &id in &ids {
        let p = app.project.page_mut(id).unwrap();
        p.edit.effect = ed.work.edit.effect;
        p.edit.tone = ed.work.edit.tone;
        app.rerender(id);
    }
    app.toast(format!("Applicato a {} pagine: elaborazione in corso", ids.len()), ACCENT);
}

/// Pagina successiva/precedente nell'ordine del progetto.
pub fn step(app: &mut App, dir: i32) {
    let Some(cur) = app.editor.as_ref().map(|e| e.page) else { return };
    let order: Vec<u64> = app.project.documents.iter().flat_map(|d| &d.pages).map(|p| p.id).collect();
    if let Some(i) = order.iter().position(|x| *x == cur) {
        let j = i as i32 + dir;
        if j >= 0 && (j as usize) < order.len() {
            app.open_editor(order[j as usize]);
        }
    }
}

pub fn delete_current(app: &mut App) {
    let Some(cur) = app.editor.as_ref().map(|e| e.page) else { return };
    let order: Vec<u64> = app.project.documents.iter().flat_map(|d| &d.pages).map(|p| p.id).collect();
    let i = order.iter().position(|x| *x == cur).unwrap_or(0);
    let next = order.get(i + 1).or_else(|| i.checked_sub(1).and_then(|k| order.get(k))).copied();
    app.delete(&[cur]);
    match next {
        Some(n) => app.open_editor(n),
        None => {
            app.editor = None;
            app.view = View::Review;
        }
    }
}
