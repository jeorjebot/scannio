//! Vista Revisione: griglia grande per documento, selezione multipla,
//! trascina per riordinare o spostare tra documenti.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Stroke, Vec2};
use scannio_scan::project::Side;

use crate::theme::*;
use crate::workers::THUMB;
use crate::{App, View};

/// Pagine trascinate (in ordine di progetto).
struct DragPages(Vec<u64>);

const CW: f32 = 156.0;
const IH: f32 = 204.0;

enum Action {
    Move { ids: Vec<u64>, doc: u64, index: usize },
    Split { doc: u64, at: usize },
    MergePrev(u64),
    DeleteDoc(u64),
    ScanHere(u64),
    Rename(u64),
    CommitRename,
    Export(u64),
    Click { id: u64, ctrl: bool, shift: bool },
    Open(u64),
    Rotate(Vec<u64>, u8),
    Delete(Vec<u64>),
    Retake(u64),
    ToNewDoc(Vec<u64>),
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let mut actions = Vec::new();
    toolbar(app, ctx, &mut actions);
    egui::CentralPanel::default().frame(egui::Frame::default().fill(BG).inner_margin(egui::Margin::symmetric(S5, S4))).show(ctx, |ui| {
        let total: usize = app.project.documents.iter().map(|d| d.pages.len()).sum();
        if total == 0 && app.pending() == 0 {
            let rect = ui.available_rect_before_wrap();
            empty_state(ui.painter(), rect, "📄", "Ancora nessuna pagina", "Vai a Scansione e premi Spazio, o lascia fare allo scatto automatico");
            let r = Rect::from_center_size(rect.center() + Vec2::new(0.0, 72.0), Vec2::new(160.0, 36.0));
            if ui.put(r, egui::Button::new(RichText::new("Vai a Scansione").color(ON_ACCENT).strong()).fill(ACCENT)).clicked() {
                app.view = View::Scan;
            }
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let docs = app.project.documents.clone();
            for (di, doc) in docs.iter().enumerate() {
                header(app, ui, doc, di, &mut actions);
                grid(app, ui, doc, &mut actions);
                ui.add_space(S5);
            }
        });
    });
    // Fantasma delle pagine trascinate.
    if let Some(p) = egui::DragAndDrop::payload::<DragPages>(ctx) {
        if let Some(pos) = ctx.pointer_interact_pos() {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("drag-ghost")));
            let first = p.0.first().and_then(|id| app.project.page(*id)).map(|pg| pg.rendered.clone());
            let r = Rect::from_min_size(pos + Vec2::new(12.0, 12.0), Vec2::new(78.0, 102.0));
            if p.0.len() > 1 {
                painter.rect_filled(r.translate(Vec2::new(5.0, 5.0)), 6.0, CARD_HI);
            }
            painter.rect_filled(r, 6.0, CARD_HI);
            if let Some(t) = first.and_then(|rel| app.tex.iter().find(|((r2, _), _)| *r2 == rel).map(|(_, t)| t.clone())) {
                painter.image(t.id(), fit(r.shrink(4.0), t.size_vec2()), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::from_white_alpha(220));
            }
            painter.rect_stroke(r, 6.0, Stroke::new(1.5_f32, ACCENT));
            if p.0.len() > 1 {
                painter.circle_filled(r.right_top(), 12.0, ACCENT);
                painter.text(r.right_top(), Align2::CENTER_CENTER, p.0.len().to_string(), FontId::proportional(12.0), ON_ACCENT);
            }
        }
    }
    apply(app, actions);
}

