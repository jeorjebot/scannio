"""OCR parallelo con avanzamento e barra nella finestra di esportazione."""
import pathlib

root = pathlib.Path(__file__).resolve().parent.parent / "crates"


def patch(path, pairs):
    p = root / path
    t = p.read_text(encoding="utf-8")
    for old, new in pairs:
        assert old in t, (path, old[:70])
        t = t.replace(old, new, 1)
    p.write_text(t, encoding="utf-8")


patch("scannio-ocr/src/lib.rs", [
    ('''    /// Percorso esplicito dell'eseguibile.
    pub executable: Option<PathBuf>,
}
''', '''    /// Percorso esplicito dell'eseguibile.
    pub executable: Option<PathBuf>,
    /// Un solo thread per processo: più Tesseract in parallelo rendono molto
    /// di più di un Tesseract con i thread interni.
    pub single_thread: bool,
}
'''),
    ('''            executable: None,
        }
    }
}
''', '''            executable: None,
            single_thread: false,
        }
    }
}
'''),
    ('''    let out = Command::new(&exe)
        .arg(&png)
        .arg("stdout")
        .arg("-l")
        .arg(&langs)
        .arg("--psm")
        .arg(config.psm.to_string())
        .arg("tsv")
        .output()
        .context("esecuzione tesseract")?;
''', '''    let mut cmd = Command::new(&exe);
    cmd.arg(&png)
        .arg("stdout")
        .arg("-l")
        .arg(&langs)
        .arg("--psm")
        .arg(config.psm.to_string())
        .arg("tsv");
    if config.single_thread {
        cmd.env("OMP_THREAD_LIMIT", "1");
    }
    let out = cmd.output().context("esecuzione tesseract")?;
'''),
    ('''fn resolve_language(exe: &Path, requested: &str) -> String {
''', '''/// Lingua da usare, chiesta a Tesseract una volta sola per processo: il
/// comando `--list-langs` costa quanto avviare un altro Tesseract per pagina.
fn resolve_language(exe: &Path, requested: &str) -> String {
    static CACHE: Mutex<BTreeMap<(PathBuf, String), String>> = Mutex::new(BTreeMap::new());
    let key = (exe.to_path_buf(), requested.to_string());
    if let Some(v) = CACHE.lock().unwrap().get(&key) {
        return v.clone();
    }
    let v = pick_language(exe, requested);
    CACHE.lock().unwrap().insert(key, v.clone());
    v
}

fn pick_language(exe: &Path, requested: &str) -> String {
'''),
    ('''use std::path::{Path, PathBuf};
use std::process::Command;
''', '''use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
'''),
])

