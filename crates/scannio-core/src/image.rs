//! Immagini in scala di grigi e RGB con le primitive di elaborazione usate
//! dalla pipeline: filtri, morfologia, integrali, warping, rotazioni.

use rayon::prelude::*;

/// Immagine a un canale, 8 bit per pixel, riga-major.
#[derive(Clone, Debug, PartialEq)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

/// Immagine RGB a 8 bit per canale, riga-major (3 byte per pixel).
#[derive(Clone, Debug, PartialEq)]
pub struct Rgb {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

impl Gray {
    pub fn new(w: usize, h: usize, v: u8) -> Self {
        Self {
            w,
            h,
            data: vec![v; w * h],
        }
    }

    pub fn from_vec(w: usize, h: usize, data: Vec<u8>) -> Self {
        assert_eq!(w * h, data.len(), "dimensione dati incoerente");
        Self { w, h, data }
    }

    pub fn from_rgb(img: &Rgb) -> Self {
        // Luma Rec.601 in virgola fissa (pesi /256), parallela a blocchi di
        // righe: molto più veloce della versione in f32 su 8 MP.
        let mut data = vec![0u8; img.w * img.h];
        let w = img.w.max(1);
        data.par_chunks_mut(w * 16)
            .zip(img.data.par_chunks(w * 16 * 3))
            .for_each(|(dst, src)| {
                for (d, px) in dst.iter_mut().zip(src.chunks_exact(3)) {
                    *d = ((77 * px[0] as u32 + 150 * px[1] as u32 + 29 * px[2] as u32 + 128) >> 8) as u8;
                }
            });
        Self {
            w: img.w,
            h: img.h,
            data,
        }
    }

    pub fn to_rgb(&self) -> Rgb {
        let mut data = Vec::with_capacity(self.w * self.h * 3);
        for &v in &self.data {
            data.push(v);
            data.push(v);
            data.push(v);
        }
        Rgb {
            w: self.w,
            h: self.h,
            data,
        }
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> u8 {
        self.data[y * self.w + x]
    }

    #[inline]
    pub fn get_clamped(&self, x: i32, y: i32) -> u8 {
        let xx = x.clamp(0, self.w as i32 - 1) as usize;
        let yy = y.clamp(0, self.h as i32 - 1) as usize;
        self.data[yy * self.w + xx]
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, v: u8) {
        self.data[y * self.w + x] = v;
    }

    pub fn filled_like(&self, v: u8) -> Gray {
        Gray::new(self.w, self.h, v)
    }

    /// Ritaglio rettangolare (coordinate clampate ai bordi).
    pub fn crop(&self, x: i32, y: i32, w: i32, h: i32) -> Gray {
        let x0 = x.clamp(0, self.w as i32) as usize;
        let y0 = y.clamp(0, self.h as i32) as usize;
        let x1 = (x + w).clamp(0, self.w as i32) as usize;
        let y1 = (y + h).clamp(0, self.h as i32) as usize;
        let (cw, ch) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
        let mut out = Gray::new(cw.max(1), ch.max(1), 255);
        for row in 0..ch {
            let src = (y0 + row) * self.w + x0;
            let dst = row * out.w;
            out.data[dst..dst + cw].copy_from_slice(&self.data[src..src + cw]);
        }
        out
    }

    /// Statistiche min/max e media.
    pub fn stats(&self) -> (u8, u8, f32) {
        let mut lo = 255u8;
        let mut hi = 0u8;
        let mut sum = 0u64;
        for &v in &self.data {
            lo = lo.min(v);
            hi = hi.max(v);
            sum += v as u64;
        }
        let mean = sum as f32 / self.data.len().max(1) as f32;
        (lo, hi, mean)
    }
}

impl Rgb {
    pub fn new(w: usize, h: usize, v: u8) -> Self {
        Self {
            w,
            h,
            data: vec![v; w * h * 3],
        }
    }

    pub fn from_vec(w: usize, h: usize, data: Vec<u8>) -> Self {
        assert_eq!(w * h * 3, data.len(), "dimensione dati incoerente");
        Self { w, h, data }
    }

    pub fn from_gray(img: &Gray) -> Self {
        img.to_rgb()
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.w + x) * 3;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }

    #[inline]
    pub fn get_clamped(&self, x: i32, y: i32) -> [u8; 3] {
        let xx = x.clamp(0, self.w as i32 - 1) as usize;
        let yy = y.clamp(0, self.h as i32 - 1) as usize;
        self.get(xx, yy)
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, p: [u8; 3]) {
        let i = (y * self.w + x) * 3;
        self.data[i] = p[0];
        self.data[i + 1] = p[1];
        self.data[i + 2] = p[2];
    }

    pub fn crop(&self, x: i32, y: i32, w: i32, h: i32) -> Rgb {
        let x0 = x.clamp(0, self.w as i32) as usize;
        let y0 = y.clamp(0, self.h as i32) as usize;
        let x1 = (x + w).clamp(0, self.w as i32) as usize;
        let y1 = (y + h).clamp(0, self.h as i32) as usize;
        let (cw, ch) = (x1.saturating_sub(x0).max(1), y1.saturating_sub(y0).max(1));
        let mut out = Rgb::new(cw, ch, 255);
        for row in 0..ch {
            let src = ((y0 + row) * self.w + x0) * 3;
            let dst = row * cw * 3;
            out.data[dst..dst + cw * 3].copy_from_slice(&self.data[src..src + cw * 3]);
        }
        out
    }

