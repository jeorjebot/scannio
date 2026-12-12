//! Progetto su disco: documenti, pagine, originali e modifiche.
//!
//! ```text
//! <dir>/project.json      modello (serde_json)
//! <dir>/raw/NNNNN.jpg     fotogramma intero, JPEG q95 (uno per scatto,
//!                         condiviso dalle due pagine di uno spread)
//! <dir>/pages/NNNNN.jpg   pagina elaborata corrente
//! ```
//!
//! Ogni pagina si può rielaborare dall'originale con un quadrilatero, un
//! orientamento, un effetto e un tono diversi: nulla va perso.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{bail, Context, Result};
use scannio_core::geom::{Quad, P};
use scannio_core::image::{downscale_to, resize_rgb_bilinear, rotate90_rgb, Gray, Rgb};
use scannio_core::types::{Effect, ProcessParams, Tone};
use scannio_export::{write_pdf_jpeg, JpegPage, PdfOptions, TextWord};
use scannio_ocr::OcrConfig;
use serde::{Deserialize, Serialize};

use crate::ScannedPage;

/// Lato di una pagina nel flusso di acquisizione.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Sheet,
    Front,
    Back,
}

/// Modifiche dell'utente, applicate a ogni nuovo render.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PageEdit {
    pub effect: Effect,
    /// Quarti di giro in senso orario aggiunti dall'utente.
    pub rotate: u8,
    pub tone: Tone,
}

/// Parola OCR in pixel della pagina elaborata.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub id: u64,
    /// Fotogramma originale, relativo alla cartella del progetto.
    pub original: String,
    /// Foglio (o spread) nell'originale; `None` = rilevamento automatico.
    pub quad: Option<Quad>,
    /// Orientamento stimato allo scatto (quarti in senso orario).
    pub orient: u8,
    pub edit: PageEdit,
    pub side: Side,
    /// Pagina elaborata, relativa alla cartella del progetto.
    pub rendered: String,
    pub size: (usize, usize),
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub words: Vec<Word>,
    /// 0 = foglio, 1 = sinistra, 2 = destra di uno spread.
    pub book_page: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub id: u64,
    pub name: String,
    pub pages: Vec<Page>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    #[serde(skip)]
    pub dir: PathBuf,
    pub dpi: f32,
    next_id: u64,
    pub documents: Vec<Document>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Pdf,
    Jpeg,
    Tiff,
}

