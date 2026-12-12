//! `scannio` — scansione documenti da videocamera UVC.
//!
//! Comandi: `devices`, `formats`, `capture`, `process`, `pdf`, `record`,
//! `selftest`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use scannio_capture::{Camera, CaptureConfig};
use scannio_core::geom::Quad;
use scannio_core::image::{downscale_to, Gray, Rgb};
use scannio_core::types::Effect;
use scannio_scan::{ScanOptions, ScannedPage, Scanner};

#[derive(Parser)]
#[command(
    name = "scannio",
    version,
    about = "Scansione documenti da videocamera UVC con correzione automatica"
)]
struct Cli {
    /// Aumenta il dettaglio dei log.
    #[arg(long, global = true)]
    verbose: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Elenca le videocamere collegate.
    Devices {
        #[arg(long)]
        ffmpeg: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Mostra i formati supportati da una videocamera.
    Formats {
        #[arg(long)]
        device: String,
        #[arg(long)]
        ffmpeg: Option<PathBuf>,
    },
    /// Acquisisce pagine dalla videocamera.
    Capture(CaptureArgs),
    /// Elabora immagini già acquisite.
    Process(ProcessArgs),
    /// Compone un PDF da immagini (con OCR opzionale).
    Pdf(PdfArgs),
    /// Calibra lo sfondo: cattura il piano vuoto e lo salva.
    Calibrate {
        /// File PNG di destinazione.
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, default_value_t = 3264)]
        width: u32,
        #[arg(long, default_value_t = 2448)]
        height: u32,
        #[arg(long, default_value_t = 8)]
        fps: u32,
        /// Fotogrammi da mediare (riduce il rumore del sensore).
        #[arg(long, default_value_t = 12)]
        frames: u32,
        #[arg(long)]
        ffmpeg: Option<PathBuf>,
    },
    /// Registra le anteprime (PGM, tempo in ms nel nome) per provare lo
    /// scatto automatico offline: copiare la cartella in
    /// `samples/sequences/<nome>/` (con `expected.txt` = scatti attesi).
    Record {
        #[arg(long)]
        out: PathBuf,
        /// Durata della registrazione.
        #[arg(long, default_value_t = 60)]
        seconds: u64,
        #[arg(long)]
        device: Option<String>,
        /// Libro aperto: il replay usa il rilevamento a spread.
        #[arg(long)]
        book: bool,
    },
    /// Genera una scena sintetica, la elabora e salva i risultati (demo).
    #[command(hide = true)]
    Selftest {
        #[arg(long, default_value = "demo")]
        out: PathBuf,
    },
}

/// Opzioni di qualità condivise da tutti i comandi.
#[derive(Args, Clone)]
struct Quality {
    /// Effetto finale: color, grayscale, black_and_white, photo.
    #[arg(long, default_value = "color")]
    effect: String,
    /// DPI di riferimento (formato pagina e livello testo).
    #[arg(long, default_value_t = 300.0)]
    dpi: f32,
    /// Formato carta forzato: A4, A3, Letter… (default: ritaglio sul contenuto).
    #[arg(long)]
    page_size: Option<String>,
    /// Salta le pagine identiche alla precedente.
    #[arg(long)]
    skip_duplicates: bool,
    /// Disattiva l'orientamento assistito dall'OCR.
    #[arg(long)]
    no_smart_rotate: bool,
    /// Immagine del piano vuoto (da `scannio calibrate`).
    #[arg(long)]
    background: Option<PathBuf>,
    /// Libro aperto: divide ogni spread in due pagine, raddrizza la curvatura
    /// e toglie le dita dai margini.
    #[arg(long)]
    book: bool,
}

/// Opzioni OCR.
#[derive(Args, Clone)]
struct OcrArgs {
    /// Esegue l'OCR e aggiunge il livello testo al PDF.
    #[arg(long)]
    ocr: bool,
    /// Lingue Tesseract (es. "ita+eng").
    #[arg(long, default_value = "ita+eng")]
    ocr_lang: String,
    /// Confidenza minima per parola.
    #[arg(long, default_value_t = 30.0)]
    ocr_min_conf: f32,
    /// Percorso di tesseract.exe.
    #[arg(long)]
    tesseract: Option<PathBuf>,
}