    /// Luminanza media dei tre canali (per bilanciamento del bianco).
    pub fn channel_means(&self) -> [f32; 3] {
        let mut s = [0u64; 3];
        for px in self.data.chunks_exact(3) {
            s[0] += px[0] as u64;
            s[1] += px[1] as u64;
            s[2] += px[2] as u64;
        }
        let n = (self.w * self.h).max(1) as f32;
        [s[0] as f32 / n, s[1] as f32 / n, s[2] as f32 / n]
    }
}

// ---------------------------------------------------------------------------
// Ridimensionamento
// ---------------------------------------------------------------------------

/// Ridimensionamento bilineare (adatto a ingrandimenti e riduzioni moderate).
pub fn resize_bilinear(g: &Gray, nw: usize, nh: usize) -> Gray {
    if nw == g.w && nh == g.h {
        return g.clone();
    }
    let mut out = vec![0u8; nw * nh];
    let sx = g.w as f32 / nw as f32;
    let sy = g.h as f32 / nh as f32;
    out.par_chunks_mut(nw).enumerate().for_each(|(y, row)| {
        let fy = (y as f32 + 0.5) * sy - 0.5;
        let y0 = fy.floor() as i32;
        let ty = fy - y0 as f32;
        for (x, px) in row.iter_mut().enumerate() {
            let fx = (x as f32 + 0.5) * sx - 0.5;
            let x0 = fx.floor() as i32;
            let tx = fx - x0 as f32;
            let p00 = g.get_clamped(x0, y0) as f32;
            let p10 = g.get_clamped(x0 + 1, y0) as f32;
            let p01 = g.get_clamped(x0, y0 + 1) as f32;
            let p11 = g.get_clamped(x0 + 1, y0 + 1) as f32;
            let top = p00 + (p10 - p00) * tx;
            let bot = p01 + (p11 - p01) * tx;
            *px = (top + (bot - top) * ty).round().clamp(0.0, 255.0) as u8;
        }
    });
    Gray::from_vec(nw, nh, out)
}

/// Riduzione per media d'area: evita l'aliasing delle piramidi.
pub fn resize_area(g: &Gray, nw: usize, nh: usize) -> Gray {
    if nw >= g.w || nh >= g.h {
        return resize_bilinear(g, nw, nh);
    }
    let mut out = vec![0u8; nw * nh];
    let fx = g.w as f32 / nw as f32;
    let fy = g.h as f32 / nh as f32;
    out.par_chunks_mut(nw).enumerate().for_each(|(y, row)| {
        let y0 = (y as f32 * fy).floor() as usize;
        let y1 = (((y + 1) as f32 * fy).ceil() as usize).min(g.h);
        for (x, px) in row.iter_mut().enumerate() {
            let x0 = (x as f32 * fx).floor() as usize;
            let x1 = (((x + 1) as f32 * fx).ceil() as usize).min(g.w);
            let mut sum = 0u32;
            let mut n = 0u32;
            for yy in y0..y1.max(y0 + 1) {
                let base = yy * g.w;
                for xx in x0..x1.max(x0 + 1) {
                    sum += g.data[base + xx] as u32;
                    n += 1;
                }
            }
            *px = (sum / n.max(1)) as u8;
        }
    });
    Gray::from_vec(nw, nh, out)
}

/// Scala l'immagine in modo che il lato lungo sia `max_side` (solo riduzione).
pub fn downscale_to(g: &Gray, max_side: usize) -> (Gray, f32) {
    let long = g.w.max(g.h);
    if long <= max_side {
        return (g.clone(), 1.0);
    }
    let s = max_side as f32 / long as f32;
    let nw = ((g.w as f32 * s).round() as usize).max(1);
    let nh = ((g.h as f32 * s).round() as usize).max(1);
    (resize_area(g, nw, nh), s)
}

pub fn resize_rgb_bilinear(img: &Rgb, nw: usize, nh: usize) -> Rgb {
    if nw == img.w && nh == img.h {
        return img.clone();
    }
    let mut out = vec![0u8; nw * nh * 3];
    let sx = img.w as f32 / nw as f32;
    let sy = img.h as f32 / nh as f32;
    out.par_chunks_mut(nw * 3).enumerate().for_each(|(y, row)| {
        let fy = (y as f32 + 0.5) * sy - 0.5;
        let y0 = fy.floor() as i32;
        let ty = fy - y0 as f32;
        for x in 0..nw {
            let fx = (x as f32 + 0.5) * sx - 0.5;
            let x0 = fx.floor() as i32;
            let tx = fx - x0 as f32;
            let p00 = img.get_clamped(x0, y0);
            let p10 = img.get_clamped(x0 + 1, y0);
            let p01 = img.get_clamped(x0, y0 + 1);
            let p11 = img.get_clamped(x0 + 1, y0 + 1);
            for c in 0..3 {
                let top = p00[c] as f32 + (p10[c] as f32 - p00[c] as f32) * tx;
                let bot = p01[c] as f32 + (p11[c] as f32 - p01[c] as f32) * tx;
                row[x * 3 + c] = (top + (bot - top) * ty).round().clamp(0.0, 255.0) as u8;
            }
        }
    });
    Rgb::from_vec(nw, nh, out)
}

// ---------------------------------------------------------------------------
// Filtri
// ---------------------------------------------------------------------------

/// Convoluzione 1D separabile con kernel simmetrico e bordo riflesso.
fn convolve_1d(src: &[u8], w: usize, h: usize, kernel: &[f32], horizontal: bool) -> Vec<u8> {
    let r = (kernel.len() / 2) as i32;
    let mut out = vec![0u8; w * h];
    let row_range: Vec<usize> = (0..h).collect();
    let out_rows: Vec<Vec<u8>> = row_range
        .par_iter()
        .map(|&y| {
            let mut row = vec![0u8; w];
            for x in 0..w {
                let mut acc = 0.0f32;
                for (k, &kv) in kernel.iter().enumerate() {
                    let d = k as i32 - r;
                    let (xx, yy) = if horizontal {
                        (x as i32 + d, y as i32)
                    } else {
                        (x as i32, y as i32 + d)
                    };
                    let xx = xx.clamp(0, w as i32 - 1) as usize;
                    let yy = yy.clamp(0, h as i32 - 1) as usize;
                    acc += src[yy * w + xx] as f32 * kv;
                }
                row[x] = acc.round().clamp(0.0, 255.0) as u8;
            }
            row
        })
        .collect();
    for (y, row) in out_rows.into_iter().enumerate() {
        out[y * w..(y + 1) * w].copy_from_slice(&row);
    }
    out
}

/// Sfocatura gaussiana separabile.
pub fn gaussian_blur(g: &Gray, sigma: f32) -> Gray {
    if sigma <= 0.05 {
        return g.clone();
    }
    let r = (sigma * 3.0).ceil() as usize;
    let mut kernel = Vec::with_capacity(2 * r + 1);
    let mut sum = 0.0f32;
    for i in 0..=2 * r {
        let d = i as f32 - r as f32;
        let v = (-(d * d) / (2.0 * sigma * sigma)).exp();
        kernel.push(v);
        sum += v;
    }
    for k in &mut kernel {
        *k /= sum;
    }
    let tmp = convolve_1d(&g.data, g.w, g.h, &kernel, true);
    let data = convolve_1d(&tmp, g.w, g.h, &kernel, false);
    Gray::from_vec(g.w, g.h, data)
}

/// Box blur separabile (O(1) per pixel con somma scorrevole).
pub fn box_blur(g: &Gray, radius: usize) -> Gray {
    if radius == 0 {
        return g.clone();
    }
    let w = g.w;
    let h = g.h;
    let mut tmp = vec![0u8; w * h];
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let mut acc = 0u32;
            let mut n = 0u32;
            for d in -(radius as i32)..=(radius as i32) {
                let xx = (x as i32 + d).clamp(0, w as i32 - 1) as usize;
                acc += g.data[y * w + xx] as u32;
                n += 1;
            }
            row[x] = (acc / n) as u8;
        }
    });
    let mut out = vec![0u8; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let mut acc = 0u32;
            let mut n = 0u32;
            for d in -(radius as i32)..=(radius as i32) {
                let yy = (y as i32 + d).clamp(0, h as i32 - 1) as usize;
                acc += tmp[yy * w + x] as u32;
                n += 1;
            }
            row[x] = (acc / n) as u8;
        }
    });
    Gray::from_vec(w, h, out)
}

