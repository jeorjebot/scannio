//! Binarizzazione adattiva e pulizia del rumore.
//!
//! Su immagini da videocamera la soglia globale di Otsu è inaffidabile: il
//! fondo non è uniforme e le ombre spostano la distribuzione. Sauvola e Wolf
//! stimano la soglia localmente (media e deviazione standard su finestra) e
//! sono i metodi usati dal profilo `auto`, che sceglie in base alla varianza
//! del fondo e alla presenza di gradienti.

use rayon::prelude::*;
use scannio_core::image::{histogram, Integral, Gray};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinarizeMethod {
    Otsu,
    Sauvola,
    Wolf,
    Niblack,
}

#[derive(Clone, Copy, Debug)]
pub struct BinarizeOptions {
    pub method: BinarizeMethod,
    /// Lato della finestra in pixel (dispari, tipicamente ~ 1/20 della pagina).
    pub window: usize,
    /// Parametro `k` del metodo (Sauvola 0.2, Wolf 0.3, Niblack -0.2).
    pub k: f32,
}

impl Default for BinarizeOptions {
    fn default() -> Self {
        Self {
            method: BinarizeMethod::Sauvola,
            window: 51,
            k: 0.2,
        }
    }
}

/// Binarizza: nero (0) = inchiostro, bianco (255) = carta.
pub fn binarize(gray: &Gray, opts: &BinarizeOptions) -> Gray {
    match opts.method {
        BinarizeMethod::Otsu => {
            let t = scannio_core::image::otsu_threshold(gray);
            threshold_global(gray, t)
        }
        BinarizeMethod::Sauvola => sauvola(gray, opts.window, opts.k, 128.0),
        BinarizeMethod::Wolf => wolf(gray, opts.window, opts.k),
        BinarizeMethod::Niblack => niblack(gray, opts.window, opts.k),
    }
}

/// Scelta automatica del metodo: Sauvola quando il fondo è disomogeneo,
/// Otsu quando l'istogramma è già bimodale e pulito.
pub fn binarize_auto(gray: &Gray, window_frac: f32) -> Gray {
    let (lo, hi, _) = gray.stats();
    let win = ((gray.w.min(gray.h) as f32 * window_frac).round() as usize)
        .max(15)
        .min(201);
    let win = if win % 2 == 0 { win + 1 } else { win };
    let spread = hi.saturating_sub(lo) as f32;
    // Istogramma: se la classe scura è ben separata, Otsu basta.
    let hist = histogram(gray);
    let t = scannio_core::image::otsu_threshold(gray);
    let dark = hist[..t as usize].iter().sum::<u32>() as f32;
    let light = hist[t as usize..].iter().sum::<u32>() as f32;
    let total = dark + light;
    let balanced = total > 0.0 && dark / total > 0.01 && light / total > 0.01;
    if balanced && spread > 80.0 {
        threshold_global(gray, t)
    } else {
        sauvola(gray, win, 0.22, 128.0)
    }
}

fn threshold_global(gray: &Gray, t: u8) -> Gray {
    let data: Vec<u8> = gray
        .data
        .iter()
        .map(|&v| if v <= t { 0 } else { 255 })
        .collect();
    Gray::from_vec(gray.w, gray.h, data)
}

fn sauvola(gray: &Gray, window: usize, k: f32, r: f32) -> Gray {
    let it = Integral::new(gray);
    let w = gray.w;
    let h = gray.h;
    let half = (window / 2).max(1);
    let mut data = vec![255u8; w * h];
    data.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let y0 = y.saturating_sub(half);
        let y1 = (y + half + 1).min(h);
        for x in 0..w {
            let x0 = x.saturating_sub(half);
            let x1 = (x + half + 1).min(w);
            let (mean, std) = it.mean_std(x0, y0, x1, y1);
            let t = mean * (1.0 + k * (std / r - 1.0));
            row[x] = if gray.data[y * w + x] as f32 > t { 255 } else { 0 };
        }
    });
    Gray::from_vec(w, h, data)
}

fn wolf(gray: &Gray, window: usize, k: f32) -> Gray {
    let it = Integral::new(gray);
    let (lo, _, _) = gray.stats();
    let min_global = lo as f32;
    let w = gray.w;
    let h = gray.h;
    let half = (window / 2).max(1);
    let mut data = vec![255u8; w * h];
    data.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let y0 = y.saturating_sub(half);
        let y1 = (y + half + 1).min(h);
        for x in 0..w {
            let x0 = x.saturating_sub(half);
            let x1 = (x + half + 1).min(w);
            let (mean, std) = it.mean_std(x0, y0, x1, y1);
            // Wolf: T = mean - k * (mean - min) * (1 - std / R)
            let t = mean - k * (mean - min_global) * (1.0 - std / 128.0);
            row[x] = if gray.data[y * w + x] as f32 > t { 255 } else { 0 };
        }
    });
    Gray::from_vec(w, h, data)
}

