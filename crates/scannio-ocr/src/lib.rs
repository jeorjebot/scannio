//! OCR opzionale tramite Tesseract.
//!
//! Il crate non è obbligatorio per la scansione: se Tesseract non è installato
//! `recognize` restituisce un errore esplicito e la pipeline continua senza
//! livello testo. Quando è disponibile, produce parole con coordinate in pixel
//! che il writer PDF converte in punti tipografici, ottenendo un PDF cercabile.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use anyhow::{anyhow, bail, Context, Result};
use scannio_core::image::Rgb;

/// Parola riconosciuta, con coordinate in pixel dell'immagine elaborata.
#[derive(Clone, Debug, PartialEq)]
pub struct OcrWord {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Confidenza Tesseract (0..100).
    pub confidence: f32,
}

/// Risultato completo di una pagina.
#[derive(Clone, Debug, Default)]
pub struct OcrResult {
    pub words: Vec<OcrWord>,
    /// Testo in ordine di lettura, riga per riga.
    pub text: String,
    pub language: String,
}

/// Parametri di riconoscimento.
#[derive(Clone, Debug)]
pub struct OcrConfig {
    /// Lingue Tesseract, es. `"ita"` o `"ita+eng"`.
    pub language: String,
    /// Page segmentation mode (3 = automatico).
    pub psm: u32,
    /// Confidenza minima per accettare una parola.
    pub min_confidence: f32,
    /// Percorso esplicito dell'eseguibile.
    pub executable: Option<PathBuf>,
    /// Un solo thread per processo: più Tesseract in parallelo rendono molto
    /// di più di un Tesseract con i thread interni.
    pub single_thread: bool,
}

impl Default for OcrConfig {
    fn default() -> Self {
        Self {
            language: "ita+eng".to_string(),
            psm: 3,
            min_confidence: 30.0,
            executable: None,
            single_thread: false,
        }
    }
}

/// Cerca l'eseguibile di Tesseract: variabile d'ambiente, PATH, installazione standard.
pub fn find_tesseract(hint: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = hint {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    if let Ok(p) = std::env::var("SCANNIO_TESSERACT") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidates.push(PathBuf::from(pf).join("Tesseract-OCR").join("tesseract.exe"));
    }
    if let Ok(pf) = std::env::var("ProgramFiles(x86)") {
        candidates.push(PathBuf::from(pf).join("Tesseract-OCR").join("tesseract.exe"));
    }
    if let Ok(la) = std::env::var("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(la)
                .join("Programs")
                .join("Tesseract-OCR")
                .join("tesseract.exe"),
        );
    }
    candidates.push(PathBuf::from(r"C:\Program Files\Tesseract-OCR\tesseract.exe"));
    for c in candidates {
        if c.is_file() {
            return Some(c);
        }
    }
    let probe = Command::new("tesseract")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    if probe.map(|s| s.success()).unwrap_or(false) {
        return Some(PathBuf::from("tesseract"));
    }
    None
}

/// `true` se Tesseract è utilizzabile.
pub fn is_available(config: &OcrConfig) -> bool {
    find_tesseract(config.executable.as_deref()).is_some()
}

/// Riconosce il testo di una pagina.
///
/// L'immagine viene salvata in una cartella di lavoro scrivibile accanto
/// all'eseguibile (`ocr-tmp`), perché alcuni ambienti Windows non consentono la
/// scrittura in `%TEMP%` ai processi con integrità ridotta.
pub fn recognize(image: &Rgb, config: &OcrConfig) -> Result<OcrResult> {
    let exe = find_tesseract(config.executable.as_deref()).ok_or_else(|| {
        anyhow!("Tesseract non trovato: installa UB-Mannheim.TesseractOCR o imposta SCANNIO_TESSERACT")
    })?;
    let dir = work_dir();
    std::fs::create_dir_all(&dir)?;
    // Contatore: due riconoscimenti nello stesso millisecondo (in parallelo)
    // non devono condividere il file temporaneo.
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let stem = format!(
        "ocr_{}_{}_{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    let png = dir.join(format!("{stem}.png"));
    write_png(&png, image)?;

    let langs = resolve_language(&exe, &config.language);
    let mut cmd = Command::new(&exe);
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
    let _ = std::fs::remove_file(&png);

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        bail!("tesseract ha fallito: {}", err.trim());
    }
    let tsv = String::from_utf8_lossy(&out.stdout);
    let mut result = parse_tsv(&tsv, config.min_confidence)?;
    result.language = langs;
    Ok(result)
}