/// Maschera di contrasto sulla sola luminanza (niente frange di colore):
/// `c += amount * (Y - sfocatura(Y))`, sfocatura ≈ gaussiana σ≈1,2.
/// Recupera la morbidezza dell'ottica della camera e dell'interpolazione.
pub fn sharpen_luma(img: &mut Rgb, amount: f32) {
    let luma = Gray::from_rgb(img);
    let blur = box_blur(&box_blur(&luma, 1), 1);
    let w = img.w.max(1);
    img.data
        .par_chunks_mut(w * 3)
        .enumerate()
        .for_each(|(y, row)| {
            for x in 0..w {
                let i = y * w + x;
                let d = amount * (luma.data[i] as f32 - blur.data[i] as f32);
                for c in &mut row[x * 3..x * 3 + 3] {
                    *c = (*c as f32 + d).round().clamp(0.0, 255.0) as u8;
                }
            }
        });
}

/// Mediana 3x3: rimuove il rumore impulsivo preservando i bordi.
pub fn median3(g: &Gray) -> Gray {
    let w = g.w;
    let mut out = vec![0u8; g.data.len()];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let mut v = [0u8; 9];
            let mut i = 0;
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    v[i] = g.get_clamped(x as i32 + dx, y as i32 + dy);
                    i += 1;
                }
            }
            v.sort_unstable();
            row[x] = v[4];
        }
    });
    Gray::from_vec(w, g.h, out)
}

