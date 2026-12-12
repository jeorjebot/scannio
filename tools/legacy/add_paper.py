"""Ipotesi 'carta chiara': il foglio è la regione più luminosa e compatta."""

import pathlib

p = pathlib.Path("crates/scannio-vision/src/detect.rs")
t = p.read_text(encoding="utf-8")


def rep(old: str, new: str) -> None:
    global t
    assert old in t, old[:90]
    t = t.replace(old, new, 1)


rep("""pub enum Method {
    Hough,
    Region,
    TextRegion,
    None,
}""", """pub enum Method {
    Hough,
    Region,
    TextRegion,
    Paper,
    None,
}""")
rep("""            Method::TextRegion => "text_region",""",
    """            Method::TextRegion => "text_region",
            Method::Paper => "paper",""")

# La nuova ipotesi ha un punteggio proprio (non basato sui bordi).
rep("""    log::debug!("inchiostro: {:?}", ink);""",
    """    if let Some((q, prior)) = bright_paper_candidate(&work) {
        if q.area() / (w * h) as f32 >= 0.12 {
            log::debug!("candidato Paper: prior={prior:.2} area={:.3}", q.area() / (w * h) as f32);
            if best.as_ref().map(|b| prior > b.confidence).unwrap_or(true) {
                best = Some(Detection {
                    quad: q,
                    confidence: prior,
                    method: Method::Paper,
                });
            }
        }
    }
    log::debug!("inchiostro: {:?}", ink);""")

# Funzione nuova, prima della sezione punteggio.
rep("""// ---------------------------------------------------------------------------
// Punteggio
// ---------------------------------------------------------------------------""",
    """// ---------------------------------------------------------------------------
// Ipotesi "carta chiara"
// ---------------------------------------------------------------------------

/// Il foglio è la regione più luminosa e compatta dell'inquadratura.
///
/// Su un desk scanner il foglio bianco è quasi sempre l'oggetto più chiaro:
/// questa ipotesi funziona anche quando i bordi sono a basso contrasto, caso in
/// cui Hough e regioni chiuse falliscono. Non usa i bordi, quindi ha un
/// punteggio a priori corretto solo dalla plausibilità geometrica.
fn bright_paper_candidate(work: &Gray) -> Option<(Quad, f32)> {
    let (w, h) = (work.w, work.h);
    let white = scannio_core::image::percentile(work, 97.0) as f32;
    if white < 140.0 {
        // Scena scura: la carta non è l'elemento più chiaro, ipotesi non valida.
        return None;
    }
    let thr = (white - 30.0).clamp(40.0, 250.0);
    let mut mask = Gray::new(w, h, 0);
    for i in 0..w * h {
        if work.data[i] as f32 >= thr {
            mask.data[i] = 255;
        }
    }
    // Chiusura: unisce i caratteri al fondo pagina.
    let closed = scannio_core::image::erode(&scannio_core::image::dilate(&mask, 3), 3);

    let mut seen = vec![false; w * h];
    let mut best_area = 0usize;
    let mut bx0 = 0usize;
    let mut by0 = 0usize;
    let mut bx1 = 0usize;
    let mut by1 = 0usize;
    let mut queue: Vec<usize> = Vec::new();
    for start in 0..w * h {
        if seen[start] || closed.data[start] == 0 {
            continue;
        }
        queue.clear();
        queue.push(start);
        seen[start] = true;
        let mut area = 0usize;
        let mut x0 = w;
        let mut y0 = h;
        let mut x1 = 0usize;
        let mut y1 = 0usize;
        let mut head = 0;
        while head < queue.len() {
            let idx = queue[head];
            head += 1;
            let x = idx % w;
            let y = idx / w;
            area += 1;
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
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
            bx0 = x0;
            by0 = y0;
            bx1 = x1;
            by1 = y1;
        }
    }
    if best_area < (w * h) / 12 {
        return None;
    }
    let bw = (bx1 - bx0) as f32;
    let bh = (by1 - by0) as f32;
    if bw < w as f32 * 0.25 || bh < h as f32 * 0.25 {
        return None;
    }
    // Rapporto di riempimento: un foglio è un blocco pieno, non una macchia.
    let fill = best_area as f32 / (bw * bh).max(1.0);
    if fill < 0.45 {
        return None;
    }
    let area_frac = (bw * bh) / (w * h) as f32;
    let prior = (0.45 + 0.35 * fill + 0.15 * area_frac.min(1.0)).clamp(0.0, 0.95);
    // Piccolo margine: il bordo del foglio è leggermente più scuro del centro.
    let pad = (bw.min(bh) * 0.01).max(2.0);
    let q = Quad::new(
        P::new((bx0 as f32 - pad).max(0.0), (by0 as f32 - pad).max(0.0)),
        P::new((bx1 as f32 + pad).min(w as f32 - 1.0), (by0 as f32 - pad).max(0.0)),
        P::new((bx1 as f32 + pad).min(w as f32 - 1.0), (by1 as f32 + pad).min(h as f32 - 1.0)),
        P::new((bx0 as f32 - pad).max(0.0), (by1 as f32 + pad).min(h as f32 - 1.0)),
    );
    Some((q, prior))
}

// ---------------------------------------------------------------------------
// Punteggio
// ---------------------------------------------------------------------------""")

p.write_text(t, encoding="utf-8", newline="\n")
print("paper hypothesis ok")