fn toolbar(app: &mut App, ctx: &egui::Context, actions: &mut Vec<Action>) {
    egui::TopBottomPanel::top("review-bar")
        .exact_height(52.0)
        .frame(egui::Frame::default().fill(SURFACE).inner_margin(egui::Margin::symmetric(S5, 0.0)).stroke(Stroke::new(1.0_f32, LINE)))
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                let sel = app.selection();
                let n = sel.len();
                if n == 0 {
                    ui.label(RichText::new(format!("Clic per selezionare · {}/Maiusc per più pagine · trascina per riordinare", crate::CMD)).color(MUTED));
                } else {
                    ui.label(RichText::new(if n == 1 { "1 pagina selezionata".to_string() } else { format!("{n} pagine selezionate") }).strong());
                    ui.add_space(S2);
                    if button(ui, "⟲").on_hover_text("Ruota a sinistra (Maiusc+R)").clicked() {
                        actions.push(Action::Rotate(sel.clone(), 3));
                    }
                    if button(ui, "⟳").on_hover_text("Ruota a destra (R)").clicked() {
                        actions.push(Action::Rotate(sel.clone(), 1));
                    }
                    if n == 1 && button(ui, "Modifica").on_hover_text("Invio").clicked() {
                        actions.push(Action::Open(sel[0]));
                    }
                    if n == 1 && button(ui, "Riscatta").on_hover_text("Il prossimo scatto sostituisce questa pagina").clicked() {
                        actions.push(Action::Retake(sel[0]));
                    }
                    if button(ui, "In un nuovo documento").clicked() {
                        actions.push(Action::ToNewDoc(sel.clone()));
                    }
                    if danger(ui, "Elimina").on_hover_text("Canc").clicked() {
                        actions.push(Action::Delete(sel.clone()));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, "+ Nuovo documento").clicked() {
                        app.new_scan_document();
                    }
                });
            });
        });
}

fn header(app: &mut App, ui: &mut egui::Ui, doc: &scannio_scan::project::Document, di: usize, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.set_min_height(36.0);
        let editing = app.renaming.as_ref().is_some_and(|r| r.0 == doc.id);
        if editing {
            let (_, name, untouched) = app.renaming.as_mut().unwrap();
            let resp = ui.add(egui::TextEdit::singleline(name).font(FontId::proportional(18.0)).desired_width(360.0));
            if resp.changed() {
                *untouched = false;
            }
            if !resp.has_focus() && !resp.lost_focus() {
                resp.request_focus();
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                actions.push(Action::CommitRename);
            }
            if primary(ui, "Salva").clicked() {
                actions.push(Action::CommitRename);
            }
            if app.ocr_running.iter().any(|id| doc.pages.first().is_some_and(|p| p.id == *id)) {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                spinner(ui.painter(), rect.center(), 7.0, ui.input(|i| i.time));
                ui.label(RichText::new("leggo il titolo…").small().color(MUTED));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
            }
        } else {
            let resp = ui.add(egui::Label::new(RichText::new(&doc.name).size(18.0).strong()).sense(egui::Sense::click()));
            if resp.on_hover_text("Clic per rinominare").clicked() {
                actions.push(Action::Rename(doc.id));
            }
            let n = doc.pages.len();
            ui.label(RichText::new(format!("{n} {}", if n == 1 { "pagina" } else { "pagine" })).color(MUTED));
            if doc.id == app.scan_doc {
                ui.label(RichText::new("scatti qui").small().color(ACCENT));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.menu_button(RichText::new("…").size(16.0), |ui| {
                if ui.button("Rinomina").clicked() {
                    actions.push(Action::Rename(doc.id));
                    ui.close_menu();
                }
                if di > 0 && ui.button("Unisci al documento precedente").clicked() {
                    actions.push(Action::MergePrev(doc.id));
                    ui.close_menu();
                }
                if ui.button(RichText::new("Elimina documento").color(ERR)).clicked() {
                    actions.push(Action::DeleteDoc(doc.id));
                    ui.close_menu();
                }
            });
            if !doc.pages.is_empty() && button(ui, "Esporta").clicked() {
                actions.push(Action::Export(doc.id));
            }
            if doc.id != app.scan_doc && button(ui, "Scatta qui").on_hover_text("I prossimi scatti vanno in questo documento").clicked() {
                actions.push(Action::ScanHere(doc.id));
            }
        });
    });
    ui.add_space(S1);
}