impl Project {
    pub fn create(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir.join("raw"))?;
        std::fs::create_dir_all(dir.join("pages"))?;
        let p = Self { dir: dir.to_path_buf(), dpi: 300.0, next_id: 1, documents: Vec::new() };
        p.save()?;
        Ok(p)
    }

    /// Apre il progetto in `dir`, o ne crea uno vuoto.
    pub fn open_or_create(dir: &Path) -> Result<Self> {
        let file = dir.join("project.json");
        if !file.is_file() {
            return Self::create(dir);
        }
        let data = std::fs::read(&file).with_context(|| format!("lettura {}", file.display()))?;
        let mut p: Project = serde_json::from_slice(&data).context("project.json non valido")?;
        p.dir = dir.to_path_buf();
        std::fs::create_dir_all(dir.join("raw"))?;
        std::fs::create_dir_all(dir.join("pages"))?;
        Ok(p)
    }

    /// Scrittura atomica: file temporaneo poi rinomina.
    pub fn save(&self) -> Result<()> {
        let tmp = self.dir.join("project.json.tmp");
        // Compatto: col testo OCR il progetto arriva a decine di MB.
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(&tmp, self.dir.join("project.json"))?;
        Ok(())
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.dir.join(rel)
    }

    fn take_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    // -- documenti ----------------------------------------------------------

    pub fn new_document(&mut self, name: &str) -> u64 {
        let id = self.take_id();
        let name = if name.trim().is_empty() {
            format!("Documento {}", self.documents.len() + 1)
        } else {
            name.to_string()
        };
        self.documents.push(Document { id, name, pages: Vec::new() });
        id
    }

    pub fn doc(&self, id: u64) -> Option<&Document> {
        self.documents.iter().find(|d| d.id == id)
    }

    pub fn doc_mut(&mut self, id: u64) -> Option<&mut Document> {
        self.documents.iter_mut().find(|d| d.id == id)
    }

    /// (documento, indice) della pagina.
    pub fn locate(&self, page: u64) -> Option<(u64, usize)> {
        self.documents
            .iter()
            .find_map(|d| d.pages.iter().position(|p| p.id == page).map(|i| (d.id, i)))
    }

    pub fn page(&self, id: u64) -> Option<&Page> {
        self.documents.iter().flat_map(|d| &d.pages).find(|p| p.id == id)
    }

    pub fn page_mut(&mut self, id: u64) -> Option<&mut Page> {
        self.documents.iter_mut().flat_map(|d| &mut d.pages).find(|p| p.id == id)
    }

    /// Divide `doc` prima della pagina `at`: le pagine da `at` in poi vanno
    /// in un nuovo documento subito dopo. Restituisce il nuovo id.
    pub fn split(&mut self, doc: u64, at: usize) -> Option<u64> {
        let di = self.documents.iter().position(|d| d.id == doc)?;
        if at == 0 || at >= self.documents[di].pages.len() {
            return None;
        }
        let tail = self.documents[di].pages.split_off(at);
        let id = self.take_id();
        let name = format!("{} (2)", self.documents[di].name);
        self.documents.insert(di + 1, Document { id, name, pages: tail });
        Some(id)
    }

    /// Accoda le pagine di `from` a `into` ed elimina `from`.
    pub fn merge(&mut self, into: u64, from: u64) -> bool {
        if into == from {
            return false;
        }
        let Some(fi) = self.documents.iter().position(|d| d.id == from) else { return false };
        if self.doc(into).is_none() {
            return false;
        }
        let pages = self.documents.remove(fi).pages;
        self.doc_mut(into).unwrap().pages.extend(pages);
        true
    }

    /// Sposta le pagine (nell'ordine dato) in `doc` alla posizione `index`
    /// (calcolata prima della rimozione). I documenti rimasti vuoti restano.
    pub fn move_pages(&mut self, ids: &[u64], doc: u64, index: usize) {
        if self.doc(doc).is_none() {
            return;
        }
        let mut index = index;
        let mut moved = Vec::new();
        for &id in ids {
            if let Some((d, i)) = self.locate(id) {
                if d == doc && i < index {
                    index -= 1;
                }
                moved.push(self.doc_mut(d).unwrap().pages.remove(i));
            }
        }
        let pages = &mut self.doc_mut(doc).unwrap().pages;
        let index = index.min(pages.len());
        pages.splice(index..index, moved);
    }

    /// Toglie pagine dal modello lasciando i file (annullabile).
    pub fn take_pages(&mut self, ids: &[u64]) -> Vec<Page> {
        let mut removed = Vec::new();
        for &id in ids {
            if let Some((d, i)) = self.locate(id) {
                removed.push(self.doc_mut(d).unwrap().pages.remove(i));
            }
        }
        removed
    }

    /// Elimina pagine e i loro file (l'originale solo se nessun'altra pagina
    /// lo usa, come nello spread di un libro).
    pub fn delete_pages(&mut self, ids: &[u64]) -> Vec<Page> {
        let removed = self.take_pages(ids);
        for p in &removed {
            let _ = std::fs::remove_file(self.path(&p.rendered));
            let shared = self.documents.iter().flat_map(|d| &d.pages).any(|q| q.original == p.original);
            if !shared {
                let _ = std::fs::remove_file(self.path(&p.original));
            }
        }
        removed
    }

    pub fn delete_document(&mut self, doc: u64) {
        let ids: Vec<u64> = self.doc(doc).map(|d| d.pages.iter().map(|p| p.id).collect()).unwrap_or_default();
        self.delete_pages(&ids);
        self.documents.retain(|d| d.id != doc);
    }

    // -- acquisizione -------------------------------------------------------

    /// Salva il fotogramma originale (JPEG q95) e restituisce il percorso
    /// relativo. Non tocca il modello: si può chiamare da un altro thread.
    pub fn store_original(dir: &Path, frame: &Rgb) -> Result<String> {
        let jpeg = scannio_export::encode_jpeg(frame, 95)?;
        write_unique(dir, "raw", &jpeg)
    }

    /// Salva lo scatto così come arriva dalla camera (JPEG già codificato,
    /// nessuna ricompressione) e lo segna "da elaborare" con `note`: se il
    /// programma si chiude prima che la pagina entri nel progetto, al
    /// riavvio [`Project::pending_shots`] lo ritrova.
    pub fn store_pending(dir: &Path, jpeg: &[u8], note: &str) -> Result<String> {
        let rel = write_unique(dir, "raw", jpeg)?;
        std::fs::write(dir.join(format!("{rel}.job")), note)?;
        Ok(rel)
    }

    /// Lo scatto `rel` è stato scartato (duplicato, errore): via il file e
    /// la nota.
    pub fn drop_pending(dir: &Path, rel: &str) {
        let _ = std::fs::remove_file(dir.join(rel));
        let _ = std::fs::remove_file(dir.join(format!("{rel}.job")));
    }

    /// Scatti salvati ma mai entrati nel progetto (crash o chiusura durante
    /// l'elaborazione): `(originale, nota)`, dal più vecchio.
    pub fn pending_shots(&self) -> Vec<(String, String)> {
        let used = self.used_files();
        let mut out: Vec<(String, String)> = std::fs::read_dir(self.dir.join("raw"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                let rel = format!("raw/{}", name.strip_suffix(".job")?);
                let note = std::fs::read_to_string(e.path()).ok()?;
                (!used.contains(&rel) && self.dir.join(&rel).is_file()).then_some((rel, note))
            })
            .collect();
        out.sort();
        out
    }

    fn used_files(&self) -> std::collections::HashSet<String> {
        self.documents
            .iter()
            .flat_map(|d| &d.pages)
            .flat_map(|p| [p.original.clone(), p.rendered.clone()])
            .collect()
    }

    /// Scrive una pagina elaborata (JPEG già codificato) con nome univoco.
    pub fn write_page_jpeg(dir: &Path, jpeg: &[u8]) -> Result<String> {
        write_unique(dir, "pages", jpeg)
    }

    /// Aggiunge le pagine elaborate di uno scatto (già salvato con
    /// [`store_original`]) in `doc` alla posizione `index` (`None` = in coda).
    pub fn add_scanned(
        &mut self,
        doc: u64,
        index: Option<usize>,
        original: &str,
        scanned: &[ScannedPage],
        side: Side,
        effect: Effect,
    ) -> Result<Vec<u64>> {
        if self.doc(doc).is_none() {
            bail!("documento {doc} inesistente");
        }
        let mut pages = Vec::new();
        for s in scanned {
            let id = self.take_id();
            let rendered = Self::write_page_jpeg(&self.dir, &s.jpeg)?;
            pages.push(Page {
                id,
                original: original.to_string(),
                quad: s.analysis.quad,
                orient: s.analysis.rotate_quarters,
                edit: PageEdit { effect, ..Default::default() },
                side,
                rendered,
                size: (s.image.w, s.image.h),
                text: s.text.clone(),
                words: Vec::new(),
                book_page: s.analysis.book_page,
            });
        }
        let ids = pages.iter().map(|p| p.id).collect();
        let list = &mut self.doc_mut(doc).unwrap().pages;
        let at = index.unwrap_or(list.len()).min(list.len());
        list.splice(at..at, pages);
        Ok(ids)
    }

    // -- render -------------------------------------------------------------

    pub fn load_original(&self, page: &Page) -> Result<Rgb> {
        load_jpeg(&self.path(&page.original))
    }

    /// Salva un nuovo render a piena risoluzione della pagina. Il file cambia
    /// nome a ogni render: chi ha in cache la miniatura vede la differenza.
    pub fn commit_render(&mut self, id: u64, image: &Rgb) -> Result<()> {
        let jpeg = scannio_export::encode_jpeg(image, 92)?;
        let rel = Self::write_page_jpeg(&self.dir, &jpeg)?;
        self.set_rendered(id, rel, (image.w, image.h))
    }

    /// Sostituisce il render corrente con un file già scritto in `pages/`.
    /// Il vecchio file resta su disco (serve all'annulla): lo rimuove
    /// [`collect_garbage`](Self::collect_garbage).
    pub fn set_rendered(&mut self, id: u64, rel: String, size: (usize, usize)) -> Result<()> {
        let Some(page) = self.page_mut(id) else {
            let _ = std::fs::remove_file(self.dir.join(&rel));
            bail!("pagina {id} inesistente");
        };
        page.rendered = rel;
        page.size = size;
        // Testo e parole si riferivano al render precedente.
        page.words.clear();
        page.text.clear();
        Ok(())
    }

    /// Elimina da `raw/` e `pages/` i file che nessuna pagina usa più.
    /// Gli scatti ancora da elaborare (con la nota `.job`) restano; la nota
    /// sparisce quando la pagina è nel progetto.
    pub fn collect_garbage(&self) -> usize {
        let used = self.used_files();
        let mut n = 0;
        for sub in ["raw", "pages"] {
            for e in std::fs::read_dir(self.dir.join(sub)).into_iter().flatten().flatten() {
                let rel = format!("{sub}/{}", e.file_name().to_string_lossy());
                if let Some(shot) = rel.strip_suffix(".job") {
                    if used.contains(shot) || !self.dir.join(shot).is_file() {
                        let _ = std::fs::remove_file(e.path());
                    }
                    continue;
                }
                if self.dir.join(format!("{rel}.job")).is_file() {
                    continue;
                }
                if !used.contains(&rel) && std::fs::remove_file(e.path()).is_ok() {
                    n += 1;
                }
            }
        }
        n
    }

    // -- nome ed esportazione ----------------------------------------------

    /// Pagine di `doc` ancora senza testo.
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

    /// Nome suggerito dall'OCR della prima pagina (dopo [`ensure_ocr`]).
    pub fn suggest_name(&self, doc: u64) -> Option<String> {
        let page = self.doc(doc)?.pages.first()?;
        name_from_words(&page.words, page.size.1 as f32)
    }

    /// Esporta un documento in `out_dir`; restituisce il percorso creato
    /// (file PDF/TIFF o cartella JPEG). Con `ocr` le pagine senza testo
    /// vengono riconosciute ora (il risultato resta nel progetto).
    pub fn export(&mut self, doc: u64, format: ExportFormat, out_dir: &Path, ocr: Option<&OcrConfig>) -> Result<PathBuf> {
        if let Some(cfg) = ocr {
            if format == ExportFormat::Pdf {
                match self.ensure_ocr(doc, cfg, &mut |_| true) {
                    Ok(0) => {}
                    Ok(n) => log::warn!("OCR non riuscito su {n} pagine"),
                    Err(e) => log::warn!("OCR non eseguito: {e:#}"),
                }
            }
        }
        let d = self.doc(doc).context("documento inesistente")?;
        if d.pages.is_empty() {
            bail!("il documento «{}» è vuoto", d.name);
        }
        std::fs::create_dir_all(out_dir)?;
        let name = sanitize_filename(&d.name);
        let dpi = self.dpi;
        let out = match format {
            ExportFormat::Pdf => {
                let mut pages = Vec::new();
                for p in &d.pages {
                    let s = 72.0 / dpi;
                    pages.push(JpegPage {
                        jpeg: std::fs::read(self.path(&p.rendered))?,
                        width: p.size.0,
                        height: p.size.1,
                        dpi,
                        text: p
                            .words
                            .iter()
                            .map(|w| TextWord { text: w.text.clone(), x: w.x * s, y: w.y * s, size: (w.h * s).clamp(4.0, 72.0) })
                            .collect(),
                    });
                }
                let path = writable_path(out_dir, &name, "pdf");
                write_pdf_jpeg(&path, &pages, &PdfOptions { title: d.name.clone(), ..Default::default() })?;
                path
            }
            ExportFormat::Jpeg => {
                let folder = out_dir.join(&name);
                std::fs::create_dir_all(&folder)?;
                for (i, p) in d.pages.iter().enumerate() {
                    std::fs::copy(self.path(&p.rendered), folder.join(format!("{:04}.jpg", i + 1)))?;
                }
                folder
            }
            ExportFormat::Tiff => {
                let mut pages = Vec::new();
                for p in &d.pages {
                    pages.push((load_jpeg(&self.path(&p.rendered))?, dpi));
                }
                let path = writable_path(out_dir, &name, "tif");
                scannio_export::save_tiff(&path, &pages, 90)?;
                path
            }
        };
        Ok(out)
    }
}