impl Quality {
    fn scanner(&self, ocr: &OcrArgs) -> Result<Scanner> {
        let effect = Effect::parse(&self.effect)
            .with_context(|| format!("effetto sconosciuto: {}", self.effect))?;
        Ok(Scanner::new(ScanOptions {
            effect,
            dpi: self.dpi,
            ocr: ocr.ocr,
            ocr_config: scannio_ocr::OcrConfig {
                language: ocr.ocr_lang.clone(),
                min_confidence: ocr.ocr_min_conf,
                executable: ocr.tesseract.clone(),
                ..Default::default()
            },
            page_format: self.page_size.clone(),
            smart_rotate: !self.no_smart_rotate,
            skip_duplicates: self.skip_duplicates,
            jpeg_quality: 92,
            book: self.book,
            background: self
                .background
                .as_ref()
                .and_then(|p| image::open(p).ok())
                .map(|img| {
                    let rgb = img.to_rgb8();
                    Gray::from_rgb(&Rgb::from_vec(
                        rgb.width() as usize,
                        rgb.height() as usize,
                        rgb.into_raw(),
                    ))
                }),
        }))
    }
}

#[derive(Args)]
struct CaptureArgs {
    /// Cartella di destinazione (facoltativa con --lamp: solo comando luce).
    #[arg(long, required_unless_present = "lamp")]
    out: Option<PathBuf>,
    #[arg(long)]
    device: Option<String>,
    /// Lampada LED del desk scanner. Senza flag la cattura la accende.
    #[arg(long, value_parser = ["on", "off"])]
    lamp: Option<String>,
    #[arg(long, default_value_t = 3264)]
    width: u32,
    #[arg(long, default_value_t = 2448)]
    height: u32,
    #[arg(long, default_value_t = 8)]
    fps: u32,
    /// Numero massimo di pagine (0 = illimitato).
    #[arg(long, default_value_t = 0)]
    max: u32,
    /// Scatto automatico quando il foglio è fermo.
    #[arg(long)]
    auto: bool,
    /// Attesa massima senza nuove pagine, in secondi (0 = infinita).
    #[arg(long, default_value_t = 0)]
    idle_timeout: u64,
    /// Crea anche un PDF con tutte le pagine.
    #[arg(long)]
    pdf: Option<PathBuf>,
    /// Formato immagine: jpg o png.
    #[arg(long, default_value = "jpg")]
    image_format: String,
    #[command(flatten)]
    quality: Quality,
    #[command(flatten)]
    ocr: OcrArgs,
    #[arg(long)]
    ffmpeg: Option<PathBuf>,
}

#[derive(Args)]
struct ProcessArgs {
    /// File o cartelle da elaborare.
    #[arg(required = true)]
    inputs: Vec<PathBuf>,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    pdf: Option<PathBuf>,
    #[arg(long, default_value = "jpg")]
    image_format: String,
    #[command(flatten)]
    quality: Quality,
    #[command(flatten)]
    ocr: OcrArgs,
}

#[derive(Args)]
struct PdfArgs {
    /// Immagini di ingresso, in ordine di pagina.
    #[arg(required = true)]
    inputs: Vec<PathBuf>,
    #[arg(short, long)]
    out: PathBuf,
    #[arg(long, default_value_t = 300.0)]
    dpi: f32,
    #[arg(long, default_value = "")]
    title: String,
    /// Esegue l'OCR sulle immagini prima di comporre il PDF.
    #[arg(long)]
    ocr: bool,
    #[arg(long, default_value = "ita+eng")]
    ocr_lang: String,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or(if cli.verbose { "debug" } else { "info" }),
    )
    .format_timestamp_millis()
    .init();

    match cli.cmd {
        Cmd::Devices { ffmpeg, json } => {
            let devices = scannio_capture::list_devices(ffmpeg.as_deref())?;
            if json {
                let items: Vec<_> = devices
                    .iter()
                    .map(|d| serde_json::json!({ "name": d.name }))
                    .collect();
                println!("{}", serde_json::to_string_pretty(&items)?);
            } else if devices.is_empty() {
                println!("Nessuna videocamera trovata.");
            } else {
                for d in devices {
                    println!("{}", d.name);
                }
            }
            Ok(())
        }
        Cmd::Formats { device, ffmpeg } => {
            let formats = scannio_capture::list_formats(&device, ffmpeg.as_deref())?;
            if formats.is_empty() {
                println!("Nessun formato dichiarato da {device}");
            }
            for f in formats {
                println!("{}", f.label());
            }
            Ok(())
        }
        Cmd::Capture(args) => run_capture(args),
        Cmd::Process(args) => run_process(args),
        Cmd::Pdf(args) => run_pdf(args),
        Cmd::Calibrate { out, device, width, height, fps, frames, ffmpeg } => {
            run_calibrate(&out, device, width, height, fps, frames, ffmpeg)
        }
        Cmd::Record { out, seconds, device, book } => run_record(&out, seconds, device, book),
        Cmd::Selftest { out } => run_selftest(&out),
    }
}