fn grid(app: &mut App, ui: &mut egui::Ui, doc: &scannio_scan::project::Document, actions: &mut Vec<Action>) {
    let dragging = egui::DragAndDrop::has_payload_of_type::<DragPages>(ui.ctx());
    let time = ui.input(|i| i.time);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(S4, S4);
        for (i, p) in doc.pages.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(CW, IH + 28.0), egui::Sense::click_and_drag());
            let selected = app.selected.contains(&p.id);
            let img_rect = Rect::from_min_size(rect.min, Vec2::new(CW, IH));
            let painter = ui.painter();
            painter.rect_filled(img_rect, 8.0, if resp.hovered() && !dragging { CARD_HI } else { CARD });
            if let Some(t) = app.texture(&p.rendered, THUMB) {
                painter.image(t.id(), fit(img_rect.shrink(8.0), t.size_vec2()), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            } else {
                spinner(painter, img_rect.center(), 9.0, time);
            }
            if app.busy.contains(&p.id) {
                painter.rect_filled(img_rect, 8.0, Color32::from_black_alpha(110));
                spinner(painter, img_rect.center(), 12.0, time);
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
            }
            if selected {
                painter.rect_stroke(img_rect, 8.0, Stroke::new(2.5_f32, ACCENT));
                let c = img_rect.right_top() + Vec2::new(-14.0, 14.0);
                painter.circle_filled(c, 10.0, ACCENT);
                painter.text(c, Align2::CENTER_CENTER, "✓", FontId::proportional(12.0), ON_ACCENT);
            }
            let tag = match (p.side, p.book_page) {
                (Side::Front, _) => "fronte",
                (Side::Back, _) => "retro",
                (_, 1) => "sinistra",
                (_, 2) => "destra",
                _ => "",
            };
            painter.text(Pos2::new(rect.left() + 4.0, rect.bottom() - 12.0), Align2::LEFT_CENTER, format!("{}", i + 1), FontId::proportional(13.0), TEXT);
            painter.text(Pos2::new(rect.right() - 4.0, rect.bottom() - 12.0), Align2::RIGHT_CENTER, tag, FontId::proportional(12.0), MUTED);
            if app.ctl().retake == Some(p.id) {
                painter.text(img_rect.center_bottom() + Vec2::new(0.0, -14.0), Align2::CENTER_CENTER, "da riscattare", FontId::proportional(12.0), WARN);
            }

            // Trascina: la selezione intera se la pagina ne fa parte.
            if resp.drag_started() {
                let ids = if selected { app.selection() } else { vec![p.id] };
                resp.dnd_set_drag_payload(DragPages(ids));
            }
            if let Some(payload) = resp.dnd_hover_payload::<DragPages>() {
                if !payload.0.contains(&p.id) {
                    let after = ui.ctx().pointer_interact_pos().is_some_and(|pos| pos.x > img_rect.center().x);
                    let x = if after { rect.right() + S4 / 2.0 } else { rect.left() - S4 / 2.0 };
                    ui.painter().line_segment([Pos2::new(x, img_rect.top()), Pos2::new(x, img_rect.bottom())], Stroke::new(3.0_f32, ACCENT));
                }
            }
            if let Some(payload) = resp.dnd_release_payload::<DragPages>() {
                if !payload.0.contains(&p.id) {
                    let after = ui.ctx().pointer_interact_pos().is_some_and(|pos| pos.x > img_rect.center().x);
                    actions.push(Action::Move { ids: payload.0.clone(), doc: doc.id, index: i + after as usize });
                }
            }
            if resp.double_clicked() {
                actions.push(Action::Open(p.id));
            } else if resp.clicked() {
                let m = ui.input(|i| i.modifiers);
                actions.push(Action::Click { id: p.id, ctrl: m.command, shift: m.shift });
            }
            let ids_for_menu = if selected { app.selection() } else { vec![p.id] };
            resp.context_menu(|ui| {
                if ui.button("Modifica").clicked() {
                    actions.push(Action::Open(p.id));
                    ui.close_menu();
                }
                if ui.button("Ruota a destra").clicked() {
                    actions.push(Action::Rotate(ids_for_menu.clone(), 1));
                    ui.close_menu();
                }
                if ui.button("Ruota a sinistra").clicked() {
                    actions.push(Action::Rotate(ids_for_menu.clone(), 3));
                    ui.close_menu();
                }
                if ui.button("Riscatta").clicked() {
                    actions.push(Action::Retake(p.id));
                    ui.close_menu();
                }
                if i > 0 && ui.button("Nuovo documento da qui").clicked() {
                    actions.push(Action::Split { doc: doc.id, at: i });
                    ui.close_menu();
                }
                if ui.button("Sposta in un nuovo documento").clicked() {
                    actions.push(Action::ToNewDoc(ids_for_menu.clone()));
                    ui.close_menu();
                }
                if ui.button(RichText::new("Elimina").color(ERR)).clicked() {
                    actions.push(Action::Delete(ids_for_menu.clone()));
                    ui.close_menu();
                }
            });
        }
        // Coda del documento: rilascio in fondo (anche per documenti vuoti).
        if dragging || doc.pages.is_empty() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(CW, IH), egui::Sense::hover());
            let hot = resp.dnd_hover_payload::<DragPages>().is_some();
            let c = if hot { ACCENT } else { LINE };
            let pts = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
            ui.painter().add(egui::Shape::dashed_line(&pts, Stroke::new(1.5_f32, c), 8.0, 5.0));
            let text = if doc.pages.is_empty() { "Documento vuoto\ntrascina qui le pagine" } else { "Trascina qui\nper metterle in fondo" };
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(12.0), if hot { ACCENT } else { MUTED });
            if let Some(payload) = resp.dnd_release_payload::<DragPages>() {
                actions.push(Action::Move { ids: payload.0.clone(), doc: doc.id, index: doc.pages.len() });
            }
        }
    });
}