/// Percorso di uscita scrivibile: se `nome.ext` è aperto in un altro
/// programma (Windows ne vieta la sovrascrittura) passa a `nome (2).ext`,
/// così un visualizzatore aperto non butta via l'esportazione.
fn writable_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let free = |p: &Path| !p.exists() || std::fs::OpenOptions::new().write(true).open(p).is_ok();
    let first = dir.join(format!("{name}.{ext}"));
    (2..1000).map(|i| dir.join(format!("{name} ({i}).{ext}"))).find(|p| free(p)).filter(|_| !free(&first)).unwrap_or(first)
}

fn write_unique(dir: &Path, sub: &str, data: &[u8]) -> Result<String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let rel = format!("{sub}/{:x}{:04x}.jpg", t.as_millis(), SEQ.fetch_add(1, Ordering::Relaxed) & 0xffff);
    std::fs::create_dir_all(dir.join(sub))?;
    std::fs::write(dir.join(&rel), data)?;
    Ok(rel)
}

/// Parametri di render di una pagina. Il libro si orienta come spread;
/// la rotazione dell'utente si applica poi alla singola pagina.
pub fn render_params(page: &Page, dpi: f32) -> ProcessParams {
    let quarters = if page.book_page == 0 { page.orient + page.edit.rotate } else { page.orient };
    ProcessParams {
        effect: page.edit.effect,
        dpi,
        force_quarters: Some(quarters % 4),
        tone: page.edit.tone,
        ..Default::default()
    }
}