// ---------------------------------------------------------------------------
// Cattura
// ---------------------------------------------------------------------------

struct AutoTrigger {
    last_quad: Option<Quad>,
    /// Quadrilatero filtrato nel tempo: evita che il riquadro "balli" tra un
    /// fotogramma e l'altro per effetto del rumore del sensore.
    smoothed: Option<[scannio_core::geom::P; 4]>,
    stable: u32,
    armed: bool,
    empty_frames: u32,
}

impl AutoTrigger {
    fn new() -> Self {
        Self {
            last_quad: None,
            smoothed: None,
            stable: 0,
            armed: true,
            empty_frames: 0,
        }
    }

    fn update(&mut self, frame: &Rgb) -> bool {
        let gray = Gray::from_rgb(frame);
        let (small, _) = downscale_to(&gray, 480);
        let det = scannio_vision::detect_page(&small, &scannio_vision::DetectConfig::default());
        match det {
            Some(d) if d.confidence >= 0.2 => {
                self.empty_frames = 0;
                // Filtro esponenziale sui quattro vertici.
                let corners = d.quad.corners();
                let smoothed = match self.smoothed {
                    None => corners,
                    Some(prev) => {
                        let jump = corners
                            .iter()
                            .zip(prev.iter())
                            .map(|(a, b)| a.dist(*b))
                            .fold(0.0f32, f32::max);
                        let alpha = if jump > 6.0 { 1.0 } else { 0.35 };
                        let mut out = prev;
                        for i in 0..4 {
                            out[i] = prev[i].lerp(corners[i], alpha);
                        }
                        out
                    }
                };
                self.smoothed = Some(smoothed);
                let quad = Quad::new(smoothed[0], smoothed[1], smoothed[2], smoothed[3]);
                let moved = match self.last_quad {
                    Some(prev) => quad
                        .corners()
                        .iter()
                        .zip(prev.corners().iter())
                        .map(|(a, b)| a.dist(*b))
                        .fold(0.0f32, f32::max),
                    None => f32::MAX,
                };
                if moved < 5.0 {
                    self.stable += 1;
                } else {
                    self.stable = 0;
                }
                self.last_quad = Some(quad);
                if self.armed && self.stable >= 3 {
                    self.armed = false;
                    self.stable = 0;
                    return true;
                }
                false
            }
            _ => {
                self.empty_frames += 1;
                if self.empty_frames >= 6 {
                    self.armed = true;
                    self.last_quad = None;
                }
                false
            }
        }
    }
}