/// Morfologia: minimo (erosione) con elemento strutturante quadrato.
pub fn erode(g: &Gray, radius: usize) -> Gray {
    morph(g, radius, false)
}

/// Morfologia: massimo (dilatazione) con elemento strutturante quadrato.
pub fn dilate(g: &Gray, radius: usize) -> Gray {
    morph(g, radius, true)
}

fn morph(g: &Gray, radius: usize, maximum: bool) -> Gray {
    if radius == 0 {
        return g.clone();
    }
    let w = g.w;
    let h = g.h;
    // Passata orizzontale poi verticale: l'elemento quadrato è separabile.
    let mut tmp = vec![0u8; w * h];
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let mut acc = if maximum { 0u8 } else { 255u8 };
            for d in -(radius as i32)..=(radius as i32) {
                let xx = (x as i32 + d).clamp(0, w as i32 - 1) as usize;
                let v = g.data[y * w + xx];
                acc = if maximum { acc.max(v) } else { acc.min(v) };
            }
            row[x] = acc;
        }
    });
    let mut out = vec![0u8; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let mut acc = if maximum { 0u8 } else { 255u8 };
            for d in -(radius as i32)..=(radius as i32) {
                let yy = (y as i32 + d).clamp(0, h as i32 - 1) as usize;
                let v = tmp[yy * w + x];
                acc = if maximum { acc.max(v) } else { acc.min(v) };
            }
            row[x] = acc;
        }
    });
    Gray::from_vec(w, h, out)
}

/// Gradienti di Sobel (gx, gy) in virgola mobile.
pub fn sobel(g: &Gray) -> (Vec<f32>, Vec<f32>) {
    let w = g.w;
    let h = g.h;
    let mut both: Vec<(f32, f32)> = vec![(0.0, 0.0); w * h];
    both.par_iter_mut().enumerate().for_each(|(i, out)| {
        let x = (i % w) as i32;
        let y = (i / w) as i32;
        let p = |dx: i32, dy: i32| g.get_clamped(x + dx, y + dy) as f32;
        let (a, b, c) = (p(-1, -1), p(0, -1), p(1, -1));
        let (d, f) = (p(-1, 0), p(1, 0));
        let (gg, hh, ii) = (p(-1, 1), p(0, 1), p(1, 1));
        *out = (
            (c + 2.0 * f + ii) - (a + 2.0 * d + gg),
            (gg + 2.0 * hh + ii) - (a + 2.0 * b + c),
        );
    });
    let mut gx = Vec::with_capacity(w * h);
    let mut gy = Vec::with_capacity(w * h);
    for (x, y) in both {
        gx.push(x);
        gy.push(y);
    }
    (gx, gy)
}

/// Magnitudine del gradiente (Sobel) normalizzata a 0..255.
pub fn gradient_magnitude(g: &Gray) -> Gray {
    let (gx, gy) = sobel(g);
    let mut out = vec![0u8; g.w * g.h];
    out.par_chunks_mut(g.w)
        .zip(gx.par_chunks(g.w).zip(gy.par_chunks(g.w)))
        .for_each(|(row, (gxr, gyr))| {
            for x in 0..row.len() {
                let m = (gxr[x] * gxr[x] + gyr[x] * gyr[x]).sqrt();
                row[x] = (m / 4.0).clamp(0.0, 255.0) as u8;
            }
        });
    Gray::from_vec(g.w, g.h, out)
}

/// Laplaciano (varianza usata per stimare la nitidezza).
pub fn laplacian_variance(g: &Gray) -> f32 {
    if g.w < 3 || g.h < 3 {
        return 0.0;
    }
    let mut sum = 0f64;
    let mut sum2 = 0f64;
    let mut n = 0u64;
    for y in 1..g.h - 1 {
        for x in 1..g.w - 1 {
            let c = g.get(x, y) as f32;
            let lap = g.get(x - 1, y) as f32
                + g.get(x + 1, y) as f32
                + g.get(x, y - 1) as f32
                + g.get(x, y + 1) as f32
                - 4.0 * c;
            sum += lap as f64;
            sum2 += (lap * lap) as f64;
            n += 1;
        }
    }
    if n == 0 {
        return 0.0;
    }
    let mean = sum / n as f64;
    (sum2 / n as f64 - mean * mean) as f32
}

// ---------------------------------------------------------------------------
// Istogrammi e soglie
// ---------------------------------------------------------------------------

pub fn histogram(g: &Gray) -> [u32; 256] {
    let mut hist = [0u32; 256];
    for &v in &g.data {
        hist[v as usize] += 1;
    }
    hist
}