/// Rielabora la pagina da un originale già decodificato. `scale` è la scala
/// di `frame` rispetto all'originale salvato (1 = piena risoluzione; per le
/// anteprime durante il trascinamento si passa un originale ridotto).
pub fn render_page(frame: &Rgb, scale: f32, page: &Page, dpi: f32) -> Rgb {
    let params = render_params(page, dpi * scale);
    let quad = page.quad.map(|q| {
        let c = q.corners().map(|p| P::new(p.x * scale, p.y * scale));
        Quad::new(c[0], c[1], c[2], c[3])
    });
    if page.book_page == 0 {
        return scannio_vision::process_page_with_quad(frame, &params, quad).image;
    }
    let mut results = scannio_vision::process_spread(frame, &params, quad);
    let i = if results.len() == 2 { (page.book_page as usize - 1).min(1) } else { 0 };
    let img = results.swap_remove(i).image;
    rotate90_rgb(&img, page.edit.rotate % 4)
}

/// Originale ridotto per le anteprime: (immagine, scala).
pub fn preview_frame(frame: &Rgb, max_side: usize) -> (Rgb, f32) {
    let long = frame.w.max(frame.h);
    if long <= max_side {
        return (frame.clone(), 1.0);
    }
    let s = max_side as f32 / long as f32;
    let (w, h) = ((frame.w as f32 * s).round() as usize, (frame.h as f32 * s).round() as usize);
    (resize_rgb_bilinear(frame, w.max(1), h.max(1)), s)
}