fn run_capture(args: CaptureArgs) -> Result<()> {
    match args.lamp.as_deref() {
        Some(state) => scannio_capture::set_lamp(args.device.as_deref(), state == "on")?,
        None => {
            if let Err(e) = scannio_capture::set_lamp(args.device.as_deref(), true) {
                log::warn!("lampada non accesa: {e:#}");
            }
        }
    }
    let Some(out) = args.out.clone() else {
        return Ok(());
    };
    let mut scanner = args.quality.scanner(&args.ocr)?;
    std::fs::create_dir_all(&out)
        .with_context(|| format!("creazione cartella {}", out.display()))?;
    let cfg = CaptureConfig {
        device: args.device.clone(),
        width: args.width,
        height: args.height,
        fps: args.fps,
        ffmpeg: args.ffmpeg.clone(),
    };
    let mut cam = Camera::open(&cfg)?;
    let actual = cam.config().clone();
    log::info!(
        "camera aperta: {} ({}x{} @ {} fps)",
        actual.device.clone().unwrap_or_default(),
        actual.width,
        actual.height,
        actual.fps
    );

    let mut trigger = AutoTrigger::new();
    let mut pages: Vec<ScannedPage> = Vec::new();
    let mut saved = 0u32;
    let start = Instant::now();
    let mut last_page_at = Instant::now();
    let force_after = Duration::from_secs(if args.idle_timeout > 0 {
        args.idle_timeout
    } else {
        25
    });
    let mut forced = false;

    loop {
        let frame = cam.grab().context("lettura fotogramma")?;
        let mut shoot = if args.auto { trigger.update(&frame) } else { true };
        if args.auto && !shoot && saved == 0 && !forced && start.elapsed() > force_after {
            log::warn!("nessun foglio stabile: scatto di sicurezza");
            forced = true;
            shoot = true;
        }
        if shoot {
            match scanner.scan_frame(&frame) {
                Ok(found) if found.is_empty() => log::info!("pagina duplicata: ignorata"),
                Ok(found) => for page in found {
                    saved += 1;
                    last_page_at = Instant::now();
                    let path = out.join(format!(
                        "page_{:04}.{}",
                        saved,
                        if args.image_format.eq_ignore_ascii_case("png") {
                            "png"
                        } else {
                            "jpg"
                        }
                    ));
                    write_page(&path, &page)?;
                    if !page.text.is_empty() {
                        std::fs::write(path.with_extension("txt"), &page.text).ok();
                    }
                    log::info!("pagina {} salvata: {}", saved, path.display());
                    println!("{}", path.display());
                    if args.pdf.is_some() {
                        pages.push(page);
                    }
                },
                Err(e) => log::warn!("elaborazione fallita: {e:#}"),
            }
        }
        if args.max > 0 && saved >= args.max {
            break;
        }
        if args.idle_timeout > 0
            && saved > 0
            && last_page_at.elapsed() > Duration::from_secs(args.idle_timeout)
        {
            log::info!("timeout di inattività raggiunto");
            break;
        }
        if !args.auto && saved >= 1 {
            break;
        }
    }

    if let Some(pdf) = &args.pdf {
        let title = pdf
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        scanner.write_pdf(&pages, pdf, &title)?;
        log::info!("PDF scritto: {} ({} pagine)", pdf.display(), pages.len());
    }
    log::info!("pagine acquisite: {saved}");
    Ok(())
}

/// Registra anteprime 520 px come le vede il live (stessa camera, stessa
/// risoluzione), una per file `<ms dall'avvio>.pgm`.
fn run_record(out: &Path, seconds: u64, device: Option<String>, book: bool) -> Result<()> {
    if let Err(e) = scannio_capture::set_lamp(device.as_deref(), true) {
        log::warn!("lampada non accesa: {e:#}");
    }
    std::fs::create_dir_all(out).with_context(|| format!("creazione cartella {}", out.display()))?;
    if book {
        std::fs::write(out.join("book"), "")?;
    }
    let mut cam = Camera::open(&CaptureConfig { device, ..Default::default() })?;
    log::info!("registrazione per {seconds} s in {}", out.display());
    let start = Instant::now();
    let mut n = 0u32;
    while start.elapsed() < Duration::from_secs(seconds) {
        let g = cam.grab_preview(520).context("lettura fotogramma")?;
        let t = start.elapsed().as_millis();
        scannio_vision::autocap::save_pgm(&out.join(format!("{t:08}.pgm")), &g)?;
        n += 1;
    }
    println!(
        "{n} fotogrammi ({:.1} fps) in {}",
        n as f32 / start.elapsed().as_secs_f32(),
        out.display()
    );
    Ok(())
}

fn write_page(path: &Path, page: &ScannedPage) -> Result<()> {
    if path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("png"))
        .unwrap_or(false)
    {
        scannio_export::save_png(path, &page.image)
    } else {
        std::fs::write(path, &page.jpeg).context("scrittura immagine")
    }
}

// ---------------------------------------------------------------------------
// Elaborazione file
// ---------------------------------------------------------------------------

