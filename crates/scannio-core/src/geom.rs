//! Geometria piana: punti, quadrilateri, inviluppi convessi, omografie.

use serde::{Deserialize, Serialize};

/// Punto 2D in coordinate immagine (pixel, origine in alto a sinistra).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct P {
    pub x: f32,
    pub y: f32,
}

impl P {
    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn dist(self, o: P) -> f32 {
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2)).sqrt()
    }

    #[inline]
    pub fn add(self, o: P) -> P {
        P::new(self.x + o.x, self.y + o.y)
    }

    #[inline]
    pub fn sub(self, o: P) -> P {
        P::new(self.x - o.x, self.y - o.y)
    }

    #[inline]
    pub fn mul(self, s: f32) -> P {
        P::new(self.x * s, self.y * s)
    }

    #[inline]
    pub fn dot(self, o: P) -> f32 {
        self.x * o.x + self.y * o.y
    }

    #[inline]
    pub fn cross(self, o: P) -> f32 {
        self.x * o.y - self.y * o.x
    }

    #[inline]
    pub fn norm(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    #[inline]
    pub fn normalized(self) -> P {
        let n = self.norm();
        if n > 1e-12 {
            P::new(self.x / n, self.y / n)
        } else {
            P::new(0.0, 0.0)
        }
    }

    #[inline]
    pub fn lerp(self, o: P, t: f32) -> P {
        P::new(self.x + (o.x - self.x) * t, self.y + (o.y - self.y) * t)
    }

    /// Ruota il vettore di `rad` radianti attorno all'origine.
    #[inline]
    pub fn rot(self, rad: f32) -> P {
        let (s, c) = rad.sin_cos();
        P::new(self.x * c - self.y * s, self.x * s + self.y * c)
    }
}

/// Quadrilatero con i vertici in ordine orario a partire dall'alto a sinistra.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quad {
    pub tl: P,
    pub tr: P,
    pub br: P,
    pub bl: P,
}

impl Quad {
    pub fn new(tl: P, tr: P, br: P, bl: P) -> Self {
        Self { tl, tr, br, bl }
    }

    /// Costruisce il quadrilatero da 4 punti in qualunque ordine.
    pub fn from_unordered(pts: [P; 4]) -> Self {
        let o = order_quad(pts);
        Self::new(o[0], o[1], o[2], o[3])
    }

    #[inline]
    pub fn corners(&self) -> [P; 4] {
        [self.tl, self.tr, self.br, self.bl]
    }

    #[inline]
    pub fn poly(&self) -> Vec<P> {
        self.corners().to_vec()
    }

    /// Area con la formula di Gauss (positiva per vertici orari in schermo).
    pub fn area(&self) -> f32 {
        let c = self.corners();
        let mut a = 0.0f32;
        for i in 0..4 {
            let p = c[i];
            let q = c[(i + 1) % 4];
            a += p.x * q.y - q.x * p.y;
        }
        (a * 0.5).abs()
    }

    pub fn perimeter(&self) -> f32 {
        let c = self.corners();
        (0..4).map(|i| c[i].dist(c[(i + 1) % 4])).sum()
    }

    pub fn center(&self) -> P {
        let c = self.corners();
        P::new(
            c.iter().map(|p| p.x).sum::<f32>() / 4.0,
            c.iter().map(|p| p.y).sum::<f32>() / 4.0,
        )
    }

    /// Lati come coppie (a, b): alto, destro, basso, sinistro.
    pub fn edges(&self) -> [(P, P); 4] {
        [
            (self.tl, self.tr),
            (self.tr, self.br),
            (self.br, self.bl),
            (self.bl, self.tl),
        ]
    }

    /// `true` se il quadrilatero è convesso e non degenere.
    pub fn is_convex(&self) -> bool {
        let c = self.corners();
        let mut sign = 0.0f32;
        for i in 0..4 {
            let a = c[(i + 1) % 4].sub(c[i]);
            let b = c[(i + 2) % 4].sub(c[(i + 1) % 4]);
            let z = a.cross(b);
            if z.abs() < 1e-6 {
                return false;
            }
            if sign == 0.0 {
                sign = z.signum();
            } else if z.signum() != sign {
                return false;
            }
        }
        self.area() > 16.0
    }