/// Rileva l'orientamento con il modulo OSD di Tesseract (`--psm 0`).
///
/// È il metodo nativo per questo problema: un solo passaggio, output
/// `Orientation in degrees` / `Rotate`, molto più veloce del provare quattro
/// rotazioni con l'OCR completo.
///
/// Restituisce il numero di rotazioni di 90° in senso orario da applicare.
pub fn detect_orientation(image: &Rgb, config: &OcrConfig) -> Option<u8> {
    let exe = find_tesseract(config.executable.as_deref())?;
    let dir = work_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let stem = format!(
        "osd_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    let png = dir.join(format!("{stem}.png"));
    write_png(&png, image).ok()?;
    let out = Command::new(&exe)
        .arg(&png)
        .arg("stdout")
        .arg("--psm")
        .arg("0")
        .output()
        .ok();
    let _ = std::fs::remove_file(&png);
    let out = out?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let compact: String = text.lines().collect::<Vec<_>>().join(" | ");
    log::debug!("OSD grezzo: {compact}");
    parse_osd(&text)
}

/// Estrae la rotazione dall'output OSD di Tesseract.
///
/// Tesseract stampa `Orientation in degrees` (orientamento del testo) e
/// `Rotate` (rotazione in senso orario da applicare). Si preferisce `Rotate`,
/// che è già nella convenzione del nostro `rotate90`.
pub fn parse_osd(text: &str) -> Option<u8> {
    let mut rotate: Option<u8> = None;
    let mut orientation: Option<i32> = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Rotate:") {
            if let Ok(deg) = rest.trim().parse::<i32>() {
                rotate = Some((((deg.rem_euclid(360)) / 90) % 4) as u8);
            }
        } else if let Some(rest) = line.strip_prefix("Orientation in degrees:") {
            if let Ok(deg) = rest.trim().parse::<i32>() {
                orientation = Some(deg);
            }
        }
    }
    if let Some(r) = rotate {
        return Some(r);
    }
    orientation.map(|deg| ((((360 - deg.rem_euclid(360)) % 360) / 90) % 4) as u8)
}

#[cfg(test)]
mod osd_tests {
    use super::parse_osd;

    #[test]
    fn prefers_rotate_field() {
        let text = "Page number: 0\nOrientation in degrees: 90\nRotate: 270\nScript: Latin\n";
        assert_eq!(parse_osd(text), Some(3));
    }

    #[test]
    fn falls_back_to_orientation() {
        assert_eq!(parse_osd("Orientation in degrees: 90\n"), Some(3));
    }

    #[test]
    fn zero_stays_zero() {
        assert_eq!(parse_osd("Orientation in degrees: 0\nRotate: 0\n"), Some(0));
    }
}

/// Lingua da usare, chiesta a Tesseract una volta sola per processo: il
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
    // Verifica le lingue installate: `tesseract --list-langs`.
    let available = Command::new(exe)
        .arg("--list-langs")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let wanted: Vec<&str> = requested.split('+').filter(|s| !s.is_empty()).collect();
    let mut chosen: Vec<&str> = Vec::new();
    for w in &wanted {
        if available.lines().any(|l| l.trim() == *w) {
            chosen.push(w);
        }
    }
    if chosen.is_empty() {
        if available.lines().any(|l| l.trim() == "eng") {
            return "eng".to_string();
        }
        return requested.to_string();
    }
    chosen.join("+")
}