fn run_process(args: ProcessArgs) -> Result<()> {
    let mut scanner = args.quality.scanner(&args.ocr)?;
    std::fs::create_dir_all(&args.out)?;
    let mut files = collect_inputs(&args.inputs)?;
    files.sort();
    if files.is_empty() {
        bail!("nessuna immagine trovata negli input");
    }
    let mut pages = Vec::new();
    let mut index = 0u32;
    for file in files {
        let img = load_image(&file)?;
        index += 1;
        let found = scanner.scan_frame(&img);
        let many = matches!(&found, Ok(f) if f.len() > 1);
        match found {
            Ok(f) if f.is_empty() => log::info!("duplicato ignorato: {}", file.display()),
            Ok(f) => for (i, page) in f.into_iter().enumerate() {
                let ext = if args.image_format.eq_ignore_ascii_case("png") {
                    "png"
                } else {
                    "jpg"
                };
                let stem = file
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| format!("page_{index:04}"));
                let stem = if many { format!("{stem}_{}", i + 1) } else { stem };
                let path = args.out.join(format!("{stem}.{ext}"));
                write_page(&path, &page)?;
                if !page.text.is_empty() {
                    std::fs::write(path.with_extension("txt"), &page.text).ok();
                }
                println!("{}", path.display());
                if args.pdf.is_some() {
                    pages.push(page);
                }
            },
            Err(e) => log::warn!("{}: {e:#}", file.display()),
        }
    }
    if let Some(pdf) = &args.pdf {
        let title = pdf
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        scanner.write_pdf(&pages, pdf, &title)?;
        println!("{}", pdf.display());
    }
    Ok(())
}

fn collect_inputs(inputs: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for p in inputs {
        if p.is_dir() {
            for entry in std::fs::read_dir(p)? {
                let entry = entry?;
                let path = entry.path();
                if path.is_file() && is_image(&path) {
                    out.push(path);
                }
            }
        } else if p.is_file() {
            out.push(p.clone());
        }
    }
    Ok(out)
}

fn is_image(p: &Path) -> bool {
    matches!(
        p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("jpg" | "jpeg" | "png" | "tif" | "tiff" | "bmp" | "webp")
    )
}

fn load_image(path: &Path) -> Result<Rgb> {
    let reader = image::ImageReader::open(path)
        .with_context(|| format!("apertura {}", path.display()))?
        .with_guessed_format()?;
    let img = reader.decode()?;
    let rgb = img.to_rgb8();
    Ok(Rgb::from_vec(
        rgb.width() as usize,
        rgb.height() as usize,
        rgb.into_raw(),
    ))
}

// ---------------------------------------------------------------------------
// PDF
// ---------------------------------------------------------------------------

fn run_pdf(args: PdfArgs) -> Result<()> {
    let options = ScanOptions {
        ocr: args.ocr,
        dpi: args.dpi,
        ocr_config: scannio_ocr::OcrConfig {
            language: args.ocr_lang,
            ..Default::default()
        },
        smart_rotate: false,
        ..Default::default()
    };
    let mut scanner = Scanner::new(options);
    let mut files = collect_inputs(&args.inputs)?;
    files.sort();
    if files.is_empty() {
        bail!("nessuna immagine da convertire");
    }
    let mut pages = Vec::new();
    for f in &files {
        let img = load_image(f)?;
        if let Some(page) = scanner.scan(&img)? {
            pages.push(page);
        }
    }
    scanner.write_pdf(&pages, &args.out, &args.title)?;
    println!("{} ({} pagine)", args.out.display(), pages.len());
    Ok(())
}

// ---------------------------------------------------------------------------
// Self test / demo
// ---------------------------------------------------------------------------

fn synthetic_photo() -> Rgb {
    let (pw, ph) = (1240usize, 1754usize);
    let mut page = Gray::new(pw, ph, 250);
    for y in 110..150 {
        for x in 120..760 {
            page.set(x, y, 25);
        }
    }
    let mut y = 220;
    for line in 0..42 {
        let len = 520 + ((line * 53) % 380);
        for dy in 0..9 {
            for x in 120..(120 + len).min(pw - 120) {
                page.set(x, y + dy, 40);
            }
        }
        y += 26;
        if y > ph - 200 {
            break;
        }
    }
    let top = y + 20;
    for i in 0..5 {
        let yy = top + i * 46;
        for x in 120..1080 {
            page.set(x, yy, 60);
            page.set(x, yy + 1, 60);
        }
    }
    for i in 0..4 {
        let xx = 120 + i * 240;
        for yy in top..top + 4 * 46 {
            page.set(xx, yy, 60);
            page.set(xx + 1, yy, 60);
        }
    }

    let quad = Quad::new(
        P::new(560.0, 90.0),
        P::new(1430.0, 140.0),
        P::new(1400.0, 1370.0),
        P::new(520.0, 1320.0),
    );
    let h = H::from_quad_to_quad(
        &[
            P::new(0.0, 0.0),
            P::new(pw as f32, 0.0),
            P::new(pw as f32, ph as f32),
            P::new(0.0, ph as f32),
        ],
        &quad.corners(),
    )
    .unwrap();
    let (cw, ch) = (1900usize, 1400usize);
    let mut scene = scannio_core::image::warp_gray(
        &page,
        &h,
        cw,
        ch,
        scannio_core::image::Fill::Value(32),
    );
    let mut seed = 0x1234_5678u32;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % 1000) as f32 / 1000.0
    };
    for yy in 0..ch {
        for xx in 0..cw {
            if scannio_vision::detect::point_in_poly(&quad.poly(), P::new(xx as f32, yy as f32)) {
                continue;
            }
            let gx = xx as f32 / cw as f32;
            let gy = yy as f32 / ch as f32;
            let vign = 1.0 - 0.35 * ((gx - 0.5).powi(2) + (gy - 0.5).powi(2));
            let v = (26.0 + 34.0 * gx) * vign + 6.0 * rnd();
            scene.set(xx, yy, v.clamp(0.0, 255.0) as u8);
        }
    }
    scene.to_rgb()
}