fn apply(app: &mut App, actions: Vec<Action>) {
    for a in actions {
        match a {
            Action::Move { ids, doc, index } => {
                app.checkpoint();
                app.project.move_pages(&ids, doc, index);
            }
            Action::Split { doc, at } => {
                app.checkpoint();
                app.project.split(doc, at);
            }
            Action::MergePrev(doc) => {
                if let Some(i) = app.project.documents.iter().position(|d| d.id == doc).filter(|i| *i > 0) {
                    app.checkpoint();
                    let prev = app.project.documents[i - 1].id;
                    app.project.merge(prev, doc);
                    if app.scan_doc == doc {
                        app.set_scan_doc(prev);
                    }
                }
            }
            Action::DeleteDoc(doc) => {
                app.checkpoint();
                let ids: Vec<u64> = app.project.doc(doc).map(|d| d.pages.iter().map(|p| p.id).collect()).unwrap_or_default();
                app.project.take_pages(&ids);
                app.project.documents.retain(|d| d.id != doc);
                if app.project.documents.is_empty() {
                    app.project.new_document("");
                }
                if app.project.doc(app.scan_doc).is_none() {
                    let last = app.project.documents.last().unwrap().id;
                    app.set_scan_doc(last);
                }
                app.toast(format!("Documento eliminato · {}+Z per annullare", crate::CMD), MUTED);
            }
            Action::ScanHere(doc) => {
                app.set_scan_doc(doc);
                app.view = View::Scan;
            }
            Action::Rename(doc) => {
                let current = app.project.doc(doc).map(|d| d.name.clone()).unwrap_or_default();
                let suggested = app.project.suggest_name(doc);
                if suggested.is_none() {
                    app.ocr_for_name(doc);
                }
                app.renaming = Some((doc, suggested.unwrap_or(current), true));
            }
            Action::CommitRename => {
                if let Some((doc, name, _)) = app.renaming.take() {
                    let name = name.trim().to_string();
                    if !name.is_empty() && app.project.doc(doc).is_some_and(|d| d.name != name) {
                        app.checkpoint();
                        app.project.doc_mut(doc).unwrap().name = name;
                    }
                }
            }
            Action::Export(doc) => {
                app.open_export();
                if let Some(d) = &mut app.export {
                    d.docs = [doc].into();
                }
            }
            Action::Click { id, ctrl, shift } => {
                if shift {
                    if let Some(anchor) = app.anchor {
                        let order: Vec<u64> = app.project.documents.iter().flat_map(|d| &d.pages).map(|p| p.id).collect();
                        let (a, b) = (order.iter().position(|x| *x == anchor), order.iter().position(|x| *x == id));
                        if let (Some(a), Some(b)) = (a, b) {
                            app.selected.extend(&order[a.min(b)..=a.max(b)]);
                        }
                    }
                } else if ctrl {
                    if !app.selected.remove(&id) {
                        app.selected.insert(id);
                    }
                    app.anchor = Some(id);
                } else {
                    app.selected = [id].into();
                    app.anchor = Some(id);
                }
            }
            Action::Open(id) => app.open_editor(id),
            Action::Rotate(ids, q) => app.rotate(&ids, q),
            Action::Delete(ids) => app.delete(&ids),
            Action::Retake(id) => app.retake(id),
            Action::ToNewDoc(ids) => {
                app.checkpoint();
                let at = ids.first().and_then(|id| app.project.locate(*id)).map(|(d, _)| app.project.documents.iter().position(|x| x.id == d).unwrap_or(0) + 1);
                let doc = app.project.new_document("");
                // Il nuovo documento compare subito dopo quello d'origine.
                if let Some(at) = at {
                    let d = app.project.documents.pop().unwrap();
                    app.project.documents.insert(at.min(app.project.documents.len()), d);
                }
                app.project.move_pages(&ids, doc, 0);
                app.toast("Nuovo documento creato", OK);
            }
        }
    }
}
