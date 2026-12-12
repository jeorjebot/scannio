"""Orientamento tramite OSD di Tesseract + uso nel Scanner."""

import pathlib

O = pathlib.Path("crates/scannio-ocr/src/lib.rs")
t = O.read_text(encoding="utf-8")

anchor = "fn resolve_language(exe: &Path, requested: &str) -> String {"
fn = '''/// Rileva l'orientamento con il modulo OSD di Tesseract (`--psm 0`).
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
    parse_osd(&text)
}

/// Estrae la rotazione dall'output OSD di Tesseract.
pub fn parse_osd(text: &str) -> Option<u8> {
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Rotate:") {
            let deg: i32 = rest.trim().parse().ok()?;
            let q = ((deg.rem_euclid(360)) / 90) as u8;
            return Some(q % 4);
        }
        if let Some(rest) = line.strip_prefix("Orientation in degrees:") {
            let deg: i32 = rest.trim().parse().ok()?;
            // OSD riporta la rotazione dell'immagine rispetto al testo:
            // per raddrizzare serve la rotazione opposta.
            let q = (((360 - deg.rem_euclid(360)) % 360) / 90) as u8;
            return Some(q % 4);
        }
    }
    None
}

''' + anchor
assert anchor in t
t = t.replace(anchor, fn, 1)
O.write_text(t, encoding="utf-8", newline="\n")
print("ocr: OSD")

# ------------------------------------------------------------------ Scanner
S = pathlib.Path("crates/scannio-scan/src/lib.rs")
t = S.read_text(encoding="utf-8")
old = """    fn best_orientation(&self, image: &Rgb) -> u8 {
        let (small, _) = downscale_to(&Gray::from_rgb(image), 640);
        let small_rgb = small.to_rgb();
        if self.ocr_available() {
            let cfg = &self.options.ocr_config;"""
new = """    fn best_orientation(&self, image: &Rgb) -> u8 {
        let (small, _) = downscale_to(&Gray::from_rgb(image), 900);
        let small_rgb = small.to_rgb();
        if self.ocr_available() {
            let cfg = &self.options.ocr_config;
            // 1. OSD: un solo passaggio, pensato per l'orientamento.
            if let Some(q) = scannio_ocr::detect_orientation(&small_rgb, cfg) {
                log::debug!("orientamento OSD: {q} quarti");
                return q;
            }
            // 2. Ripiego: quattro rotazioni con OCR completo."""
assert old in t
t = t.replace(old, new, 1)
S.write_text(t, encoding="utf-8", newline="\n")
print("scan: OSD")
