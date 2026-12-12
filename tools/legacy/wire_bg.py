"""Collega lo sfondo calibrato a Scanner e CLI, più il comando calibrate."""

import pathlib

S = pathlib.Path("crates/scannio-scan/src/lib.rs")
t = S.read_text(encoding="utf-8")


def rep(old, new):
    global t
    assert old in t, old[:90]
    t = t.replace(old, new, 1)


rep(
    """    /// Scarta le pagine identiche alla precedente.
    pub skip_duplicates: bool,
    pub jpeg_quality: u8,
}""",
    """    /// Scarta le pagine identiche alla precedente.
    pub skip_duplicates: bool,
    /// Immagine del piano vuoto: se presente, il foglio si trova per
    /// sottrazione dello sfondo (molto più preciso e stabile).
    pub background: Option<Gray>,
    pub jpeg_quality: u8,
}""",
)
rep(
    """            skip_duplicates: false,
            jpeg_quality: 92,""",
    """            skip_duplicates: false,
            background: None,
            jpeg_quality: 92,""",
)

rep(
    """        let params = ProcessParams {
            crop: scannio_core::types::CropMode::Auto,""",
    """        // Con lo sfondo calibrato il quadrilatero si ricava per differenza:
        // nessuna euristica sul colore, nessun ritaglio che cambia tra frame.
        let known_quad = self
            .options
            .background
            .as_ref()
            .and_then(|bg| scannio_vision::detect_with_background(&Gray::from_rgb(&source), bg))
            .map(|d| {
                log::debug!(
                    "sfondo: conf={:.2} area={:.3}",
                    d.confidence,
                    d.area_frac(source.w, source.h)
                );
                d.quad
            });

        let params = ProcessParams {
            crop: scannio_core::types::CropMode::Auto,""",
)
rep(
    """        let mut result = scannio_vision::process_page(&source, &params);""",
    """        let mut result = scannio_vision::process_page_with_quad(&source, &params, known_quad);""",
)

S.write_text(t, encoding="utf-8", newline="\n")
print("scan: background")

# ------------------------------------------------------------------- CLI
C = pathlib.Path("crates/scannio-cli/src/main.rs")
t = C.read_text(encoding="utf-8")

rep(
    """    /// Disattiva l'orientamento assistito dall'OCR.
    #[arg(long)]
    no_smart_rotate: bool,
}""",
    """    /// Disattiva l'orientamento assistito dall'OCR.
    #[arg(long)]
    no_smart_rotate: bool,
    /// Immagine del piano vuoto (da `scannio calibrate`).
    #[arg(long)]
    background: Option<PathBuf>,
}""",
)

rep(
    """            skip_duplicates: self.skip_duplicates,
            jpeg_quality: 92,
        }))""",
    """            skip_duplicates: self.skip_duplicates,
            jpeg_quality: 92,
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
        }))""",
)

# Comando calibrate.
rep(
    """    /// Compone un PDF da immagini (con OCR opzionale).
    Pdf(PdfArgs),""",
    """    /// Compone un PDF da immagini (con OCR opzionale).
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
    },""",
)

rep(
    """        Cmd::Pdf(args) => run_pdf(args),""",
    """        Cmd::Pdf(args) => run_pdf(args),
        Cmd::Calibrate { out, device, width, height, fps, frames, ffmpeg } => {
            run_calibrate(&out, device, width, height, fps, frames, ffmpeg)
        }""",
)

# Implementazione calibrate in fondo.
t += '''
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
    println!("usalo con: scannio capture --background \\"{}\\" ...", out.display());
    Ok(())
}
'''
C.write_text(t, encoding="utf-8", newline="\n")
print("cli: calibrate")
