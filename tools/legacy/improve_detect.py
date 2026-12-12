"""Migliora il rilevamento per pagine a basso contrasto e corregge l'orientamento."""

import pathlib

D = pathlib.Path("crates/scannio-vision/src")

def patch(name: str, old: str, new: str, must: bool = True) -> None:
    p = D / name
    t = p.read_text(encoding="utf-8")
    if old not in t:
        if must:
            print(f"{name}: NON TROVATO -> {old[:70]!r}")
        return
    p.write_text(t.replace(old, new, 1), encoding="utf-8", newline="\n")
    print(f"{name}: ok")


# 1. Soglia bordi più permissiva: su carta bianca su piano chiaro i bordi del
#    foglio sono più deboli dei bordi del testo.
patch(
    "detect.rs",
    """    let high = percentile_f32(&mag, 97.0).max(55.0);
    let low = high * 0.42;""",
    """    let high = percentile_f32(&mag, 92.0).max(38.0);
    let low = high * 0.45;""",
)

# 2. Nuova ipotesi: regione del testo (bbox dei caratteri, espansa).
patch(
    "detect.rs",
    """#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Hough,
    Region,
    None,
}""",
    """#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Hough,
    Region,
    TextRegion,
    None,
}""",
)
patch(
    "detect.rs",
    """            Method::Hough => "hough",
            Method::Region => "region",
            Method::None => "none",""",
    """            Method::Hough => "hough",
            Method::Region => "region",
            Method::TextRegion => "text_region",
            Method::None => "none",""",
)

patch(
    "detect.rs",
    "use crate::lines::{fit_line_ransac, hough_peaks, line_coverage, Line};",
    "use crate::lines::{fit_line_ransac, hough_peaks, line_coverage, Line};\nuse crate::{binarize, illum};",
)

patch(
    "detect.rs",
    """    if let Some(q) = region_candidate(&maps.thick, w, h, 6.0) {
        consider(q, Method::Region);
    }""",
    """    if let Some(q) = region_candidate(&maps.thick, w, h, 6.0) {
        consider(q, Method::Region);
    }
    if let Some(q) = text_region_candidate(&work) {
        consider(q, Method::TextRegion);
    }""",
)

# Funzione nuova, inserita prima della sezione "Punteggio".
marker = """// ---------------------------------------------------------------------------
// Punteggio
// ---------------------------------------------------------------------------"""
new_fn = """// ---------------------------------------------------------------------------
// Ipotesi "regione del testo"
// ---------------------------------------------------------------------------

/// Rettangolo che racchiude i caratteri, espanso per includere i margini.
///
/// È il ripiego quando il foglio non ha bordi contrastati (carta bianca su
/// piano chiaro): il contenuto utile è comunque il testo, e il ritaglio sui
/// caratteri evita di includere la scrivania.
fn text_region_candidate(work: &Gray) -> Option<Quad> {
    let flat = illum::flatten(work, 1.0);
    let bin = binarize::binarize_auto(&flat, 0.03);
    let (w, h) = (bin.w, bin.h);
    let mut minx = w;
    let mut miny = h;
    let mut maxx = 0usize;
    let mut maxy = 0usize;
    let mut seen = vec![false; w * h];
    let mut queue: Vec<usize> = Vec::new();
    let mut found = 0usize;
    for start in 0..w * h {
        if seen[start] || bin.data[start] != 0 {
            continue;
        }
        queue.clear();
        queue.push(start);
        seen[start] = true;
        let mut cx0 = w;
        let mut cy0 = h;
        let mut cx1 = 0usize;
        let mut cy1 = 0usize;
        let mut count = 0usize;
        let mut head = 0;
        while head < queue.len() {
            let idx = queue[head];
            head += 1;
            let x = idx % w;
            let y = idx / w;
            cx0 = cx0.min(x);
            cx1 = cx1.max(x);
            cy0 = cy0.min(y);
            cy1 = cy1.max(y);
            count += 1;
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if !seen[j] && bin.data[j] == 0 {
                        seen[j] = true;
                        queue.push(j);
                    }
                }
            }
        }
        let cw = cx1 - cx0 + 1;
        let ch = cy1 - cy0 + 1;
        // Forma compatibile con un carattere o una parola.
        let plausible = count >= 8 && ch >= 3 && ch <= h / 5 && cw <= w / 2;
        if plausible {
            minx = minx.min(cx0);
            miny = miny.min(cy0);
            maxx = maxx.max(cx1);
            maxy = maxy.max(cy1);
            found += 1;
        }
    }
    if found < 12 {
        return None;
    }
    let bw = (maxx - minx) as f32;
    let bh = (maxy - miny) as f32;
    if bw < w as f32 * 0.25 || bh < h as f32 * 0.2 {
        return None;
    }
    // Margine tipico attorno al testo (circa il 5% del blocco).
    let pad_x = (bw * 0.06).max(4.0);
    let pad_y = (bh * 0.06).max(4.0);
    let x0 = (minx as f32 - pad_x).clamp(0.0, w as f32 - 1.0);
    let y0 = (miny as f32 - pad_y).clamp(0.0, h as f32 - 1.0);
    let x1 = (maxx as f32 + pad_x).clamp(0.0, w as f32 - 1.0);
    let y1 = (maxy as f32 + pad_y).clamp(0.0, h as f32 - 1.0);
    Some(Quad::new(
        P::new(x0, y0),
        P::new(x1, y0),
        P::new(x1, y1),
        P::new(x0, y1),
    ))
}

// ---------------------------------------------------------------------------
// Punteggio
// ---------------------------------------------------------------------------"""
patch("detect.rs", marker, new_fn)

# 3. Orientamento: la confidenza non può essere zero quando 0° e 180° pareggiano.
patch(
    "orient.rs",
    """pub struct OrientationEstimate {
    /// Rotazioni di 90° in senso orario da applicare per raddrizzare.
    pub quarters: u8,
    pub confidence: f32,
}""",
    """pub struct OrientationEstimate {
    /// Rotazioni di 90° in senso orario da applicare per raddrizzare.
    pub quarters: u8,
    pub confidence: f32,
    /// Forza dell'evidenza sulla linea di base (0..1): distingue 0° da 180°.
    pub baseline_strength: f32,
}""",
)
patch(
    "orient.rs",
    """    let confidence = ((scores[best] - second) / scores[best].max(1e-9)).clamp(0.0, 1.0);

    // 0 e 180 (così come 90 e 270) hanno lo stesso profilo: decide la linea di base.
    let rotated = rotate90_gray(&bin, best as u8);
    let quarters = if baseline_score(&rotated) >= 0.0 {
        best as u8
    } else {
        (best as u8 + 2) % 4
    };

    OrientationEstimate {
        quarters,
        confidence,
    }""",
    """    let mut confidence = ((scores[best] - second) / scores[best].max(1e-9)).clamp(0.0, 1.0);

    // 0 e 180 (così come 90 e 270) hanno lo stesso profilo: decide la linea di base.
    let rotated = rotate90_gray(&bin, best as u8);
    let baseline = baseline_score(&rotated);
    let quarters = if baseline >= 0.0 {
        best as u8
    } else {
        (best as u8 + 2) % 4
    };
    // L'evidenza della linea di base è l'unico segnale che distingue 0° da 180°:
    // se è forte, la stima è affidabile anche se i profili sono in pareggio.
    let baseline_strength = (baseline.abs() / 0.02).clamp(0.0, 1.0);
    confidence = confidence.max(baseline_strength * 0.9);

    OrientationEstimate {
        quarters,
        confidence,
        baseline_strength,
    }""",
)
