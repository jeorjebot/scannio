"""Ipotesi carta: quadrilatero reale dal contorno, non rettangolo assi-allineato."""

import pathlib

p = pathlib.Path("crates/scannio-vision/src/detect.rs")
t = p.read_text(encoding="utf-8")


def rep(old: str, new: str) -> None:
    global t
    assert old in t, old[:90]
    t = t.replace(old, new, 1)


# 1. Nel ciclo delle componenti raccogli anche i punti del contorno.
rep(
    """        let mut area = 0usize;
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
            area += 1;""",
    """        let mut area = 0usize;
        let mut x0 = w;
        let mut y0 = h;
        let mut x1 = 0usize;
        let mut y1 = 0usize;
        let mut pts: Vec<P> = Vec::new();
        let mut head = 0;
        while head < queue.len() {
            let idx = queue[head];
            head += 1;
            let x = idx % w;
            let y = idx / w;
            area += 1;
            if area % 5 == 0 {
                pts.push(P::new(x as f32, y as f32));
            }""",
)

# 2. Memorizza i punti della componente migliore.
rep(
    """        if area > best_area {
            best_area = area;
            bx0 = x0;
            by0 = y0;
            bx1 = x1;
            by1 = y1;
        }""",
    """        if area > best_area {
            best_area = area;
            bx0 = x0;
            by0 = y0;
            bx1 = x1;
            by1 = y1;
            best_pts = pts;
        }""",
)
rep(
    """    let mut best_area = 0usize;
    let mut bx0 = 0usize;
    let mut by0 = 0usize;
    let mut bx1 = 0usize;
    let mut by1 = 0usize;""",
    """    let mut best_area = 0usize;
    let mut bx0 = 0usize;
    let mut by0 = 0usize;
    let mut bx1 = 0usize;
    let mut by1 = 0usize;
    let mut best_pts: Vec<P> = Vec::new();""",
)

# 3. Sostituisce il rettangolo con il quadrilatero approssimato dal contorno.
rep(
    """    let area_frac = (bw * bh) / (w * h) as f32;
    let prior = (0.45 + 0.35 * fill + 0.15 * area_frac.min(1.0)).clamp(0.0, 0.95);
    // Piccolo margine: il bordo del foglio è leggermente più scuro del centro.
    let pad = (bw.min(bh) * 0.01).max(2.0);
    let q = Quad::new(
        P::new((bx0 as f32 - pad).max(0.0), (by0 as f32 - pad).max(0.0)),
        P::new((bx1 as f32 + pad).min(w as f32 - 1.0), (by0 as f32 - pad).max(0.0)),
        P::new((bx1 as f32 + pad).min(w as f32 - 1.0), (by1 as f32 + pad).min(h as f32 - 1.0)),
        P::new((bx0 as f32 - pad).max(0.0), (by1 as f32 + pad).min(h as f32 - 1.0)),
    );
    Some((q, prior))""",
    """    let area_frac = (bw * bh) / (w * h) as f32;
    let prior = (0.45 + 0.35 * fill + 0.15 * area_frac.min(1.0)).clamp(0.0, 0.95);
    let pad = (bw.min(bh) * 0.01).max(2.0);
    let padded = |p: P| {
        P::new(
            (p.x - pad).clamp(0.0, w as f32 - 1.0),
            (p.y - pad).clamp(0.0, h as f32 - 1.0),
        )
    };

    // Il quadrilatero viene approssimato dal contorno della regione: un foglio
    // fotografato è un quadrilatero, non un rettangolo allineato agli assi.
    // L'approssimazione poligonale (Douglas-Peucker) recupera i quattro angoli
    // e quindi corregge anche la prospettiva, non solo il ritaglio.
    let hull = convex_hull(&best_pts);
    if hull.len() >= 4 {
        let mut closed = hull.clone();
        closed.push(hull[0]);
        let perimeter: f32 = (0..hull.len())
            .map(|i| hull[i].dist(hull[(i + 1) % hull.len()]))
            .sum();
        let mut eps = perimeter * 0.008;
        for _ in 0..10 {
            let approx = simplify_polyline(&closed, eps);
            // Il poligono chiuso restituisce il primo punto anche in coda.
            let unique = approx.len().saturating_sub(1);
            if unique == 4 {
                let q = Quad::from_unordered([approx[0], approx[1], approx[2], approx[3]]);
                if q.is_convex() && q.area() > (bw * bh) * 0.75 {
                    return Some((Quad::new(padded(q.tl), padded(q.tr), padded(q.br), padded(q.bl)), prior));
                }
            }
            if unique < 4 {
                break;
            }
            eps *= 1.5;
        }
    }

    let q = Quad::new(
        P::new((bx0 as f32 - pad).max(0.0), (by0 as f32 - pad).max(0.0)),
        P::new((bx1 as f32 + pad).min(w as f32 - 1.0), (by0 as f32 - pad).max(0.0)),
        P::new((bx1 as f32 + pad).min(w as f32 - 1.0), (by1 as f32 + pad).min(h as f32 - 1.0)),
        P::new((bx0 as f32 - pad).max(0.0), (by1 as f32 + pad).min(h as f32 - 1.0)),
    );
    Some((q, prior))""",
)

p.write_text(t, encoding="utf-8", newline="\n")
print("paper quad approx ok")
