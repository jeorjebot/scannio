"""Vincolo di contenimento: il foglio deve contenere tutto il testo."""

import pathlib

p = pathlib.Path("crates/scannio-vision/src/detect.rs")
t = p.read_text(encoding="utf-8")


def rep(old: str, new: str) -> None:
    global t
    assert old in t, old[:80]
    t = t.replace(old, new, 1)


# 1. Calcola una volta il riquadro dell'inchiostro e passalo al valutatore.
rep(
    """    let mut best: Option<Detection> = None;
    let mut consider = |q: Quad, method: Method| {
        if !q.is_convex() {
            return;
        }
        let area_frac = q.area() / (w * h) as f32;
        if area_frac < cfg.min_area_frac || area_frac > cfg.max_area_frac {
            return;
        }
        let score = score_quad(&q, &maps, &work, cfg);""",
    """    let ink = ink_bbox(&work);
    let mut best: Option<Detection> = None;
    let mut consider = |q: Quad, method: Method| {
        if !q.is_convex() {
            return;
        }
        let area_frac = q.area() / (w * h) as f32;
        if area_frac < cfg.min_area_frac || area_frac > cfg.max_area_frac {
            return;
        }
        // Il documento contiene il proprio testo: un quadrilatero che taglia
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
)

# 2. Funzioni di supporto.
rep(
    """// ---------------------------------------------------------------------------
// Ipotesi "regione del testo"
// ---------------------------------------------------------------------------""",
    """/// Ingrandisce il quadrilatero attorno al centro di `frac`.
fn grow_quad(q: &Quad, frac: f32) -> Quad {
    let c = q.center();
    let grow = |p: P| {
        let d = p.sub(c);
        c.add(d.mul(1.0 + frac))
    };
    Quad::new(grow(q.tl), grow(q.tr), grow(q.br), grow(q.bl))
}

/// Riquadro (in coordinate dell'immagine di lavoro) che racchiude l'inchiostro.
fn ink_bbox(work: &Gray) -> Option<(f32, f32, f32, f32)> {
    let flat = illum::flatten(work, 1.0);
    let bin = binarize::binarize_auto(&flat, 0.03);
    let (w, h) = (bin.w, bin.h);
    let mut minx = w;
    let mut miny = h;
    let mut maxx = 0usize;
    let mut maxy = 0usize;
    let mut found = 0usize;
    let mut seen = vec![false; w * h];
    let mut queue: Vec<usize> = Vec::new();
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
        // Scarta puntini e componenti enormi (bordi immagine, ombre).
        let cw = cx1 - cx0 + 1;
        let ch = cy1 - cy0 + 1;
        if count >= 8 && ch <= h * 2 / 3 && cw <= w * 3 / 4 {
            minx = minx.min(cx0);
            miny = miny.min(cy0);
            maxx = maxx.max(cx1);
            maxy = maxy.max(cy1);
            found += 1;
        }
    }
    if found < 8 {
        return None;
    }
    Some((
        minx as f32,
        miny as f32,
        maxx as f32,
        maxy as f32,
    ))
}

// ---------------------------------------------------------------------------
// Ipotesi "regione del testo"
// ---------------------------------------------------------------------------""",
)

p.write_text(t, encoding="utf-8", newline="\n")
print("detect containment ok")