fn work_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let d = parent.join("ocr-tmp");
            if std::fs::create_dir_all(&d).is_ok() {
                return d;
            }
        }
    }
    std::env::temp_dir().join("scannio-ocr")
}

fn write_png(path: &Path, image: &Rgb) -> Result<()> {
    let buffer = image::RgbImage::from_raw(image.w as u32, image.h as u32, image.data.clone())
        .ok_or_else(|| anyhow!("dimensioni immagine incoerenti"))?;
    buffer.save(path).context("scrittura immagine temporanea")?;
    Ok(())
}

/// Interpreta l'output TSV di Tesseract (`tsv` config).
/// Corregge il tipico mojibake di Tesseract (â€™ invece di ’).
///
/// Tesseract può emettere i byte UTF-8 del carattere come se fossero Latin-1;
/// riconvertendo i code point in byte si recupera il carattere originale. Se la
/// sequenza non è UTF-8 valido il testo resta invariato (es. è legittimo).
fn repair_mojibake(text: &str) -> String {
    if !text.chars().any(|c| (c as u32) >= 0x80) {
        return text.to_string();
    }
    let bytes: Option<Vec<u8>> = text.chars().map(|c| u8::try_from(c as u32).ok()).collect();
    match bytes {
        Some(b) => match String::from_utf8(b) {
            Ok(fixed) => fixed,
            Err(_) => text.to_string(),
        },
        None => text.to_string(),
    }
}

pub fn parse_tsv(tsv: &str, min_confidence: f32) -> Result<OcrResult> {
    let mut words = Vec::new();
    let mut lines: Vec<(u32, String)> = Vec::new();
    for (i, line) in tsv.lines().enumerate() {
        if i == 0 {
            continue; // intestazione
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        let level: u32 = cols[0].parse().unwrap_or(0);
        if level != 5 {
            continue;
        }
        let text = repair_mojibake(cols[11].trim());
        if text.is_empty() {
            continue;
        }
        let conf: f32 = cols[10].parse().unwrap_or(-1.0);
        if conf < min_confidence {
            continue;
        }
        let left: f32 = cols[6].parse().unwrap_or(0.0);
        let top: f32 = cols[7].parse().unwrap_or(0.0);
        let width: f32 = cols[8].parse().unwrap_or(0.0);
        let height: f32 = cols[9].parse().unwrap_or(0.0);
        let line_num: u32 = cols[4].parse().unwrap_or(0);
        words.push(OcrWord {
            text: text.to_string(),
            x: left,
            y: top,
            width,
            height,
            confidence: conf,
        });
        lines.push((line_num, text.to_string()));
    }
    // Ricostruisce le righe raggruppando le parole per numero di riga Tesseract.
    let mut text = String::new();
    let mut last_line = u32::MAX;
    for (line_num, word) in &lines {
        if *line_num != last_line {
            if !text.is_empty() {
                text.push('\n');
            }
            last_line = *line_num;
        } else {
            text.push(' ');
        }
        text.push_str(word);
    }
    Ok(OcrResult {
        words,
        text,
        language: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
1\t1\t0\t0\t0\t0\t0\t0\t800\t600\t-1\t\n\
5\t1\t1\t1\t1\t1\t60\t40\t120\t30\t95.2\tCiao\n\
5\t1\t1\t1\t1\t2\t190\t40\t80\t30\t88.0\tmondo\n\
5\t1\t1\t1\t2\t1\t60\t90\t140\t30\t91.5\tseconda\n\
5\t1\t1\t1\t2\t2\t210\t90\t60\t30\t4.0\tbassa\n";

    #[test]
    fn parses_words_and_lines() {
        let r = parse_tsv(SAMPLE, 30.0).unwrap();
        assert_eq!(r.words.len(), 3, "le parole sotto soglia vanno scartate");
        assert_eq!(r.text, "Ciao mondo\nseconda");
        assert!((r.words[0].x - 60.0).abs() < 0.01);
        assert!((r.words[0].confidence - 95.2).abs() < 0.01);
    }
}