patch("scannio-scan/src/project.rs", [
    ('''        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
''', '''        // Compatto: col testo OCR il progetto arriva a decine di MB.
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
'''),
    ('''    /// OCR delle pagine che non ne hanno ancora uno (salvato nel progetto).
    pub fn ensure_ocr(&mut self, doc: u64, config: &OcrConfig) -> Result<()> {
        if !scannio_ocr::is_available(config) {
            bail!("Tesseract non trovato");
        }
        let todo: Vec<(u64, PathBuf)> = self
            .doc(doc)
            .map(|d| d.pages.iter().filter(|p| p.words.is_empty()).map(|p| (p.id, self.path(&p.rendered))).collect())
            .unwrap_or_default();
        for (id, path) in todo {
            let img = load_jpeg(&path)?;
            let (words, text) = ocr_words(&img, config)?;
            let p = self.page_mut(id).unwrap();
            p.words = words;
            p.text = text;
        }
        Ok(())
    }
''', '''    /// Pagine di `doc` ancora senza testo.
    pub fn ocr_pending(&self, doc: u64) -> usize {
        self.doc(doc).map(|d| d.pages.iter().filter(|p| p.words.is_empty()).count()).unwrap_or(0)
    }

    /// OCR in parallelo delle pagine che non ne hanno ancora uno.
    ///
    /// `on_page` viene chiamata a ogni pagina conclusa (`words` vuoto se è
    /// fallita o bianca); se restituisce `false` non ne parte nessun'altra.
    /// Una pagina che fallisce non ferma le altre: restituisce quante sono.
    pub fn ensure_ocr(
        &mut self,
        doc: u64,
        config: &OcrConfig,
        on_page: &mut dyn FnMut(&Page) -> bool,
    ) -> Result<usize> {
        if !scannio_ocr::is_available(config) {
            bail!("Tesseract non trovato");
        }
        let todo: Vec<(u64, PathBuf)> = self
            .doc(doc)
            .map(|d| d.pages.iter().filter(|p| p.words.is_empty()).map(|p| (p.id, self.path(&p.rendered))).collect())
            .unwrap_or_default();
        let workers = ocr_workers().min(todo.len());
        let config = OcrConfig { single_thread: workers > 1, ..config.clone() };
        let next = AtomicUsize::new(0);
        let (tx, rx) = std::sync::mpsc::channel();
        let mut failed = 0;
        std::thread::scope(|s| {
            for _ in 0..workers {
                let (tx, next, todo, config) = (tx.clone(), &next, &todo, &config);
                s.spawn(move || {
                    while let Some((id, path)) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let r = load_jpeg(path).and_then(|img| ocr_words(&img, config));
                        if tx.send((*id, r)).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(tx);
            for (id, r) in rx {
                match r {
                    Ok((words, text)) => {
                        let p = self.page_mut(id).unwrap();
                        p.words = words;
                        p.text = text;
                    }
                    Err(e) => {
                        log::warn!("OCR della pagina {id}: {e:#}");
                        failed += 1;
                    }
                }
                if !on_page(self.page(id).unwrap()) {
                    next.store(todo.len(), Ordering::Relaxed);
                }
            }
        });
        Ok(failed)
    }
'''),
    ('''                if let Err(e) = self.ensure_ocr(doc, cfg) {
                    log::warn!("OCR non eseguito: {e:#}");
                }
''', '''                match self.ensure_ocr(doc, cfg, &mut |_| true) {
                    Ok(0) => {}
                    Ok(n) => log::warn!("OCR non riuscito su {n} pagine"),
                    Err(e) => log::warn!("OCR non eseguito: {e:#}"),
                }
'''),
    ('''/// OCR su una copia a 2400 px, coordinate riportate alla pagina intera.
''', '''/// Tesseract simultanei: metà dei thread logici, al massimo 8.
// ponytail: limite fisso pensato per i7-12700T (qualche centinaio di MB a
// processo); da rivedere solo su macchine con molti più core.
fn ocr_workers() -> usize {
    (std::thread::available_parallelism().map_or(2, |n| n.get()) / 2).clamp(1, 8)
}

/// OCR su una copia a 2400 px, coordinate riportate alla pagina intera.
'''),
    ('''use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
''', '''use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{bail, Context, Result};
'''),
])

patch("scannio-gui/src/workers.rs", [
    ('''    Exported { results: Vec<Result<PathBuf, String>>, ocr: Vec<(u64, Vec<Word>, String)> },
''', '''    /// Una pagina è uscita dall'OCR dell'esportazione: `page` è
    /// (id, immagine riconosciuta, parole, testo), se c'è del testo.
    ExportOcr { done: usize, total: usize, page: Option<(u64, String, Vec<Word>, String)> },
    /// OCR finito: si scrive il documento `.0` di `.1`.
    ExportWriting(usize, usize),
    Exported { results: Vec<Result<PathBuf, String>>, failed: usize },
'''),
])