/// Soglia di Otsu con correzione di Ridler-Calvard opzionale dal chiamante.
pub fn otsu_threshold(g: &Gray) -> u8 {
    let hist = histogram(g);
    let total = (g.w * g.h) as f64;
    let sum_all: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, &c)| i as f64 * c as f64)
        .sum();
    let mut sum_b = 0f64;
    let mut w_b = 0f64;
    let mut best = 0.0f64;
    let mut best_t = 127u8;
    for t in 0..256 {
        w_b += hist[t] as f64;
        if w_b == 0.0 {
            continue;
        }
        let w_f = total - w_b;
        if w_f == 0.0 {
            break;
        }
        sum_b += t as f64 * hist[t] as f64;
        let m_b = sum_b / w_b;
        let m_f = (sum_all - sum_b) / w_f;
        let var = w_b * w_f * (m_b - m_f) * (m_b - m_f);
        if var > best {
            best = var;
            best_t = t as u8;
        }
    }
    best_t
}

/// Valore al percentile `p` (0..=100).
pub fn percentile(g: &Gray, p: f32) -> u8 {
    let hist = histogram(g);
    let total = g.data.len() as f64;
    let target = total * (p.clamp(0.0, 100.0) as f64 / 100.0);
    let mut acc = 0f64;
    for (i, &c) in hist.iter().enumerate() {
        acc += c as f64;
        if acc >= target {
            return i as u8;
        }
    }
    255
}

/// Soglia binaria con isteresi (bordi robusti al rumore).
pub fn hysteresis(mag: &[f32], w: usize, h: usize, low: f32, high: f32) -> Vec<bool> {
    let mut strong = vec![false; w * h];
    let mut weak = vec![false; w * h];
    for i in 0..w * h {
        if mag[i] >= high {
            strong[i] = true;
        } else if mag[i] >= low {
            weak[i] = true;
        }
    }
    // Propagazione BFS dai pixel forti sui deboli adiacenti.
    let mut stack: Vec<usize> = strong.iter().enumerate().filter(|(_, &s)| s).map(|(i, _)| i).collect();
    while let Some(i) = stack.pop() {
        let x = (i % w) as i32;
        let y = (i / w) as i32;
        for dy in -1..=1 {
            for dx in -1..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = x + dx;
                let ny = y + dy;
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if weak[j] && !strong[j] {
                    strong[j] = true;
                    stack.push(j);
                }
            }
        }
    }
    strong
}

/// Immagine integrale (somma e somma dei quadrati) per filtri a finestra O(1).
#[derive(Clone, Debug)]
pub struct Integral {
    pub w: usize,
    pub h: usize,
    pub sum: Vec<u64>,
    pub sq: Vec<u64>,
}

impl Integral {
    pub fn new(g: &Gray) -> Self {
        let (w, h) = (g.w, g.h);
        let stride = w + 1;
        let mut sum = vec![0u64; stride * (h + 1)];
        let mut sq = vec![0u64; stride * (h + 1)];
        // Prefissi per riga in parallelo, poi accumulo verticale.
        sum[stride..]
            .par_chunks_mut(stride)
            .zip(sq[stride..].par_chunks_mut(stride))
            .enumerate()
            .for_each(|(y, (srow, qrow))| {
                let (mut rs, mut rq) = (0u64, 0u64);
                for x in 0..w {
                    let v = g.data[y * w + x] as u64;
                    rs += v;
                    rq += v * v;
                    srow[x + 1] = rs;
                    qrow[x + 1] = rq;
                }
            });
        for table in [&mut sum, &mut sq] {
            for y in 2..=h {
                let (prev, cur) = table.split_at_mut(y * stride);
                let prev = &prev[(y - 1) * stride..];
                for (c, p) in cur[..stride].iter_mut().zip(prev) {
                    *c += *p;
                }
            }
        }
        Self { w, h, sum, sq }
    }

    #[inline]
    fn rect(table: &[u64], stride: usize, x0: usize, y0: usize, x1: usize, y1: usize) -> u64 {
        table[y1 * stride + x1] + table[y0 * stride + x0]
            - table[y0 * stride + x1]
            - table[y1 * stride + x0]
    }

