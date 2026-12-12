"""Rilevamento: punteggio a contrasto orientato, candidati carta a più soglie."""
import pathlib

p = pathlib.Path(__file__).resolve().parent.parent / "crates" / "scannio-vision" / "src" / "detect.rs"
t = p.read_text(encoding="utf-8")


def rep(old, new):
    global t
    assert old in t, old[:80]
    t = t.replace(old, new, 1)


def cut(start, end, new):
    global t
    a = t.index(start)
    b = t.index(end, a)
    t = t[:a] + new + t[b:]


rep("use scannio_core::image::{dilate, downscale_to, gaussian_blur, median3, sobel, Gray};",
    "use rayon::prelude::*;\nuse scannio_core::image::{bilinear_gray, dilate, downscale_to, gaussian_blur, median3, sobel, Gray};")
rep("            max_side: 800,", "            max_side: 640,")

cut("    let ink = ink_bbox(&work);", "    let det = best?;", '''    let ink = ink_bbox(&work);
    log::debug!("inchiostro: {:?}", ink);

    // Tutte le ipotesi passano dallo stesso punteggio: nessuna scorciatoia
    // con priorità fissa, così vince chi ha davvero un bordo carta/sfondo.
    let mut cands: Vec<(Quad, Method)> = hough_candidates(&maps, w, h, cfg)
        .into_iter()
        .map(|q| (q, Method::Hough))
        .collect();
    if let Some(q) = region_candidate(&maps.thick, w, h, 6.0) {
        cands.push((q, Method::Region));
    }
    if let Some(q) = ink.and_then(|b| text_region_candidate(&work, b)) {
        cands.push((q, Method::TextRegion));
    }
    // La carta è la regione chiara: si provano più soglie fra Otsu e il
    // bianco, perché una scrivania chiara si fonde col foglio a soglia bassa.
    let white = scannio_core::image::percentile(&work, 97.0) as f32;
    let otsu = scannio_core::image::otsu_threshold(&work) as f32;
    if white >= 140.0 {
        let lo = otsu.min(white - 40.0).max(40.0);
        let hi = white - 10.0;
        for i in 0..6 {
            let thr = lo + (hi - lo) * i as f32 / 5.0;
            if let Some(q) = bright_candidate_at(&work, thr) {
                cands.push((q, Method::Paper));
            }
        }
    }

    let scored: Vec<(f32, Quad, Method)> = cands
        .par_iter()
        .filter_map(|&(q, method)| {
            if !q.is_convex() {
                return None;
            }
            let area_frac = q.area() / (w * h) as f32;
            if area_frac < cfg.min_area_frac || area_frac > cfg.max_area_frac {
                return None;
            }
            // Il documento contiene il proprio testo: un quadrilatero che
            // taglia il blocco di inchiostro pesa poco.
            let mut containment = 1.0f32;
            if let Some((bx0, by0, bx1, by1)) = ink {
                let poly = grow_quad(&q, 0.05).poly();
                let corners = [
                    P::new(bx0, by0),
                    P::new(bx1, by0),
                    P::new(bx1, by1),
                    P::new(bx0, by1),
                ];
                let inside = corners.iter().filter(|c| point_in_poly(&poly, **c)).count();
                containment = match inside {
                    4 => 1.0,
                    3 => 0.75,
                    2 => 0.45,
                    _ => 0.2,
                };
            }
            Some((score_quad(&q, &work, cfg) * containment, q, method))
        })
        .collect();
    let mut best: Option<Detection> = None;
    for (score, q, method) in scored {
        log::debug!("candidato {method:?}: score={score:.3} area={:.3}", q.area() / (w * h) as f32);
        if best.as_ref().map(|b| score > b.confidence).unwrap_or(true) {
            best = Some(Detection { quad: q, confidence: score, method });
        }
    }

''')

rep('''fn text_region_candidate(work: &Gray) -> Option<Quad> {
    let (x0, y0, x1, y1) = ink_bbox(work)?;''', '''fn text_region_candidate(work: &Gray, ink: (f32, f32, f32, f32)) -> Option<Quad> {
    let (x0, y0, x1, y1) = ink;''')

rep('''pub fn paper_quad(gray: &Gray) -> Option<Quad> {
    bright_paper_candidate(gray).map(|(q, _)| q)
}''', '''pub fn paper_quad(gray: &Gray) -> Option<Quad> {
    let white = scannio_core::image::percentile(gray, 97.0) as f32;
    if white < 140.0 {
        return None;
    }
    bright_candidate_at(gray, (white - 30.0).clamp(40.0, 250.0))
}''')

rep('''fn bright_paper_candidate(work: &Gray) -> Option<(Quad, f32)> {
    let (w, h) = (work.w, work.h);
    let white = scannio_core::image::percentile(work, 97.0) as f32;
    if white < 140.0 {
        // Scena scura: la carta non è l'elemento più chiaro, ipotesi non valida.
        return None;
    }
    let thr = (white - 30.0).clamp(40.0, 250.0);''', '''fn bright_candidate_at(work: &Gray, thr: f32) -> Option<Quad> {
    let (w, h) = (work.w, work.h);''')
rep('''    let area_frac = (bw * bh) / (w * h) as f32;
    let prior = (0.45 + 0.35 * fill + 0.15 * area_frac.min(1.0)).clamp(0.0, 0.95);
    let pad''', '''    let pad''')
rep("return Some((Quad::new(padded(q.tl), padded(q.tr), padded(q.br), padded(q.bl)), prior));",
    "return Some(Quad::new(padded(q.tl), padded(q.tr), padded(q.br), padded(q.bl)));")