patch("scannio-gui/src/main.rs", [
    ('''    running: bool,
    results: Vec<Result<PathBuf, String>>,
}
''', '''    running: bool,
    results: Vec<Result<PathBuf, String>>,
    cancel: Arc<AtomicBool>,
    started: Instant,
    ocr_done: usize,
    ocr_total: usize,
    /// Documento in scrittura e totale, finito l'OCR.
    writing: Option<(usize, usize)>,
}

/// Tempo rimanente stimato dal ritmo tenuto finora.
fn eta_label(elapsed: Duration, done: usize, total: usize) -> String {
    if done < 3 || done >= total {
        return "stima del tempo…".to_string();
    }
    let secs = elapsed.as_secs_f32() / done as f32 * (total - done) as f32;
    if secs < 60.0 {
        "meno di un minuto".to_string()
    } else {
        format!("circa {} min", (secs / 60.0).ceil() as u32)
    }
}
'''),
    ('''running: false, results: Vec::new() });
''', '''running: false, results: Vec::new(), cancel: Arc::default(), started: Instant::now(), ocr_done: 0, ocr_total: 0, writing: None });
'''),
    ('''        dlg.running = true;
        dlg.results.clear();
        let mut project = self.project.clone();
        let (docs, format, ocr, folder) = (dlg.docs.iter().copied().collect::<Vec<_>>(), dlg.format, dlg.ocr, PathBuf::from(&dlg.folder));
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let cfg = scannio_ocr::OcrConfig::default();
            let results = docs
                .iter()
                .map(|&d| project.export(d, format, &folder, ocr.then_some(&cfg)).map_err(|e| format!("{e:#}")))
                .collect();
            let ocr = project
                .documents
                .iter()
                .flat_map(|d| &d.pages)
                .filter(|p| !p.words.is_empty())
                .map(|p| (p.id, p.words.clone(), p.text.clone()))
                .collect();
            let _ = tx.send(Msg::Exported { results, ocr });
            ctx.request_repaint();
        });
''', '''        let mut project = self.project.clone();
        let (docs, format, folder) = (dlg.docs.iter().copied().collect::<Vec<_>>(), dlg.format, PathBuf::from(&dlg.folder));
        let run_ocr = dlg.ocr && format == ExportFormat::Pdf;
        let total: usize = if run_ocr { docs.iter().map(|&d| project.ocr_pending(d)).sum() } else { 0 };
        let cancel = Arc::new(AtomicBool::new(false));
        dlg.running = true;
        dlg.results.clear();
        dlg.cancel = cancel.clone();
        dlg.started = Instant::now();
        dlg.ocr_done = 0;
        dlg.ocr_total = total;
        dlg.writing = None;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let cfg = scannio_ocr::OcrConfig::default();
            let (mut done, mut failed) = (0usize, 0usize);
            for &d in docs.iter().filter(|_| run_ocr) {
                let r = project.ensure_ocr(d, &cfg, &mut |p| {
                    done += 1;
                    let page = (!p.words.is_empty()).then(|| (p.id, p.rendered.clone(), p.words.clone(), p.text.clone()));
                    let _ = tx.send(Msg::ExportOcr { done, total, page });
                    ctx.request_repaint();
                    !cancel.load(Ordering::Relaxed)
                });
                match r {
                    Ok(n) => failed += n,
                    Err(e) => {
                        log::warn!("OCR non eseguito: {e:#}");
                        failed += project.ocr_pending(d);
                    }
                }
            }
            let results = if cancel.load(Ordering::Relaxed) {
                vec![Err("Esportazione interrotta: il testo già riconosciuto resta salvato.".to_string())]
            } else {
                docs.iter()
                    .enumerate()
                    .map(|(i, &d)| {
                        let _ = tx.send(Msg::ExportWriting(i + 1, docs.len()));
                        ctx.request_repaint();
                        project.export(d, format, &folder, None).map_err(|e| format!("{e:#}"))
                    })
                    .collect()
            };
            let _ = tx.send(Msg::Exported { results, failed });
            ctx.request_repaint();
        });
'''),
    ('''                Msg::Exported { results, ocr } => {
                    for (id, words, text) in ocr {
                        if let Some(p) = self.project.page_mut(id) {
                            if p.words.is_empty() {
                                p.words = words;
                                p.text = text;
                                self.dirty = true;
                            }
                        }
                    }
                    let ok = results.iter().filter(|r| r.is_ok()).count();
                    if let Some(d) = &mut self.export {
                        d.running = false;
                        d.results = results;
                    }
                    self.toast(format!("Esportati {ok} documenti"), OK);
                }
''', '''                Msg::ExportOcr { done, total, page } => {
                    if let Some((id, rendered, words, text)) = page {
                        // Scartato se nel frattempo la pagina è stata rifatta.
                        if let Some(p) = self.project.page_mut(id).filter(|p| p.words.is_empty() && p.rendered == rendered) {
                            p.words = words;
                            p.text = text;
                        }
                    }
                    // Salvataggio a blocchi: il progetto col testo è grande.
                    if done % 20 == 0 || done == total {
                        self.dirty = true;
                    }
                    if let Some(d) = &mut self.export {
                        d.ocr_done = done;
                    }
                }
                Msg::ExportWriting(doc, docs) => {
                    if let Some(d) = &mut self.export {
                        d.writing = Some((doc, docs));
                    }
                }
                Msg::Exported { results, failed } => {
                    self.dirty = true;
                    let ok = results.iter().filter(|r| r.is_ok()).count();
                    if let Some(d) = &mut self.export {
                        d.running = false;
                        d.results = results;
                    }
                    if failed > 0 {
                        self.toast(format!("Esportati {ok} documenti, OCR non riuscito su {failed} pagine"), WARN);
                    } else if ok > 0 {
                        self.toast(format!("Esportati {ok} documenti"), OK);
                    }
                }
'''),
    ('''                ui.add_space(S4);
                ui.horizontal(|ui| {
                    if dlg.running {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                        spinner(ui.painter(), rect.center(), 8.0, ui.input(|i| i.time));
                        ui.label(RichText::new(if dlg.ocr { "Esportazione e OCR…" } else { "Esportazione…" }).color(MUTED));
                        ui.ctx().request_repaint_after(Duration::from_millis(33));
                    } else if !dlg.results.is_empty() && button(ui, "Apri cartella").clicked() {
''', '''                let stopping = dlg.cancel.load(Ordering::Relaxed);
                if dlg.running && dlg.ocr_total > 0 && dlg.writing.is_none() {
                    ui.add_space(S3);
                    ui.add(egui::ProgressBar::new(dlg.ocr_done as f32 / dlg.ocr_total as f32).desired_width(f32::INFINITY).fill(ACCENT));
                    ui.add_space(S1);
                    let eta = eta_label(dlg.started.elapsed(), dlg.ocr_done, dlg.ocr_total);
                    ui.label(RichText::new(format!("OCR: {} di {} pagine  ·  {eta}", dlg.ocr_done, dlg.ocr_total)).color(MUTED));
                }
                ui.add_space(S4);
                ui.horizontal(|ui| {
                    if dlg.running {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                        spinner(ui.painter(), rect.center(), 8.0, ui.input(|i| i.time));
                        let label = match dlg.writing {
                            _ if stopping => "Interruzione: finisco le pagine in corso…".to_string(),
                            Some((d, n)) if n > 1 => format!("Scrittura del documento {d} di {n}…"),
                            Some(_) => "Scrittura del file…".to_string(),
                            None if dlg.ocr_total > 0 => "Riconoscimento del testo…".to_string(),
                            None => "Esportazione…".to_string(),
                        };
                        ui.label(RichText::new(label).color(MUTED));
                        ui.ctx().request_repaint_after(Duration::from_millis(33));
                    } else if !dlg.results.is_empty() && button(ui, "Apri cartella").clicked() {
'''),
    ('''                        if button(ui, if dlg.results.is_empty() { "Annulla" } else { "Chiudi" }).clicked() {
                            close = true;
                        }
''', '''                        let label = if dlg.running { "Interrompi" } else if dlg.results.is_empty() { "Annulla" } else { "Chiudi" };
                        if ui.add_enabled(!stopping || !dlg.running, egui::Button::new(label)).clicked() {
                            close = true;
                        }
'''),
    ('''        if close || !open {
            self.export = None;
        }
    }

    fn toast_ui''', '''        if close || !open {
            // Durante il lavoro la finestra resta: si chiede solo di fermarsi.
            match &self.export {
                Some(d) if d.running => d.cancel.store(true, Ordering::Relaxed),
                _ => self.export = None,
            }
        }
    }

    fn toast_ui'''),
    ('''use std::sync::atomic::Ordering;
''', '''use std::sync::atomic::{AtomicBool, Ordering};
'''),
])
print("ok")