    /// Lati opposti medi: larghezza e altezza stimate.
    pub fn size_estimate(&self) -> (f32, f32) {
        let w = (self.tl.dist(self.tr) + self.bl.dist(self.br)) * 0.5;
        let h = (self.tl.dist(self.bl) + self.tr.dist(self.br)) * 0.5;
        (w, h)
    }

    /// Riordina un quadrilatero i cui punti siano comunque permutati.
    pub fn reordered(&self) -> Quad {
        Quad::from_unordered(self.corners())
    }
}

/// Ordina 4 punti in TL, TR, BR, BL (senso orario, area positiva).
///
/// L'ordinamento angolare attorno al baricentro è stabile anche per fogli
/// ruotati di oltre 45°, dove l'euristica "somma/differenza" delle coordinate
/// fallisce; il punto iniziale è quello più vicino all'angolo in alto a
/// sinistra.
pub fn order_quad(pts: [P; 4]) -> [P; 4] {
    let c = P::new(
        pts.iter().map(|p| p.x).sum::<f32>() / 4.0,
        pts.iter().map(|p| p.y).sum::<f32>() / 4.0,
    );
    let mut v: Vec<P> = pts.to_vec();
    v.sort_by(|a, b| {
        let aa = (a.y - c.y).atan2(a.x - c.x);
        let bb = (b.y - c.y).atan2(b.x - c.x);
        aa.partial_cmp(&bb).unwrap()
    });
    // Area con segno: in coordinate schermo (y verso il basso) l'ordine
    // orario produce area positiva.
    let signed_area: f32 = (0..4)
        .map(|i| {
            let p = v[i];
            let q = v[(i + 1) % 4];
            p.x * q.y - q.x * p.y
        })
        .sum::<f32>()
        * 0.5;
    if signed_area < 0.0 {
        v.reverse();
    }
    let start = (0..4)
        .min_by(|&i, &j| (v[i].x + v[i].y).partial_cmp(&(v[j].x + v[j].y)).unwrap())
        .unwrap();
    let mut out = [P::default(); 4];
    for k in 0..4 {
        out[k] = v[(start + k) % 4];
    }
    out
}

/// Inviluppo convesso (monotone chain). Restituisce i punti in senso orario.
pub fn convex_hull(points: &[P]) -> Vec<P> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut pts: Vec<P> = points.to_vec();
    pts.sort_by(|a, b| {
        a.x.partial_cmp(&b.x)
            .unwrap()
            .then(a.y.partial_cmp(&b.y).unwrap())
    });
    pts.dedup_by(|a, b| (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6);

    let cross = |o: P, a: P, b: P| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);

    let mut hull: Vec<P> = Vec::with_capacity(pts.len() * 2);
    for &p in &pts {
        while hull.len() >= 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
            hull.pop();
        }
        hull.push(p);
    }
    let lower = hull.len() + 1;
    for &p in pts.iter().rev() {
        while hull.len() >= lower && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
            hull.pop();
        }
        hull.push(p);
    }
    hull.pop();
    hull
}

/// Douglas-Peucker su una polilinea chiusa/aperta.
pub fn simplify_polyline(pts: &[P], eps: f32) -> Vec<P> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    fn rec(pts: &[P], eps: f32, out: &mut Vec<P>) {
        let a = pts[0];
        let b = pts[pts.len() - 1];
        let ab = b.sub(a);
        let len = ab.norm();
        let mut best = 0.0f32;
        let mut best_i = 0usize;
        for (i, p) in pts.iter().enumerate().take(pts.len() - 1).skip(1) {
            let d = if len < 1e-9 {
                p.dist(a)
            } else {
                (ab.cross(p.sub(a)) / len).abs()
            };
            if d > best {
                best = d;
                best_i = i;
            }
        }
        if best > eps {
            let (l, _rest) = pts.split_at(best_i);
            let mut left = l.to_vec();
            left.push(pts[best_i]);
            rec(&left, eps, out);
            rec(&pts[best_i..], eps, out);
        } else {
            out.push(a);
        }
    }
    let mut out = Vec::new();
    rec(pts, eps, &mut out);
    out.push(*pts.last().unwrap());
    out
}