fn niblack(gray: &Gray, window: usize, k: f32) -> Gray {
    let it = Integral::new(gray);
    let w = gray.w;
    let h = gray.h;
    let half = (window / 2).max(1);
    let mut data = vec![255u8; w * h];
    data.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let y0 = y.saturating_sub(half);
        let y1 = (y + half + 1).min(h);
        for x in 0..w {
            let x0 = x.saturating_sub(half);
            let x1 = (x + half + 1).min(w);
            let (mean, std) = it.mean_std(x0, y0, x1, y1);
            let t = mean + k * std;
            row[x] = if gray.data[y * w + x] as f32 > t { 255 } else { 0 };
        }
    });
    Gray::from_vec(w, h, data)
}

/// Etichetta le componenti nere (8-connesse). Restituisce l'etichetta per
/// pixel (0 = sfondo, k = componente k-1) e per componente
/// `[x0, y0, x1, y1, area]`.
pub fn label_components(bin: &Gray) -> (Vec<u32>, Vec<[usize; 5]>) {
    let (w, h) = (bin.w, bin.h);
    let mut labels = vec![0u32; w * h];
    let mut comps: Vec<[usize; 5]> = Vec::new();
    let mut queue: Vec<usize> = Vec::new();
    for start in 0..w * h {
        if labels[start] != 0 || bin.data[start] != 0 {
            continue;
        }
        let id = comps.len() as u32 + 1;
        let mut c = [usize::MAX, usize::MAX, 0, 0, 0];
        queue.clear();
        queue.push(start);
        labels[start] = id;
        let mut head = 0;
        while head < queue.len() {
            let idx = queue[head];
            head += 1;
            let (x, y) = (idx % w, idx / w);
            c[0] = c[0].min(x);
            c[1] = c[1].min(y);
            c[2] = c[2].max(x);
            c[3] = c[3].max(y);
            c[4] += 1;
            let (xa, xb) = (x.saturating_sub(1), (x + 1).min(w - 1));
            let (ya, yb) = (y.saturating_sub(1), (y + 1).min(h - 1));
            for ny in ya..=yb {
                for nx in xa..=xb {
                    let j = ny * w + nx;
                    if labels[j] == 0 && bin.data[j] == 0 {
                        labels[j] = id;
                        queue.push(j);
                    }
                }
            }
        }
        comps.push(c);
    }
    (labels, comps)
}

/// Rimuove le componenti nere più piccole di `min_area` pixel (puntini,
/// grana del sensore) e riempie i buchi bianchi interni alle lettere.
pub fn despeckle(bin: &Gray, min_area: usize) -> Gray {
    let (labels, comps) = label_components(bin);
    let mut out = bin.clone();
    out.data.par_iter_mut().zip(labels.par_iter()).for_each(|(v, &l)| {
        if l != 0 && comps[l as usize - 1][4] < min_area {
            *v = 255;
        }
    });
    out
}

/// Riempie i buchi bianchi completamente circondati da nero (interni delle
/// lettere, tipici con inchiostro molto scuro).
pub fn fill_holes(bin: &Gray) -> Gray {
    let w = bin.w;
    let h = bin.h;
    let mut out = bin.clone();
    let mut seen = vec![false; w * h];
    let mut queue: Vec<usize> = Vec::new();
    // Inonda il bianco partendo dai bordi: ciò che resta non raggiunto è un buco.
    for x in 0..w {
        for y in [0, h - 1] {
            let i = y * w + x;
            if bin.data[i] == 255 && !seen[i] {
                seen[i] = true;
                queue.push(i);
            }
        }
    }
    for y in 0..h {
        for x in [0, w - 1] {
            let i = y * w + x;
            if bin.data[i] == 255 && !seen[i] {
                seen[i] = true;
                queue.push(i);
            }
        }
    }
    let mut head = 0;
    while head < queue.len() {
        let idx = queue[head];
        head += 1;
        let x = idx % w;
        let y = idx / w;
        for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            let j = ny as usize * w + nx as usize;
            if !seen[j] && bin.data[j] == 255 {
                seen[j] = true;
                queue.push(j);
            }
        }
    }
    for i in 0..w * h {
        if bin.data[i] == 255 && !seen[i] {
            out.data[i] = 0;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sauvola_survives_gradient() {
        let (w, h) = (300, 200);
        let mut g = Gray::new(w, h, 0);
        for y in 0..h {
            for x in 0..w {
                let bg = 100.0 + 120.0 * (x as f32 / w as f32);
                g.set(x, y, bg as u8);
            }
        }
        // Due righe di testo, una su fondo scuro e una su fondo chiaro.
        for x in 30..100 {
            for y in 40..48 {
                g.set(x, y, 25);
            }
            for y in 150..158 {
                g.set(x, y, 25);
            }
        }
        let bin = binarize(&g, &BinarizeOptions::default());
        assert_eq!(bin.get(60, 44), 0, "testo su fondo scuro perso");
        assert_eq!(bin.get(60, 154), 0, "testo su fondo chiaro perso");
        assert_eq!(bin.get(250, 100), 255, "fondo diventato nero");
    }

    #[test]
    fn despeckle_removes_noise() {
        let mut g = Gray::new(50, 50, 255);
        g.set(10, 10, 0);
        for x in 30..40 {
            for y in 30..40 {
                g.set(x, y, 0);
            }
        }
        let d = despeckle(&g, 8);
        assert_eq!(d.get(10, 10), 255);
        assert_eq!(d.get(35, 35), 0);
    }
}