    /// Media e deviazione standard su finestra chiusa `[x0,x1) x [y0,y1)`.
    pub fn mean_std(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> (f32, f32) {
        let stride = self.w + 1;
        let n = ((x1 - x0) * (y1 - y0)).max(1) as f64;
        let s = Integral::rect(&self.sum, stride, x0, y0, x1, y1) as f64;
        let q = Integral::rect(&self.sq, stride, x0, y0, x1, y1) as f64;
        let mean = s / n;
        let var = (q / n - mean * mean).max(0.0);
        (mean as f32, var.sqrt() as f32)
    }
}

// ---------------------------------------------------------------------------
// Trasformazioni geometriche
// ---------------------------------------------------------------------------

/// Riempimento usato fuori dai bordi.
#[derive(Clone, Copy, Debug)]
pub enum Fill {
    Value(u8),
    Repeat,
}

/// Warping con mappatura inversa e interpolazione bilineare.
///
/// `h_out_from_src` mappa sorgente -> destinazione; internamente si inverte
/// per campionare ogni pixel di destinazione (nessun buco).
pub fn warp_gray(src: &Gray, h_out_from_src: &crate::geom::H, ow: usize, oh: usize, fill: Fill) -> Gray {
    let inv = match h_out_from_src.inverse() {
        Some(i) => i,
        None => return Gray::new(ow, oh, 255),
    };
    let mut out = vec![0u8; ow * oh];
    out.par_chunks_mut(ow).enumerate().for_each(|(y, row)| {
        for x in 0..ow {
            let p = inv.apply(crate::geom::P::new(x as f32 + 0.5, y as f32 + 0.5));
            row[x] = sample_gray(src, p.x - 0.5, p.y - 0.5, fill);
        }
    });
    Gray::from_vec(ow, oh, out)
}

pub fn warp_rgb(src: &Rgb, h_out_from_src: &crate::geom::H, ow: usize, oh: usize, fill: u8) -> Rgb {
    let inv = match h_out_from_src.inverse() {
        Some(i) => i,
        None => return Rgb::new(ow, oh, fill),
    };
    let mut out = vec![fill; ow * oh * 3];
    out.par_chunks_mut(ow * 3).enumerate().for_each(|(y, row)| {
        for x in 0..ow {
            let p = inv.apply(crate::geom::P::new(x as f32 + 0.5, y as f32 + 0.5));
            let c = sample_rgb(src, p.x - 0.5, p.y - 0.5, fill);
            row[x * 3] = c[0];
            row[x * 3 + 1] = c[1];
            row[x * 3 + 2] = c[2];
        }
    });
    Rgb::from_vec(ow, oh, out)
}

fn sample_gray(g: &Gray, x: f32, y: f32, fill: Fill) -> u8 {
    let inside = x >= -0.5 && y >= -0.5 && x <= g.w as f32 - 0.5 && y <= g.h as f32 - 0.5;
    if !inside {
        if let Fill::Value(v) = fill {
            return v;
        }
    }
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let tx = x - x0 as f32;
    let ty = y - y0 as f32;
    let p = |dx: i32, dy: i32| -> f32 {
        let xx = x0 + dx;
        let yy = y0 + dy;
        if xx >= 0 && yy >= 0 && xx < g.w as i32 && yy < g.h as i32 {
            g.data[yy as usize * g.w + xx as usize] as f32
        } else {
            match fill {
                Fill::Repeat => g.get_clamped(xx, yy) as f32,
                Fill::Value(v) => v as f32,
            }
        }
    };
    let top = p(0, 0) + (p(1, 0) - p(0, 0)) * tx;
    let bot = p(0, 1) + (p(1, 1) - p(0, 1)) * tx;
    (top + (bot - top) * ty).round().clamp(0.0, 255.0) as u8
}

fn sample_rgb(g: &Rgb, x: f32, y: f32, fill: u8) -> [u8; 3] {
    if x < 0.0 || y < 0.0 || x > g.w as f32 - 1.0 || y > g.h as f32 - 1.0 {
        return [fill, fill, fill];
    }
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let tx = x - x0 as f32;
    let ty = y - y0 as f32;
    let p = |dx: i32, dy: i32| g.get_clamped(x0 + dx, y0 + dy);
    let (a, b, c, d) = (p(0, 0), p(1, 0), p(0, 1), p(1, 1));
    let mut out = [0u8; 3];
    for i in 0..3 {
        let top = a[i] as f32 + (b[i] as f32 - a[i] as f32) * tx;
        let bot = c[i] as f32 + (d[i] as f32 - c[i] as f32) * tx;
        out[i] = (top + (bot - top) * ty).round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// Rotazione attorno al centro con espansione della tela.
pub fn rotate_gray(src: &Gray, angle_deg: f32, fill: u8) -> Gray {
    let (s, c) = (angle_deg.to_radians().sin(), angle_deg.to_radians().cos());
    let (cx, cy) = (src.w as f32 / 2.0, src.h as f32 / 2.0);
    let nw = (src.w as f32 * c.abs() + src.h as f32 * s.abs()).ceil() as usize;
    let nh = (src.w as f32 * s.abs() + src.h as f32 * c.abs()).ceil() as usize;
    let (ncx, ncy) = (nw as f32 / 2.0, nh as f32 / 2.0);
    let mut out = vec![fill; nw * nh];
    out.par_chunks_mut(nw).enumerate().for_each(|(y, row)| {
        for x in 0..nw {
            // rotazione inversa: destinazione -> sorgente
            let dx = x as f32 + 0.5 - ncx;
            let dy = y as f32 + 0.5 - ncy;
            let sx = dx * c + dy * s + cx - 0.5;
            let sy = -dx * s + dy * c + cy - 0.5;
            if sx < -0.5 || sy < -0.5 || sx > src.w as f32 - 0.5 || sy > src.h as f32 - 0.5 {
                continue;
            }
            row[x] = sample_gray(src, sx, sy, Fill::Value(fill));
        }
    });
    Gray::from_vec(nw, nh, out)
}

pub fn rotate_rgb(src: &Rgb, angle_deg: f32, fill: u8) -> Rgb {
    let (s, c) = (angle_deg.to_radians().sin(), angle_deg.to_radians().cos());
    let (cx, cy) = (src.w as f32 / 2.0, src.h as f32 / 2.0);
    let nw = (src.w as f32 * c.abs() + src.h as f32 * s.abs()).ceil() as usize;
    let nh = (src.w as f32 * s.abs() + src.h as f32 * c.abs()).ceil() as usize;
    let (ncx, ncy) = (nw as f32 / 2.0, nh as f32 / 2.0);
    let mut out = vec![fill; nw * nh * 3];
    out.par_chunks_mut(nw * 3).enumerate().for_each(|(y, row)| {
        for x in 0..nw {
            let dx = x as f32 + 0.5 - ncx;
            let dy = y as f32 + 0.5 - ncy;
            let sx = dx * c + dy * s + cx - 0.5;
            let sy = -dx * s + dy * c + cy - 0.5;
            let col = if sx < -0.5 || sy < -0.5 || sx > src.w as f32 - 0.5 || sy > src.h as f32 - 0.5 {
                [fill, fill, fill]
            } else {
                sample_rgb(src, sx, sy, fill)
            };
            row[x * 3] = col[0];
            row[x * 3 + 1] = col[1];
            row[x * 3 + 2] = col[2];
        }
    });
    Rgb::from_vec(nw, nh, out)
}

/// Rotazione di multipli esatti di 90° (nessuna interpolazione).
pub fn rotate90_gray(src: &Gray, quarters: u8) -> Gray {
    let q = quarters % 4;
    if q == 0 {
        return src.clone();
    }
    if q == 2 {
        let mut out = vec![0u8; src.data.len()];
        for y in 0..src.h {
            for x in 0..src.w {
                out[(src.h - 1 - y) * src.w + (src.w - 1 - x)] = src.data[y * src.w + x];
            }
        }
        return Gray::from_vec(src.w, src.h, out);
    }
    let (nw, nh) = (src.h, src.w);
    let mut out = vec![0u8; nw * nh];
    for y in 0..src.h {
        for x in 0..src.w {
            let (nx, ny) = if q == 1 {
                (src.h - 1 - y, x)
            } else {
                (y, src.w - 1 - x)
            };
            out[ny * nw + nx] = src.data[y * src.w + x];
        }
    }
    Gray::from_vec(nw, nh, out)
}

pub fn rotate90_rgb(src: &Rgb, quarters: u8) -> Rgb {
    let q = quarters % 4;
    if q == 0 {
        return src.clone();
    }
    let (nw, nh) = if q == 2 { (src.w, src.h) } else { (src.h, src.w) };
    let mut out = vec![0u8; nw * nh * 3];
    for y in 0..src.h {
        for x in 0..src.w {
            let (nx, ny) = match q {
                1 => (src.h - 1 - y, x),
                2 => (src.w - 1 - x, src.h - 1 - y),
                _ => (y, src.w - 1 - x),
            };
            let si = (y * src.w + x) * 3;
            let di = (ny * nw + nx) * 3;
            out[di..di + 3].copy_from_slice(&src.data[si..si + 3]);
        }
    }
    Rgb::from_vec(nw, nh, out)
}

/// Bilineare su coordinate in pixel (centri a interi), `fill` fuori dai bordi.
#[inline]
pub fn bilinear_gray(g: &Gray, x: f32, y: f32, fill: u8) -> u8 {
    if x >= 0.0 && y >= 0.0 && x < (g.w - 1) as f32 && y < (g.h - 1) as f32 {
        let (x0, y0) = (x as usize, y as usize);
        let (tx, ty) = (x - x0 as f32, y - y0 as f32);
        let i = y0 * g.w + x0;
        let d = &g.data;
        let top = d[i] as f32 + (d[i + 1] as f32 - d[i] as f32) * tx;
        let bot = d[i + g.w] as f32 + (d[i + g.w + 1] as f32 - d[i + g.w] as f32) * tx;
        return (top + (bot - top) * ty + 0.5) as u8;
    }
    sample_gray(g, x, y, Fill::Value(fill))
}

/// Bilineare RGB in virgola mobile; `None` fuori dalla sorgente.
#[inline]
pub fn bilinear_rgb_f(g: &Rgb, x: f32, y: f32) -> Option<[f32; 3]> {
    if !(x >= -0.5 && y >= -0.5 && x <= g.w as f32 - 0.5 && y <= g.h as f32 - 0.5) {
        return None;
    }
    let x = x.clamp(0.0, (g.w - 1) as f32 - 1e-3);
    let y = y.clamp(0.0, (g.h - 1) as f32 - 1e-3);
    let (x0, y0) = (x as usize, y as usize);
    let (tx, ty) = (x - x0 as f32, y - y0 as f32);
    let i = (y0 * g.w + x0) * 3;
    let j = i + g.w * 3;
    let d = &g.data;
    let mut out = [0f32; 3];
    for c in 0..3 {
        let top = d[i + c] as f32 + (d[i + 3 + c] as f32 - d[i + c] as f32) * tx;
        let bot = d[j + c] as f32 + (d[j + 3 + c] as f32 - d[j + c] as f32) * tx;
        out[c] = top + (bot - top) * ty;
    }
    Some(out)
}

/// Valore bilineare (f32) di una mappa piccola, coordinate normalizzate 0..1.
#[inline]
pub fn sample_map(g: &Gray, u: f32, v: f32) -> f32 {
    let x = (u * g.w as f32 - 0.5).clamp(0.0, (g.w - 1) as f32);
    let y = (v * g.h as f32 - 0.5).clamp(0.0, (g.h - 1) as f32);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(g.w - 1), (y0 + 1).min(g.h - 1));
    let (tx, ty) = (x - x0 as f32, y - y0 as f32);
    let p = |xx: usize, yy: usize| g.data[yy * g.w + xx] as f32;
    let top = p(x0, y0) + (p(x1, y0) - p(x0, y0)) * tx;
    let bot = p(x0, y1) + (p(x1, y1) - p(x0, y1)) * tx;
    top + (bot - top) * ty
}

/// Rimappatura generica in scala di grigi: `map` riceve il centro del pixel
/// di uscita e restituisce coordinate continue nella sorgente (centri a +0,5).
/// Permette di comporre prospettiva, rotazioni e dewarp in **un solo**
/// ricampionamento: niente sfocatura cumulata, niente immagini intermedie.
pub fn remap_gray<F>(src: &Gray, w: usize, h: usize, fill: u8, map: F) -> Gray
where
    F: Fn(f32, f32) -> (f32, f32) + Sync,
{
    let mut out = vec![fill; w * h];
    out.par_chunks_mut(w.max(1)).enumerate().for_each(|(y, row)| {
        for (x, px) in row.iter_mut().enumerate() {
            let (sx, sy) = map(x as f32 + 0.5, y as f32 + 0.5);
            *px = bilinear_gray(src, sx - 0.5, sy - 0.5, fill);
        }
    });
    Gray::from_vec(w, h, out)
}

/// Rimappatura RGB con correzione per pixel fusa nello stesso passo.
/// `post(x, y, rgb)` riceve le coordinate di uscita e il colore interpolato;
/// fuori dalla sorgente il pixel vale `fill`.
pub fn remap_rgb<F, G>(src: &Rgb, w: usize, h: usize, fill: u8, map: F, post: G) -> Rgb
where
    F: Fn(f32, f32) -> (f32, f32) + Sync,
    G: Fn(usize, usize, [f32; 3]) -> [u8; 3] + Sync,
{
    let mut out = vec![fill; w * h * 3];
    out.par_chunks_mut((w * 3).max(1)).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let (sx, sy) = map(x as f32 + 0.5, y as f32 + 0.5);
            if let Some(c) = bilinear_rgb_f(src, sx - 0.5, sy - 0.5) {
                row[x * 3..x * 3 + 3].copy_from_slice(&post(x, y, c));
            }
        }
    });
    Rgb::from_vec(w, h, out)
}