pub fn load_jpeg(path: &Path) -> Result<Rgb> {
    let img = image::open(path).with_context(|| format!("lettura {}", path.display()))?.to_rgb8();
    Ok(Rgb::from_vec(img.width() as usize, img.height() as usize, img.into_raw()))
}

/// Tesseract simultanei: metà dei thread logici, al massimo 8.
// ponytail: limite fisso pensato per i7-12700T (qualche centinaio di MB a
// processo); da rivedere solo su macchine con molti più core.
fn ocr_workers() -> usize {
    (std::thread::available_parallelism().map_or(2, |n| n.get()) / 2).clamp(1, 8)
}

/// OCR su una copia a 2400 px, coordinate riportate alla pagina intera.
pub fn ocr_words(img: &Rgb, config: &OcrConfig) -> Result<(Vec<Word>, String)> {
    let (small, scale) = downscale_to(&Gray::from_rgb(img), 2400);
    let r = scannio_ocr::recognize(&small.to_rgb(), config)?;
    let k = 1.0 / scale.max(1e-6);
    let words = r
        .words
        .iter()
        .map(|w| Word { text: w.text.clone(), x: w.x * k, y: w.y * k, w: w.width * k, h: w.height * k })
        .collect();
    Ok((words, r.text))
}

/// Nome dalla pagina: la riga più alta nel terzo superiore, più la prima
/// data trovata nel testo in forma ISO (`2024-03-05 Fattura`).
pub fn name_from_words(words: &[Word], page_h: f32) -> Option<String> {
    // Righe: parole con centro verticale entro metà altezza l'una dall'altra.
    let mut top: Vec<&Word> = words.iter().filter(|w| w.y + w.h / 2.0 < page_h / 3.0).collect();
    top.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut lines: Vec<Vec<&Word>> = Vec::new();
    for w in top {
        let cy = w.y + w.h / 2.0;
        match lines.iter_mut().find(|l| (l[0].y + l[0].h / 2.0 - cy).abs() < l[0].h.max(w.h) / 2.0) {
            Some(l) => l.push(w),
            None => lines.push(vec![w]),
        }
    }
    let title = lines
        .iter()
        .filter(|l| l.iter().any(|w| w.text.chars().any(char::is_alphabetic)))
        .max_by(|a, b| median_h(a).total_cmp(&median_h(b)))
        .map(|l| {
            let mut l = l.clone();
            l.sort_by(|a, b| a.x.total_cmp(&b.x));
            l.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
        });
    let all: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    let date = all.iter().find_map(|t| parse_date(t));
    let name = match (date, title) {
        (Some(d), Some(t)) => format!("{d} {t}"),
        (Some(d), None) => d,
        (None, Some(t)) => t,
        (None, None) => return None,
    };
    let name = sanitize_filename(&name);
    (!name.is_empty() && name != "_").then_some(name)
}

