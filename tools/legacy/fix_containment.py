"""Contenimento come penalità e candidato testo basato sul medesimo bbox."""

import pathlib
import re

p = pathlib.Path("crates/scannio-vision/src/detect.rs")
t = p.read_text(encoding="utf-8")


def rep(old: str, new: str) -> None:
    global t
    assert old in t, old[:90]
    t = t.replace(old, new, 1)


# 1. Il contenimento diventa un fattore di penalità.
rep(
    """        // Il documento contiene il proprio testo: un quadrilatero che taglia
        // il blocco di inchiostro è un falso positivo (tipico: una colonna di
        // testo scambiata per un foglio).
        if let Some((bx0, by0, bx1, by1)) = ink {
            let grown = grow_quad(&q, 0.04);
            let poly = grown.poly();
            let corners = [
                P::new(bx0, by0),
                P::new(bx1, by0),
                P::new(bx1, by1),
                P::new(bx0, by1),
            ];
            if corners.iter().any(|c| !point_in_poly(&poly, *c)) {
                return;
            }
        }
        let score = score_quad(&q, &maps, &work, cfg);""",
    """        // Il documento contiene il proprio testo: un quadrilatero che taglia
        // il blocco di inchiostro è quasi certamente una colonna di testo
        // scambiata per un foglio, non un foglio. Non si scarta del tutto
        // (ci sono documenti con contenuto a filo del bordo), ma pesa poco.
        let mut containment = 1.0f32;
        if let Some((bx0, by0, bx1, by1)) = ink {
            let grown = grow_quad(&q, 0.05);
            let poly = grown.poly();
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
        let score = score_quad(&q, &maps, &work, cfg) * containment;""",
)

# 2. Il candidato "regione del testo" usa lo stesso bbox del vincolo.
start = t.index("fn text_region_candidate(work: &Gray) -> Option<Quad> {")
end = t.index("\n// ---------------------------------------------------------------------------\n// Punteggio", start)
new_fn = """fn text_region_candidate(work: &Gray) -> Option<Quad> {
    let (x0, y0, x1, y1) = ink_bbox(work)?;
    let bw = x1 - x0;
    let bh = y1 - y0;
    if bw < work.w as f32 * 0.2 || bh < work.h as f32 * 0.15 {
        return None;
    }
    // Margine tipico attorno al testo (circa il 5% del blocco).
    let pad_x = (bw * 0.05).max(4.0);
    let pad_y = (bh * 0.05).max(4.0);
    let x0 = (x0 - pad_x).clamp(0.0, work.w as f32 - 1.0);
    let y0 = (y0 - pad_y).clamp(0.0, work.h as f32 - 1.0);
    let x1 = (x1 + pad_x).clamp(0.0, work.w as f32 - 1.0);
    let y1 = (y1 + pad_y).clamp(0.0, work.h as f32 - 1.0);
    Some(Quad::new(
        P::new(x0, y0),
        P::new(x1, y0),
        P::new(x1, y1),
        P::new(x0, y1),
    ))
}
"""
t = t[:start] + new_fn + t[end:]

# 3. `illum`/`binarize` restano usati da ink_bbox; rimuove import inutilizzati solo se serve.
p.write_text(t, encoding="utf-8", newline="\n")
print("ok")