/// Come [`remap_rgb`] ma con uscita a un canale (grigio, b/n).
pub fn remap_rgb_to_gray<F, G>(src: &Rgb, w: usize, h: usize, fill: u8, map: F, post: G) -> Gray
where
    F: Fn(f32, f32) -> (f32, f32) + Sync,
    G: Fn(usize, usize, [f32; 3]) -> u8 + Sync,
{
    let mut out = vec![fill; w * h];
    out.par_chunks_mut(w.max(1)).enumerate().for_each(|(y, row)| {
        for (x, px) in row.iter_mut().enumerate() {
            let (sx, sy) = map(x as f32 + 0.5, y as f32 + 0.5);
            if let Some(c) = bilinear_rgb_f(src, sx - 0.5, sy - 0.5) {
                *px = post(x, y, c);
            }
        }
    });
    Gray::from_vec(w, h, out)
}

/// Rimappa verticalmente una colonna secondo un profilo di spostamento.
///
/// `shift[x]` = quanti pixel spostare verso l'alto la colonna `x`.
pub fn unwarp_columns(src: &Gray, shift: &[f32]) -> Gray {
    let w = src.w;
    let h = src.h;
    let mut out = vec![255u8; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let d = shift.get(x).copied().unwrap_or(0.0);
            let sy = y as f32 - d;
            row[x] = if sy < 0.0 || sy > h as f32 - 1.0 {
                255
            } else {
                sample_gray(src, x as f32, sy, Fill::Value(255))
            };
        }
    });
    Gray::from_vec(w, h, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_and_rotate() {
        let g = Gray::new(10, 10, 7);
        let r = resize_bilinear(&g, 20, 20);
        assert_eq!((r.w, r.h), (20, 20));
        assert!(r.data.iter().all(|&v| v == 7));
        let q = rotate90_gray(&g, 1);
        assert_eq!((q.w, q.h), (10, 10));
    }

    #[test]
    fn otsu_bimodal() {
        let mut g = Gray::new(100, 10, 20);
        for x in 50..100 {
            for y in 0..10 {
                g.set(x, y, 220);
            }
        }
        let t = otsu_threshold(&g);
        assert!(t >= 20 && t < 220, "soglia {t}");
    }

    #[test]
    fn integral_stats() {
        let g = Gray::new(4, 4, 10);
        let it = Integral::new(&g);
        let (m, s) = it.mean_std(0, 0, 4, 4);
        assert!((m - 10.0).abs() < 1e-3);
        assert!(s < 1e-3);
    }
}