fn median_h(l: &[&Word]) -> f32 {
    let mut h: Vec<f32> = l.iter().map(|w| w.h).collect();
    h.sort_by(f32::total_cmp);
    h[h.len() / 2]
}

/// `05/03/2024`, `5-3-24`, `05.03.2024`, `2024-03-05` → `2024-03-05`.
pub fn parse_date(token: &str) -> Option<String> {
    let t = token.trim_matches(|c: char| !c.is_ascii_digit());
    let parts: Vec<&str> = t.split(['/', '-', '.']).collect();
    if parts.len() != 3 || parts.iter().any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let n: Vec<u32> = parts.iter().map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let (y, m, d) = if parts[0].len() == 4 {
        (n[0], n[1], n[2])
    } else {
        let y = if parts[2].len() == 2 { 2000 + n[2] } else { n[2] };
        (y, n[1], n[0])
    };
    ((1900..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d))
        .then(|| format!("{y:04}-{m:02}-{d:02}"))
}

/// Nome di file valido su Windows.
pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c })
        .collect();
    let mut s = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > 80 {
        s = s.chars().take(80).collect();
    }
    let s = s.trim_end_matches([' ', '.']).to_string();
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if s.is_empty() {
        "documento".into()
    } else if reserved {
        format!("{s}_")
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ScanOptions, Scanner};

    fn tmp(tag: &str) -> PathBuf {
        let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join(format!("project-{tag}"));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn word(text: &str, x: f32, y: f32, h: f32) -> Word {
        Word { text: text.into(), x, y, w: h * text.len() as f32 * 0.6, h }
    }

    /// Progetto con un documento di `n` pagine dal fotogramma sintetico.
    fn project_with(tag: &str, n: usize) -> (Project, u64) {
        let mut p = Project::create(&tmp(tag)).unwrap();
        let doc = p.new_document("Prova");
        let frame = crate::tests::photo();
        let mut scanner = Scanner::new(ScanOptions { smart_rotate: false, ..Default::default() });
        for _ in 0..n {
            let pages = scanner.scan_frame(&frame).unwrap();
            let raw = Project::store_original(&p.dir, &frame).unwrap();
            p.add_scanned(doc, None, &raw, &pages, Side::Sheet, Effect::Color).unwrap();
        }
        (p, doc)
    }

    /// Crash simulato: uno scatto salvato ma mai entrato nel progetto
    /// sopravvive alla pulizia e si ritrova al riavvio; quello entrato
    /// perde la nota.
    #[test]
    fn pending_shot_survives_a_crash() {
        let (mut p, doc) = project_with("pending", 0);
        let frame = crate::tests::photo();
        let jpeg = scannio_export::encode_jpeg(&frame, 80).unwrap();
        let done = Project::store_pending(&p.dir, &jpeg, "sheets 1 color").unwrap();
        let lost = Project::store_pending(&p.dir, &jpeg, "book 1 color").unwrap();
        let pages = Scanner::new(ScanOptions { smart_rotate: false, ..Default::default() }).scan_frame(&frame).unwrap();
        p.add_scanned(doc, None, &done, &pages, Side::Sheet, Effect::Color).unwrap();
        p.save().unwrap();

        let p = Project::open_or_create(&p.dir).unwrap();
        assert_eq!(p.pending_shots(), vec![(lost.clone(), "book 1 color".to_string())]);
        p.collect_garbage();
        assert!(p.dir.join(&lost).is_file(), "lo scatto da elaborare non va cancellato");
        assert!(!p.dir.join(format!("{done}.job")).exists(), "nota dello scatto acquisito rimasta");
        Project::drop_pending(&p.dir, &lost);
        p.collect_garbage();
        assert!(p.pending_shots().is_empty());
    }

    #[test]
    fn parallel_ocr_reports_every_page_and_stops_on_request() {
        if !scannio_ocr::is_available(&OcrConfig::default()) {
            eprintln!("Tesseract assente: test saltato");
            return;
        }
        let (mut p, doc) = project_with("ocr-progress", 3);
        assert_eq!(p.ocr_pending(doc), 3);
        let mut seen = Vec::new();
        let failed = p
            .ensure_ocr(doc, &OcrConfig::default(), &mut |pg| {
                seen.push(pg.id);
                true
            })
            .unwrap();
        assert_eq!(failed, 0);
        seen.sort();
        let mut ids: Vec<u64> = p.doc(doc).unwrap().pages.iter().map(|x| x.id).collect();
        ids.sort();
        assert_eq!(seen, ids, "ogni pagina va segnalata una volta");

        // Con un solo processo alla volta, fermarsi alla prima pagina
        // conclusa lascia ferme quelle non ancora partite.
        let (mut p, doc) = project_with("ocr-stop", 12);
        let mut calls = 0;
        p.ensure_ocr(doc, &OcrConfig::default(), &mut |_| {
            calls += 1;
            false
        })
        .unwrap();
        assert!(calls < 12, "interruzione ignorata: {calls} pagine");
    }

    #[cfg(windows)]
    #[test]
    fn export_avoids_a_file_open_elsewhere() {
        use std::os::windows::fs::OpenOptionsExt;
        let (mut p, doc) = project_with("locked", 1);
        let out = p.dir.join("out");
        let first = p.export(doc, ExportFormat::Pdf, &out, None).unwrap();
        // Condivisione 0: come un visualizzatore che tiene il file aperto.
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&first).unwrap();
        let second = p.export(doc, ExportFormat::Pdf, &out, None).unwrap();
        assert_ne!(first, second);
        assert!(second.to_string_lossy().ends_with("Prova (2).pdf"), "{}", second.display());
        drop(lock);
        assert_eq!(p.export(doc, ExportFormat::Pdf, &out, None).unwrap(), first, "file libero: stesso nome");
    }

    #[test]
    fn save_load_round_trip() {
        let (mut p, doc) = project_with("roundtrip", 2);
        p.page_mut(p.doc(doc).unwrap().pages[0].id).unwrap().words = vec![word("Ciao", 1.0, 2.0, 3.0)];
        p.save().unwrap();
        let q = Project::open_or_create(&p.dir).unwrap();
        assert_eq!(q.documents, p.documents);
        assert_eq!(q.dpi, p.dpi);
        let first = &q.doc(doc).unwrap().pages[0];
        assert!(q.path(&first.original).is_file() && q.path(&first.rendered).is_file());
        assert!(first.quad.is_some(), "quad non registrato");
        let _ = std::fs::remove_dir_all(&p.dir);
    }

    #[test]
    fn rerender_after_corner_change() {
        let (mut p, doc) = project_with("rerender", 1);
        let page = p.doc(doc).unwrap().pages[0].clone();
        let frame = p.load_original(&page).unwrap();
        let before = render_page(&frame, 1.0, &page, p.dpi);
        // Quadrilatero ristretto alla metà sinistra del foglio: pagina più stretta.
        let c = page.quad.unwrap().corners();
        let mut edited = page.clone();
        edited.quad = Some(Quad::new(c[0], c[0].lerp(c[1], 0.5), c[3].lerp(c[2], 0.5), c[3]));
        let after = render_page(&frame, 1.0, &edited, p.dpi);
        assert!(after.w * 10 < before.w * 7, "larghezza {} → {}", before.w, after.w);
        // Anteprima ridotta: stesso contenuto, scala minore.
        let (small, s) = preview_frame(&frame, 400);
        let prev = render_page(&small, s, &edited, p.dpi);
        assert!(prev.w < after.w);
        let old = page.rendered.clone();
        p.page_mut(page.id).unwrap().quad = edited.quad;
        p.commit_render(page.id, &after).unwrap();
        let now = p.page(page.id).unwrap();
        assert_eq!(now.size, (after.w, after.h));
        assert_ne!(now.rendered, old);
        assert!(p.path(&now.rendered).is_file());
        assert_eq!(p.collect_garbage(), 1, "il vecchio render va rimosso");
        assert!(!p.path(&old).is_file());
        let _ = std::fs::remove_dir_all(&p.dir);
    }

    #[test]
    fn rotate_edit_swaps_sides() {
        let (p, doc) = project_with("rotate", 1);
        let mut page = p.doc(doc).unwrap().pages[0].clone();
        let frame = p.load_original(&page).unwrap();
        let a = render_page(&frame, 1.0, &page, p.dpi);
        page.edit.rotate = 1;
        let b = render_page(&frame, 1.0, &page, p.dpi);
        assert!((a.w as i64 - b.h as i64).abs() < 40 && (a.h as i64 - b.w as i64).abs() < 40, "{}x{} vs {}x{}", a.w, a.h, b.w, b.h);
        let _ = std::fs::remove_dir_all(&p.dir);
    }

    #[test]
    fn document_operations() {
        let (mut p, doc) = project_with("ops", 4);
        let ids: Vec<u64> = p.doc(doc).unwrap().pages.iter().map(|x| x.id).collect();
        let second = p.split(doc, 2).unwrap();
        assert_eq!(p.doc(doc).unwrap().pages.len(), 2);
        assert_eq!(p.doc(second).unwrap().pages[0].id, ids[2]);
        // Riordino nello stesso documento: l'ultima in testa.
        p.move_pages(&[ids[3]], second, 0);
        assert_eq!(p.doc(second).unwrap().pages.iter().map(|x| x.id).collect::<Vec<_>>(), vec![ids[3], ids[2]]);
        // Spostamento in avanti nello stesso documento.
        p.move_pages(&[ids[0]], doc, 2);
        assert_eq!(p.doc(doc).unwrap().pages.iter().map(|x| x.id).collect::<Vec<_>>(), vec![ids[1], ids[0]]);
        assert!(p.merge(doc, second));
        assert_eq!(p.documents.len(), 1);
        assert_eq!(p.doc(doc).unwrap().pages.len(), 4);
        let gone = p.delete_pages(&[ids[1]]);
        assert!(!p.path(&gone[0].rendered).exists());
        assert_eq!(p.doc(doc).unwrap().pages.len(), 3);
        let _ = std::fs::remove_dir_all(&p.dir);
    }

    #[test]
    fn export_each_format() {
        let (mut p, doc) = project_with("export", 2);
        let other = p.split(doc, 1).unwrap();
        p.doc_mut(other).unwrap().name = "Lettera: 05/03?".into();
        let out = p.dir.join("out");
        let pdf = p.export(doc, ExportFormat::Pdf, &out, None).unwrap();
        assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
        assert_eq!(pdf.file_name().unwrap(), "Prova.pdf");
        let tif = p.export(other, ExportFormat::Tiff, &out, None).unwrap();
        assert_eq!(tif.file_name().unwrap(), "Lettera 05 03.tif");
        assert!(std::fs::metadata(&tif).unwrap().len() > 1000);
        let jpg = p.export(doc, ExportFormat::Jpeg, &out, None).unwrap();
        assert!(jpg.join("0001.jpg").is_file());
        let _ = std::fs::remove_dir_all(&p.dir);
    }

    #[test]
    fn name_from_ocr() {
        let words = vec![
            word("Comune", 100.0, 80.0, 20.0),
            word("di", 200.0, 82.0, 20.0),
            word("FATTURA", 100.0, 200.0, 60.0),
            word("N.", 400.0, 205.0, 60.0),
            word("12", 470.0, 205.0, 60.0),
            word("Data:", 100.0, 400.0, 20.0),
            word("05/03/2024", 200.0, 400.0, 20.0),
            word("Enorme", 100.0, 2000.0, 200.0), // fuori dal terzo superiore
        ];
        assert_eq!(name_from_words(&words, 3000.0).as_deref(), Some("2024-03-05 FATTURA N. 12"));
        assert_eq!(name_from_words(&words[..2], 3000.0).as_deref(), Some("Comune di"));
        assert_eq!(name_from_words(&[], 3000.0), None);
        assert_eq!(parse_date("2023-12-01,").as_deref(), Some("2023-12-01"));
        assert_eq!(parse_date("1.2.24").as_deref(), Some("2024-02-01"));
        assert_eq!(parse_date("12/34/2024"), None);
        assert_eq!(sanitize_filename("con"), "con_");
        assert_eq!(sanitize_filename("  a/b:c.  "), "a b c");
        assert_eq!(sanitize_filename("???"), "documento");
    }
}