fn run_selftest(out: &Path) -> Result<()> {
    std::fs::create_dir_all(out)?;
    let photo = synthetic_photo();
    let input = out.join("input.jpg");
    scannio_export::save_jpeg(&input, &photo, 92)?;
    println!("scena sintetica: {}", input.display());

    let mut scanner = Scanner::new(ScanOptions {
        dpi: 105.0,
        smart_rotate: false,
        ..Default::default()
    });
    let color = scanner
        .scan(&photo)?
        .ok_or_else(|| anyhow::anyhow!("scansione fallita"))?;
    std::fs::write(out.join("page_color.jpg"), &color.jpeg)?;
    println!(
        "colore: {}x{} ink={:.3} formato={:?}",
        color.image.w,
        color.image.h,
        color.analysis.ink_ratio,
        color.analysis.page_format
    );

    let mut bw_scanner = Scanner::new(ScanOptions {
        dpi: 105.0,
        effect: Effect::BlackAndWhite,
        smart_rotate: false,
        ..Default::default()
    });
    let bw = bw_scanner
        .scan(&photo)?
        .ok_or_else(|| anyhow::anyhow!("scansione b/n fallita"))?;
    scannio_export::save_png(&out.join("page_bw.png"), &bw.image)?;

    bw_scanner.write_pdf(&[color, bw], &out.join("demo.pdf"), "scannio demo")?;
    println!("pdf: {}", out.join("demo.pdf").display());
    Ok(())
}

use scannio_core::geom::{H, P};

// ---------------------------------------------------------------------------
// Calibrazione dello sfondo
// ---------------------------------------------------------------------------

/// Cattura il piano vuoto mediando più fotogrammi e lo salva come PNG.
///
/// Serve per il rilevamento per sottrazione: con lo sfondo noto la pagina si
/// trova per differenza, senza soglie di luminanza. Va eseguita con il piano
/// libero (nessun foglio).
fn run_calibrate(
    out: &Path,
    device: Option<String>,
    width: u32,
    height: u32,
    fps: u32,
    frames: u32,
    ffmpeg: Option<PathBuf>,
) -> Result<()> {
    let cfg = CaptureConfig {
        device,
        width,
        height,
        fps,
        ffmpeg,
    };
    let mut cam = Camera::open(&cfg)?;
    let frames = frames.max(1);
    let mut acc: Vec<u32> = Vec::new();
    for i in 0..frames {
        let frame = cam.grab().context("lettura fotogramma")?;
        if acc.is_empty() {
            acc = vec![0u32; frame.data.len()];
        }
        if frame.data.len() != acc.len() {
            bail!("dimensioni dei fotogrammi incoerenti");
        }
        for (a, v) in acc.iter_mut().zip(frame.data.iter()) {
            *a += *v as u32;
        }
        if (i + 1) % 4 == 0 {
            log::info!("calibrazione: {}/{} fotogrammi", i + 1, frames);
        }
    }
    let data: Vec<u8> = acc
        .iter()
        .map(|v| (v / frames).min(255) as u8)
        .collect();
    let img = Rgb::from_vec(width as usize, height as usize, data);
    scannio_export::save_png(out, &img)?;
    println!("sfondo salvato: {}", out.display());
    println!("usalo con: scannio capture --background \"{}\" ...", out.display());
    Ok(())
}