/// Rettangolo minimo (rotating calipers approssimato) attorno a un inviluppo.
///
/// Restituisce i 4 vertici del rettangolo orientato di area minima.
pub fn min_area_rect(hull: &[P]) -> [P; 4] {
    if hull.len() < 3 {
        let mut minx = f32::MAX;
        let mut miny = f32::MAX;
        let mut maxx = f32::MIN;
        let mut maxy = f32::MIN;
        for p in hull {
            minx = minx.min(p.x);
            miny = miny.min(p.y);
            maxx = maxx.max(p.x);
            maxy = maxy.max(p.y);
        }
        return [
            P::new(minx, miny),
            P::new(maxx, miny),
            P::new(maxx, maxy),
            P::new(minx, maxy),
        ];
    }
    let mut best_area = f32::MAX;
    let mut best = [P::default(); 4];
    let n = hull.len();
    for i in 0..n {
        let a = hull[i];
        let b = hull[(i + 1) % n];
        let edge = b.sub(a);
        let len = edge.norm();
        if len < 1e-6 {
            continue;
        }
        let u = edge.mul(1.0 / len);
        let v = P::new(-u.y, u.x);
        let (mut minu, mut maxu, mut minv, mut maxv) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in hull {
            let d = p.sub(a);
            let pu = d.dot(u);
            let pv = d.dot(v);
            minu = minu.min(pu);
            maxu = maxu.max(pu);
            minv = minv.min(pv);
            maxv = maxv.max(pv);
        }
        let area = (maxu - minu) * (maxv - minv);
        if area < best_area {
            best_area = area;
            best = [
                a.add(u.mul(minu)).add(v.mul(minv)),
                a.add(u.mul(maxu)).add(v.mul(minv)),
                a.add(u.mul(maxu)).add(v.mul(maxv)),
                a.add(u.mul(minu)).add(v.mul(maxv)),
            ];
        }
    }
    best
}

/// Omografia 3x3 in coordinate omogenee (riga-major), applicata come
/// `p' = H * p` con normalizzazione della terza componente.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct H {
    pub m: [f64; 9],
}

impl Default for H {
    fn default() -> Self {
        Self::identity()
    }
}

impl H {
    pub const fn identity() -> Self {
        H {
            m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        }
    }

    pub fn from_rows(r0: [f64; 3], r1: [f64; 3], r2: [f64; 3]) -> Self {
        H {
            m: [r0[0], r0[1], r0[2], r1[0], r1[1], r1[2], r2[0], r2[1], r2[2]],
        }
    }

