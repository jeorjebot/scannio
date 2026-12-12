"""Rilevamento per sottrazione dello sfondo + pipeline con quad esterno."""

import pathlib

D = pathlib.Path("crates/scannio-vision/src/detect.rs")
t = D.read_text(encoding="utf-8")

anchor = "/// Quadrilatero della regione \"carta\" (la parte più chiara e compatta)."
fn = '''/// Rilevamento per **sottrazione dello sfondo**.
///
/// Con una videocamera fissa (desk scanner) il piano è sempre lo stesso: se si
/// conosce l'immagine del piano vuoto, la pagina è semplicemente ciò che
/// cambia. È il metodo più preciso e più veloce disponibile in questo scenario
/// — nessuna soglia di luminanza, nessuna ipotesi geometrica — e non soffre
/// dei ritagli instabili tipici delle euristiche sul colore.
pub fn detect_with_background(frame: &Gray, background: &Gray) -> Option<Detection> {
    if frame.w != background.w || frame.h != background.h {
        return None;
    }
    let (small_f, scale) = scannio_core::image::downscale_to(frame, 700);
    let bg_small = scannio_core::image::resize_area(background, small_f.w, small_f.h);
    let (w, h) = (small_f.w, small_f.h);

    // Differenza assoluta, con soglia che ignora il rumore del sensore.
    let mut mask = Gray::new(w, h, 0);
    for i in 0..w * h {
        let d = (small_f.data[i] as i32 - bg_small.data[i] as i32).abs();
        mask.data[i] = if d > 18 { 255 } else { 0 };
    }
    let closed = scannio_core::image::erode(&scannio_core::image::dilate(&mask, 3), 3);

    // Componente più grande.
    let mut seen = vec![false; w * h];
    let mut queue: Vec<usize> = Vec::new();
    let mut best_area = 0usize;
    let mut best_pts: Vec<P> = Vec::new();
    for start in 0..w * h {
        if seen[start] || closed.data[start] == 0 {
            continue;
        }
        queue.clear();
        queue.push(start);
        seen[start] = true;
        let mut area = 0usize;
        let mut pts: Vec<P> = Vec::new();
        let mut head = 0;
        while head < queue.len() {
            let idx = queue[head];
            head += 1;
            let x = idx % w;
            let y = idx / w;
            area += 1;
            if area % 4 == 0 {
                pts.push(P::new(x as f32, y as f32));
            }
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if !seen[j] && closed.data[j] != 0 {
                        seen[j] = true;
                        queue.push(j);
                    }
                }
            }
        }
        if area > best_area {
            best_area = area;
            best_pts = pts;
        }
    }
    let area_frac = best_area as f32 / (w * h) as f32;
    if best_pts.len() < 8 || area_frac < 0.05 {
        return None;
    }

    let hull = convex_hull(&best_pts);
    let quad_small = polygon_to_quad(&hull, area_frac, w, h)?;
    let back = |p: P| P::new(p.x / scale, p.y / scale);
    let quad = Quad::new(
        back(quad_small.tl),
        back(quad_small.tr),
        back(quad_small.br),
        back(quad_small.bl),
    );
    // Punteggio: area credibile e forma convessa; la sottrazione è di per sé
    // molto affidabile, quindi si parte da una base alta.
    let score = (0.70 + 0.25 * area_frac.min(1.0)).clamp(0.0, 0.98);
    Some(Detection {
        quad,
        confidence: score,
        method: Method::Background,
    })
}

/// Approssima un contorno convesso a quattro vertici (Douglas-Peucker adattivo).
fn polygon_to_quad(hull: &[P], area_frac: f32, w: usize, h: usize) -> Option<Quad> {
    if hull.len() < 4 {
        return None;
    }
    let mut closed = hull.to_vec();
    closed.push(hull[0]);
    let perimeter: f32 = (0..hull.len())
        .map(|i| hull[i].dist(hull[(i + 1) % hull.len()]))
        .sum();
    let mut eps = perimeter * 0.006;
    for _ in 0..12 {
        let approx = simplify_polyline(&closed, eps);
        let unique = approx.len().saturating_sub(1);
        if unique == 4 {
            let q = Quad::from_unordered([approx[0], approx[1], approx[2], approx[3]]);
            if q.is_convex() && q.area() > 0.05 * (w * h) as f32 {
                return Some(q);
            }
        }
        if unique < 4 {
            break;
        }
        eps *= 1.4;
    }
    let rect = min_area_rect(hull);
    let q = Quad::from_unordered(rect);
    if q.is_convex() && area_frac > 0.05 {
        Some(q)
    } else {
        None
    }
}

''' + anchor
assert anchor in t
t = t.replace(anchor, fn, 1)

# Metodo nuovo nell'enum e nella stringa.
t = t.replace("""    TextRegion,
    Paper,
    None,""", """    TextRegion,
    Paper,
    Background,
    None,""", 1)
t = t.replace("""            Method::Paper => "paper",""",
              """            Method::Paper => "paper",
            Method::Background => "background",""", 1)
D.write_text(t, encoding="utf-8", newline="\n")
print("detect: background")

# ------------------------------------------------- pipeline con quad esterno
P = pathlib.Path("crates/scannio-vision/src/pipeline.rs")
t = P.read_text(encoding="utf-8")

old_sig = """pub fn process_page(src: &Rgb, params: &ProcessParams) -> PageResult {
    let t_all = std::time::Instant::now();"""
new_sig = """pub fn process_page(src: &Rgb, params: &ProcessParams) -> PageResult {
    process_page_with_quad(src, params, None)
}

/// Come [`process_page`], ma con il quadrilatero del foglio già noto
/// (tipicamente dal rilevamento per sottrazione dello sfondo).
pub fn process_page_with_quad(
    src: &Rgb,
    params: &ProcessParams,
    known_quad: Option<Quad>,
) -> PageResult {
    let t_all = std::time::Instant::now();"""
assert old_sig in t
t = t.replace(old_sig, new_sig, 1)

old_det = """    let t_stage = std::time::Instant::now();
    let mut quad = None;
    if params.crop != CropMode::None {
        if let Some(det) ="""
new_det = """    let t_stage = std::time::Instant::now();
    let mut quad = known_quad;
    if params.crop != CropMode::None && quad.is_none() {
        if let Some(det) ="""
assert old_det in t
t = t.replace(old_det, new_det, 1)

# Se il quad è noto, salta anche il secondo passaggio di ricerca.
t = t.replace(
    """    if params.crop == CropMode::Auto {
        // Analisi a bassa risoluzione: il rilevamento non ha bisogno degli 8 MP.""",
    """    if params.crop == CropMode::Auto && known_quad.is_none() {
        // Analisi a bassa risoluzione: il rilevamento non ha bisogno degli 8 MP.""",
    1,
)
P.write_text(t, encoding="utf-8", newline="\n")
print("pipeline: quad esterno")

# ------------------------------------------------------------------- lib.rs
L = pathlib.Path("crates/scannio-vision/src/lib.rs")
t = L.read_text(encoding="utf-8")
t = t.replace(
    "pub use detect::{detect_page, DetectConfig, Detection, Method};",
    "pub use detect::{detect_page, detect_with_background, DetectConfig, Detection, Method};",
    1,
)
t = t.replace(
    "pub use pipeline::{process_page, PageResult};",
    "pub use pipeline::{process_page, process_page_with_quad, PageResult};",
    1,
)
L.write_text(t, encoding="utf-8", newline="\n")
print("vision: export")