rep('''        P::new((bx0 as f32 - pad).max(0.0), (by1 as f32 + pad).min(h as f32 - 1.0)),
    );
    Some((q, prior))''', '''        P::new((bx0 as f32 - pad).max(0.0), (by1 as f32 + pad).min(h as f32 - 1.0)),
    );
    Some(q)''')

cut("fn score_quad(", "fn perimeter_support(", '''/// Punteggio di un quadrilatero sull'immagine di lavoro (sfocata).
///
/// Il termine principale è il **contrasto orientato**: lungo ogni lato si
/// confronta la luminanza appena dentro e appena fuori. Il bordo di un foglio
/// ha un salto con segno costante per tutta la lunghezza; un lato che taglia
/// la carta (dentro ≈ fuori) o che passa sulla scrivania no. È molto più
/// selettivo della sola copertura dei bordi, che premia anche righe di testo,
/// tabelle e cavi.
fn score_quad(q: &Quad, img: &Gray, cfg: &DetectConfig) -> f32 {
    let (w, h) = (img.w as f32, img.h as f32);
    let area_frac = q.area() / (w * h);
    let c = q.center();
    // Per lato: (positivi, negativi, validi, campioni).
    let mut stats = [(0u32, 0u32, 0u32, 0u32); 4];
    let mut sum_diff = 0f32;
    let inside_img = |p: P| p.x >= 1.0 && p.y >= 1.0 && p.x < w - 2.0 && p.y < h - 2.0;
    for (i, (a, b)) in q.edges().iter().enumerate() {
        let d = b.sub(*a);
        let len = d.norm();
        if len < 8.0 {
            return 0.0;
        }
        let mut n = P::new(-d.y / len, d.x / len);
        if n.dot(a.lerp(*b, 0.5).sub(c)) < 0.0 {
            n = n.mul(-1.0);
        }
        let off = 3.0f32.max(w.max(h) * 0.005);
        let samples = (len / 3.0).clamp(12.0, 160.0) as usize;
        let st = &mut stats[i];
        for s in 0..samples {
            let t = 0.08 + 0.84 * (s as f32 + 0.5) / samples as f32;
            let p = a.lerp(*b, t);
            let (pi, po) = (p.sub(n.mul(off)), p.add(n.mul(off)));
            st.3 += 1;
            if !inside_img(pi) || !inside_img(po) {
                continue;
            }
            let diff = bilinear_gray(img, pi.x, pi.y, 0) as f32 - bilinear_gray(img, po.x, po.y, 0) as f32;
            st.2 += 1;
            sum_diff += diff;
            if diff > 10.0 {
                st.0 += 1;
            } else if diff < -10.0 {
                st.1 += 1;
            }
        }
    }
    // Polarità: di solito la carta è più chiara del piano, ma si accetta
    // anche il caso opposto purché coerente su tutti i lati.
    let pos: u32 = stats.iter().map(|s| s.0).sum();
    let neg: u32 = stats.iter().map(|s| s.1).sum();
    let valid: u32 = stats.iter().map(|s| s.2).sum();
    let mut supports = [0f32; 4];
    for (i, s) in stats.iter().enumerate() {
        supports[i] = if s.2 * 10 < s.3 * 3 {
            // Lato quasi tutto fuori inquadratura: evidenza neutra.
            0.4
        } else {
            (if pos >= neg { s.0 } else { s.1 }) as f32 / s.2 as f32
        };
    }
    let mean = supports.iter().sum::<f32>() / 4.0;
    let min = supports.iter().copied().fold(1.0f32, f32::min);
    let edge = 0.7 * mean + 0.3 * min;
    let contrast = if valid > 0 {
        ((sum_diff / valid as f32).abs() / 40.0).clamp(0.0, 1.0)
    } else {
        0.0
    };

    // Forma: angoli vicini a 90°, proporzioni plausibili, area.
    let corners = q.corners();
    let mut angle_score = 0.0f32;
    for i in 0..4 {
        let a = corners[(i + 3) % 4].sub(corners[i]);
        let b = corners[(i + 1) % 4].sub(corners[i]);
        let mut ang = a.dot(b).atan2(a.cross(b).abs()).to_degrees();
        if ang < 0.0 {
            ang += 180.0;
        }
        angle_score += (1.0 - ((ang - 90.0).abs() / 22.0)).clamp(0.0, 1.0);
    }
    angle_score /= 4.0;
    let (qw, qh) = q.size_estimate();
    let aspect = (qw / qh.max(1.0)).clamp(0.05, 20.0);
    let aspect_score = if (0.4..=2.5).contains(&aspect) { 1.0 } else { 0.4 };
    let t = (area_frac - cfg.min_area_frac) / (0.9 - cfg.min_area_frac).max(0.01);
    let area_score = 0.6 + 0.4 * t.clamp(0.0, 1.0);

    (0.6 * edge + 0.15 * contrast + 0.1 * angle_score + 0.05 * aspect_score + 0.1 * area_score)
        .clamp(0.0, 1.0)
}

''')

cut("fn percentile_f32(", "fn hysteresis_mask(", '''fn percentile_f32(v: &[f32], p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    // Selezione in O(n) invece dell'ordinamento completo.
    let mut tmp: Vec<f32> = v.to_vec();
    let idx = (((p / 100.0) * (tmp.len() - 1) as f32).round() as usize).min(tmp.len() - 1);
    *tmp.select_nth_unstable_by(idx, |a, b| a.partial_cmp(b).unwrap()).1
}

''')
p.write_text(t, encoding="utf-8")
print("ok")