    /// Omografia che porta `src` (4 punti) in `dst` (4 punti).
    ///
    /// Risolve il sistema lineare 8x8 con eliminazione di Gauss: più stabile,
    /// per questi ordini di grandezza, della classica DLT con SVD.
    pub fn from_quad_to_quad(src: &[P; 4], dst: &[P; 4]) -> Option<H> {
        let mut a = [[0.0f64; 9]; 8];
        for i in 0..4 {
            let s = src[i];
            let d = dst[i];
            let (x, y) = (s.x as f64, s.y as f64);
            let (u, v) = (d.x as f64, d.y as f64);
            // u = (h0 x + h1 y + h2) / (h6 x + h7 y + 1)
            a[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
            a[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
        }
        // Gauss con pivoting parziale.
        for col in 0..8 {
            let mut piv = col;
            for r in col + 1..8 {
                if a[r][col].abs() > a[piv][col].abs() {
                    piv = r;
                }
            }
            if a[piv][col].abs() < 1e-12 {
                return None;
            }
            a.swap(col, piv);
            let pv = a[col][col];
            for c in col..9 {
                a[col][c] /= pv;
            }
            for r in 0..8 {
                if r != col {
                    let f = a[r][col];
                    if f.abs() > 0.0 {
                        for c in col..9 {
                            a[r][c] -= f * a[col][c];
                        }
                    }
                }
            }
        }
        let mut h = [0.0f64; 9];
        for i in 0..8 {
            h[i] = a[i][8];
        }
        h[8] = 1.0;
        Some(H { m: h })
    }

    /// Composizione `self ∘ o`: applica prima `o`, poi `self`.
    pub fn mul(&self, o: &H) -> H {
        let (a, b) = (&self.m, &o.m);
        let mut m = [0f64; 9];
        for r in 0..3 {
            for c in 0..3 {
                m[r * 3 + c] = (0..3).map(|k| a[r * 3 + k] * b[k * 3 + c]).sum();
            }
        }
        H { m }
    }

    #[inline]
    pub fn apply(&self, p: P) -> P {
        let m = &self.m;
        let x = m[0] * p.x as f64 + m[1] * p.y as f64 + m[2];
        let y = m[3] * p.x as f64 + m[4] * p.y as f64 + m[5];
        let w = m[6] * p.x as f64 + m[7] * p.y as f64 + m[8];
        if w.abs() < 1e-12 {
            return P::new(x as f32, y as f32);
        }
        P::new((x / w) as f32, (y / w) as f32)
    }

    pub fn inverse(&self) -> Option<H> {
        let m = self.m;
        let det = m[0] * (m[4] * m[8] - m[5] * m[7])
            - m[1] * (m[3] * m[8] - m[5] * m[6])
            + m[2] * (m[3] * m[7] - m[4] * m[6]);
        if det.abs() < 1e-15 {
            return None;
        }
        let inv = [
            (m[4] * m[8] - m[5] * m[7]) / det,
            (m[2] * m[7] - m[1] * m[8]) / det,
            (m[1] * m[5] - m[2] * m[4]) / det,
            (m[5] * m[6] - m[3] * m[8]) / det,
            (m[0] * m[8] - m[2] * m[6]) / det,
            (m[2] * m[3] - m[0] * m[5]) / det,
            (m[3] * m[7] - m[4] * m[6]) / det,
            (m[1] * m[6] - m[0] * m[7]) / det,
            (m[0] * m[4] - m[1] * m[3]) / det,
        ];
        Some(H { m: inv })
    }

    /// Omografia che mappa il rettangolo di output `(0,0,w,h)` sul quad sorgente.
    pub fn from_rect_to_quad(w: f32, h: f32, q: &Quad) -> Option<H> {
        let src = [P::new(0.0, 0.0), P::new(w, 0.0), P::new(w, h), P::new(0.0, h)];
        H::from_quad_to_quad(&src, &q.corners())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering_is_clockwise() {
        let pts = [
            P::new(100.0, 10.0),
            P::new(10.0, 20.0),
            P::new(90.0, 110.0),
            P::new(5.0, 100.0),
        ];
        let o = order_quad(pts);
        assert!((o[0].x - 10.0).abs() < 1.0 && (o[0].y - 20.0).abs() < 1.0);
        let q = Quad::from_unordered(pts);
        assert!(q.is_convex());
        assert!(q.area() > 1000.0);
    }

    #[test]
    fn homography_roundtrip() {
        let src = [
            P::new(0.0, 0.0),
            P::new(100.0, 0.0),
            P::new(100.0, 200.0),
            P::new(0.0, 200.0),
        ];
        let dst = [
            P::new(12.0, 8.0),
            P::new(120.0, 20.0),
            P::new(95.0, 190.0),
            P::new(3.0, 170.0),
        ];
        let h = H::from_quad_to_quad(&src, &dst).unwrap();
        for i in 0..4 {
            let p = h.apply(src[i]);
            assert!(p.dist(dst[i]) < 0.01, "{:?} vs {:?}", p, dst[i]);
        }
        let inv = h.inverse().unwrap();
        let back = inv.apply(dst[2]);
        assert!(back.dist(src[2]) < 0.01);
    }
}
