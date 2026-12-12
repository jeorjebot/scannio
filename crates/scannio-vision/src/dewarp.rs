//! Dewarping delle pagine curve (libri, riviste, fogli non perfettamente piani).
//!
//! Le righe di testo di una pagina curva sono archi, non rette. Il modulo
//! ricostruisce il campo di spostamento verticale confrontando ogni riga con la
//! propria corda (la retta che unisce i suoi estremi) e rimappa le colonne.
//! Il risultato è un testo con righe orizzontali, senza bisogno di reti neurali.

use scannio_core::image::{downscale_to, Gray, Rgb};

use crate::{binarize, illum};

/// Campo di spostamento verticale per colonna.
#[derive(Clone, Debug, Default)]
pub struct CurvatureField {
    /// Spostamento in pixel (positivo = verso l'alto), alla risoluzione originale.
    pub shift: Vec<f32>,
    /// Ampiezza massima dello spostamento in pixel (0 = pagina piatta).
    pub amplitude: f32,
    /// Numero di righe di testo usate per la stima.
    pub lines: usize,
}

impl CurvatureField {
    pub fn is_flat(&self) -> bool {
        self.amplitude < 2.0 || self.shift.is_empty()
    }
}

#[derive(Clone, Copy)]
struct Component {
    cx: f32,
    cy: f32,
    w: usize,
    h: usize,
}

/// Campo di spostamento verticale 2D su griglia regolare.
///
/// Per il pixel di uscita `(x, y)` la sorgente è `(x, y + dy(x, y))`. A
/// differenza del profilo per colonna, la curvatura può cambiare dall'alto
/// al basso della pagina (tipico dei libri: più marcata vicino al dorso e ai
/// bordi), come nel modello di disparità verticale di Leptonica.
#[derive(Clone, Debug)]
pub struct Grid {
    pub nx: usize,
    pub ny: usize,
    /// Passo dei nodi in pixel.
    pub sx: f32,
    pub sy: f32,
    pub dy: Vec<f32>,
    /// Ampiezza massima della deformazione (pixel, al netto della traslazione).
    pub amplitude: f32,
    /// Srotolamento orizzontale: per `xs.len()` ascisse di uscita equispaziate
    /// su `out_w`, l'ascissa sorgente. `None` = pagina piana in orizzontale.
    pub xs: Option<Vec<f32>>,
    /// Larghezza della pagina srotolata (≥ larghezza sorgente).
    pub out_w: f32,
}

impl Grid {
    #[inline]
    pub fn dy(&self, x: f32, y: f32) -> f32 {
        let gx = (x / self.sx).clamp(0.0, (self.nx - 1) as f32 - 1e-3);
        let gy = (y / self.sy).clamp(0.0, (self.ny - 1) as f32 - 1e-3);
        let (i, j) = (gx as usize, gy as usize);
        let (tx, ty) = (gx - i as f32, gy - j as f32);
        let p = |a: usize, b: usize| self.dy[b * self.nx + a];
        let top = p(i, j) + (p(i + 1, j) - p(i, j)) * tx;
        let bot = p(i, j + 1) + (p(i + 1, j + 1) - p(i, j + 1)) * tx;
        top + (bot - top) * ty
    }

    /// Ascissa sorgente dell'ascissa di uscita `u` (identità se piana).
    #[inline]
    pub fn src_x(&self, u: f32) -> f32 {
        match &self.xs {
            Some(xs) => {
                let n = xs.len();
                let g = (u / self.out_w * (n - 1) as f32).clamp(0.0, (n - 1) as f32 - 1e-3);
                let i = g as usize;
                xs[i] + (xs[i + 1] - xs[i]) * (g - i as f32)
            }
            None => u,
        }
    }

    /// Riporta la griglia a un'altra scala (coordinate e spostamenti).
    pub fn scaled(&self, f: f32) -> Grid {
        Grid {
            nx: self.nx,
            ny: self.ny,
            sx: self.sx * f,
            sy: self.sy * f,
            dy: self.dy.iter().map(|v| v * f).collect(),
            amplitude: self.amplitude * f,
            xs: self.xs.as_ref().map(|xs| xs.iter().map(|v| v * f).collect()),
            out_w: self.out_w * f,
        }
    }
}

/// Tabella inversa della lunghezza d'arco di un profilo d'altezza `z`
/// campionato ogni `step` pixel: per `m` ascisse di uscita equispaziate
/// restituisce l'ascissa sorgente, più la larghezza srotolata.
pub fn unroll_table(z: &[f32], step: f32, m: usize) -> (Vec<f32>, f32) {
    let mut u = vec![0f32; z.len()];
    for i in 1..z.len() {
        let dz = (z[i] - z[i - 1]) / step;
        u[i] = u[i - 1] + step * (1.0 + dz * dz).sqrt();
    }
    let total = *u.last().unwrap_or(&0.0);
    let mut xs = Vec::with_capacity(m);
    let mut i = 0;
    for j in 0..m {
        let target = total * j as f32 / (m - 1) as f32;
        while i + 2 < u.len() && u[i + 1] < target {
            i += 1;
        }
        let span = (u[i + 1] - u[i]).max(1e-6);
        let t = ((target - u[i]) / span).clamp(0.0, 1.0);
        xs.push((i as f32 + t) * step);
    }
    (xs, total)
}

/// Stima il campo 2D in coordinate di `gray`; `None` se la pagina è piana o
/// se il modello non spiega le righe meglio della pagina piatta.
///
/// `focal` è la focale della camera in pixel di `gray`: serve a ricavare la
/// curvatura della superficie dalla disparità verticale. Con la camera
/// dall'alto, un punto più basso del piano appare più vicino al centro:
/// lo spostamento verticale cresce linearmente con la distanza dalla mezzeria
/// e la pendenza vale `z(x) / focal`. Dall'altezza `z(x)` si ottiene la
/// lunghezza d'arco, cioè quanto la pagina è compressa vicino al dorso.
/// `unroll` abilita lo srotolamento orizzontale (solo libri: su un foglio
/// singolo non c'è dorso e un'arricciatura lo attiverebbe a torto).
pub fn estimate_grid(gray: &Gray, focal: f32, unroll: bool) -> Option<Grid> {
    let (lines, scale, sw, sh, avg_h) = text_lines(gray)?;
    struct Fit {
        a: f64,
        b: f64,
        c: f64,
        x0: f32,
        x1: f32,
        yref: f32,
        pts: Vec<(f32, f32)>,
    }
    let eval = |f: &Fit, x: f32| {
        let x = x.clamp(f.x0, f.x1) as f64;
        (f.a * x * x + f.b * x + f.c) as f32
    };
    let mut fits: Vec<Fit> = Vec::new();
    for line in &lines {
        if line.len() < 6 {
            continue;
        }
        let x0 = line.iter().map(|c| c.cx).fold(f32::MAX, f32::min);
        let x1 = line.iter().map(|c| c.cx).fold(f32::MIN, f32::max);
        if x1 - x0 < sw as f32 * 0.25 {
            continue;
        }
        let (mut s0, mut s1, mut s2, mut s3, mut s4) = (0f64, 0f64, 0f64, 0f64, 0f64);
        let (mut sy0, mut sy1, mut sy2) = (0f64, 0f64, 0f64);
        for c in line {
            let (x, y) = (c.cx as f64, c.cy as f64);
            s0 += 1.0;
            s1 += x;
            s2 += x * x;
            s3 += x * x * x;
            s4 += x * x * x * x;
            sy0 += y;
            sy1 += x * y;
            sy2 += x * x * y;
        }
        let mut m = [[s4, s3, s2, sy2], [s3, s2, s1, sy1], [s2, s1, s0, sy0]];
        if !gauss3(&mut m) {
            continue;
        }
        let mut f = Fit {
            a: m[0][3],
            b: m[1][3],
            c: m[2][3],
            x0,
            x1,
            yref: 0.0,
            pts: line.iter().map(|c| (c.cx, c.cy)).collect(),
        };
        let rms = (f.pts.iter().map(|&(x, y)| (y - eval(&f, x)).powi(2)).sum::<f32>()
            / f.pts.len() as f32)
            .sqrt();
        if rms > avg_h * 0.35 {
            continue;
        }
        f.yref = 0.0;
        fits.push(f);
    }
    if fits.len() < 4 {
        return None;
    }
    // Riferimento: ogni riga diventa orizzontale all'altezza che ha al centro
    // del blocco di testo.
    let mut mids: Vec<f32> = fits.iter().map(|f| (f.x0 + f.x1) / 2.0).collect();
    mids.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let xc = mids[mids.len() / 2];
    for f in fits.iter_mut() {
        f.yref = eval(f, xc);
    }
    let ymin = fits.iter().map(|f| f.yref).fold(f32::MAX, f32::min);
    let ymax = fits.iter().map(|f| f.yref).fold(f32::MIN, f32::max);

    // Per ogni colonna della griglia: disparità come quadratica in Y.
    let (nx, ny) = (24usize, 24usize);
    let sx = sw as f32 / (nx - 1) as f32;
    let sy = sh as f32 / (ny - 1) as f32;
    let mut dy = vec![0f32; nx * ny];
    let yc = ((ymin + ymax) / 2.0) as f64;
    let mut slope = vec![0f32; nx];
    // Colonne attraversate da almeno 3 righe: lì la pendenza è misurata,
    // altrove (margini senza testo) la superficie va estrapolata.
    let mut covered = vec![false; nx];
    for i in 0..nx {
        let x = i as f32 * sx;
        covered[i] = fits.iter().filter(|f| x >= f.x0 && x <= f.x1).count() >= 3;
        let mut m = [[0f64; 4]; 3];
        let mut n = 0usize;
        for f in &fits {
            // Disparità locale: media dei caratteri della riga vicini alla
            // colonna. La parabola dell'intera riga appiattisce il calo
            // ripido vicino al dorso; serve solo dove mancano caratteri.
            // Fuori dall'estensione della riga pesa poco.
            let near: Vec<f32> = f.pts.iter().filter(|p| (p.0 - x).abs() <= sx).map(|p| p.1).collect();
            let (wgt, d) = if near.len() >= 2 {
                (1.0, near.iter().sum::<f32>() / near.len() as f32 - f.yref)
            } else if x >= f.x0 && x <= f.x1 {
                (0.5, eval(f, x) - f.yref)
            } else {
                (0.25, eval(f, x) - f.yref)
            };
            let (yv, d) = (f.yref as f64, d as f64);
            let row = [yv * yv, yv, 1.0];
            for r in 0..3 {
                for c in 0..3 {
                    m[r][c] += wgt * row[r] * row[c];
                }
                m[r][3] += wgt * row[r] * d;
            }
            n += 1;
        }
        let coef = if n >= 3 && gauss3(&mut m) {
            [m[0][3], m[1][3], m[2][3]]
        } else {
            [0.0, 0.0, 0.0]
        };
        slope[i] = (2.0 * coef[0] * yc + coef[1]) as f32;
        for j in 0..ny {
            let yv = (j as f32 * sy).clamp(ymin, ymax) as f64;
            dy[j * nx + i] = (coef[0] * yv * yv + coef[1] * yv + coef[2]) as f32;
        }
    }
    // Smussa lungo x e garantisce una mappa monotona lungo y.
    for _ in 0..2 {
        let prev = dy.clone();
        for j in 0..ny {
            for i in 0..nx {
                let l = prev[j * nx + i.saturating_sub(1)];
                let r = prev[j * nx + (i + 1).min(nx - 1)];
                dy[j * nx + i] = 0.25 * l + 0.5 * prev[j * nx + i] + 0.25 * r;
            }
        }
    }
    for i in 0..nx {
        for j in 1..ny {
            let lo = dy[(j - 1) * nx + i] - 0.6 * sy;
            if dy[j * nx + i] < lo {
                dy[j * nx + i] = lo;
            }
        }
    }
    let mut grid = Grid { nx, ny, sx, sy, dy, amplitude: 0.0, xs: None, out_w: sw as f32 };

    // Validazione: le righe devono risultare più dritte che senza modello.
    let (mut before, mut after, mut cnt) = (0f32, 0f32, 0f32);
    for f in &fits {
        for &(x, y) in &f.pts {
            before += (y - f.yref).powi(2);
            after += (y - (f.yref + grid.dy(x, f.yref))).powi(2);
            cnt += 1.0;
        }
    }
    let (before, after) = ((before / cnt).sqrt(), (after / cnt).sqrt());
    let mean = grid.dy.iter().sum::<f32>() / grid.dy.len() as f32;
    grid.amplitude = grid.dy.iter().fold(0f32, |m, v| m.max((v - mean).abs()));
    log::debug!(
        "dewarp: righe={} rms prima={before:.2} dopo={after:.2} ampiezza={:.1}",
        fits.len(),
        grid.amplitude
    );
    if after > before * 0.7 || grid.amplitude < 1.0 {
        return None;
    }
    // Superficie: dalla proiezione y' = y·F/(F−z) la pendenza vale
    // z/(F−z), quindi z = F·p/(1+p) (in pixel della copia ridotta).
    let f_small = focal * scale;
    let mut z: Vec<f32> = slope.iter().map(|&p| f_small * p / (1.0 + p).max(0.2)).collect();
    let prev = z.clone();
    for i in 0..nx {
        z[i] = 0.25 * prev[i.saturating_sub(1)] + 0.5 * prev[i] + 0.25 * prev[(i + 1).min(nx - 1)];
    }
    extrapolate_margins(&mut z, &covered, sx);
    // Lunghezza d'arco. Uno srotolamento oltre il 25% è un errore di stima,
    // non un libro: si ignora la parte orizzontale.
    let (xs, total) = unroll_table(&z, sx, 96);
    let stretch = total / sw as f32;
    log::debug!("dewarp: srotolamento orizzontale {stretch:.3}");
    if unroll && (1.003..1.25).contains(&stretch) {
        grid.xs = Some(xs);
        grid.out_w = total;
    }
    Some(grid.scaled(1.0 / scale))
}

/// Prolunga la superficie nei margini senza testo. Verso il dorso la carta
/// continua a scendere sempre più ripida: si mantiene costante la seconda
/// differenza (curvatura) delle ultime colonne misurate, solo in discesa e
/// con pendenza limitata a 1,5. Dove la carta sale o è piana si tiene il
/// valore costante.
fn extrapolate_margins(z: &mut [f32], covered: &[bool], step: f32) {
    let n = z.len();
    let (Some(first), Some(last)) = (covered.iter().position(|&c| c), covered.iter().rposition(|&c| c)) else {
        return;
    };
    if last < first + 2 {
        return;
    }
    let mut run = |idx: &mut dyn Iterator<Item = usize>, a: usize, b: usize, c: usize| {
        // a = ultimo misurato, b e c i precedenti verso l'interno.
        let mut d = z[a] - z[b];
        let curv = d - (z[b] - z[c]);
        let mut prev = z[a];
        for i in idx {
            if d < 0.0 {
                d = (d + curv.min(0.0)).max(-1.5 * step);
            } else {
                d = 0.0;
            }
            prev += d;
            z[i] = prev;
        }
    };
    run(&mut (0..first).rev(), first, first + 1, first + 2);
    run(&mut (last + 1..n), last, last - 1, last - 2);
}

/// Componenti dei caratteri raggruppate in righe, su una copia ridotta.
/// Restituisce (righe, scala, larghezza, altezza, altezza media carattere).
fn text_lines(gray: &Gray) -> Option<(Vec<Vec<Component>>, f32, usize, usize, f32)> {
    if gray.w < 200 || gray.h < 200 {
        return None;
    }
    let (small, scale) = downscale_to(gray, 1000);
    let flat = illum::flatten(&small, 1.0);
    let bin = binarize::binarize(&flat, &binarize::BinarizeOptions {
        method: binarize::BinarizeMethod::Sauvola,
        window: (small.w.min(small.h) / 25).max(15) | 1,
        k: 0.21,
    });
    let comps = components(&bin);
    let chars: Vec<Component> = comps
        .into_iter()
        .filter(|c| {
            c.h >= 3 && c.h <= 80 && c.w >= 2 && c.w <= 90 && (c.h as f32) > (c.w as f32) * 0.4
        })
        .collect();
    if chars.len() < 40 {
        return None;
    }

    let avg_h: f32 = chars.iter().map(|c| c.h as f32).sum::<f32>() / chars.len() as f32;
    let avg_w: f32 = chars.iter().map(|c| c.w as f32).sum::<f32>() / chars.len() as f32;

    // Raggruppamento in righe con union-find sui vicini in x.
    // Un confronto globale sulla y non funziona con pagine curve: la curvatura
    // sposta i caratteri della stessa riga di decine di pixel, mentre due righe
    // adiacenti distano solo ~1,5 volte l'altezza del carattere. Il confronto
    // locale (caratteri vicini orizzontalmente) è invece stabile.
    let count = chars.len();
    let mut parent: Vec<usize> = (0..count).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by(|&a, &b| chars[a].cx.partial_cmp(&chars[b].cx).unwrap());
    for oi in 0..count {
        let i = order[oi];
        let mut oj = oi + 1;
        while oj < count {
            let j = order[oj];
            if chars[j].cx - chars[i].cx > avg_w * 9.0 {
                break;
            }
            if (chars[j].cy - chars[i].cy).abs() < avg_h * 1.15 {
                let ri = root(&mut parent, i);
                let rj = root(&mut parent, j);
                if ri != rj {
                    parent[ri] = rj;
                }
            }
            oj += 1;
        }
    }
    let mut buckets: std::collections::HashMap<usize, Vec<Component>> =
        std::collections::HashMap::new();
    for i in 0..count {
        let r = root(&mut parent, i);
        buckets.entry(r).or_default().push(chars[i]);
    }
    let mut lines: Vec<Vec<Component>> = buckets.into_values().collect();
    lines.sort_by(|a, b| {
        let ay: f32 = a.iter().map(|c| c.cy).sum::<f32>() / a.len().max(1) as f32;
        let by: f32 = b.iter().map(|c| c.cy).sum::<f32>() / b.len().max(1) as f32;
        ay.partial_cmp(&by).unwrap()
    });
    Some((lines, scale, bin.w, bin.h, avg_h))
}

/// Stima la curvatura della pagina, se abbastanza marcata.
pub fn estimate(gray: &Gray) -> Option<CurvatureField> {
    let (lines, scale, bw, _, _) = text_lines(gray)?;
    let w = bw as f32;
    // Per ogni riga: coefficiente quadratico rispetto alla corda.
    let mut deviations: Vec<(f32, f32, f32)> = Vec::new(); // (x0, x1, ampiezza)
    let mut used = 0usize;
    for line in &lines {
        if line.len() < 6 {
            continue;
        }
        let x0 = line.iter().map(|c| c.cx).fold(f32::MAX, f32::min);
        let x1 = line.iter().map(|c| c.cx).fold(f32::MIN, f32::max);
        if x1 - x0 < w * 0.3 {
            continue;
        }
        // Fit quadratico y = a x² + b x + c ai centri dei caratteri.
        let (mut s0, mut s1, mut s2, mut s3, mut s4) = (0f64, 0f64, 0f64, 0f64, 0f64);
        let (mut sy0, mut sy1, mut sy2) = (0f64, 0f64, 0f64);
        for c in line {
            let x = c.cx as f64;
            let y = c.cy as f64;
            s0 += 1.0;
            s1 += x;
            s2 += x * x;
            s3 += x * x * x;
            s4 += x * x * x * x;
            sy0 += y;
            sy1 += x * y;
            sy2 += x * x * y;
        }
        // Risolve il sistema 3x3 con Gauss.
        let mut m = [[s4, s3, s2, sy2], [s3, s2, s1, sy1], [s2, s1, s0, sy0]];
        if !gauss3(&mut m) {
            continue;
        }
        let (a, _b, _c) = (m[0][3], m[1][3], m[2][3]);
        let half = (x1 - x0) / 2.0;
        if half < 1.0 {
            continue;
        }
        // Deviazione massima rispetto alla corda: a*(half)^2 cambiata di segno.
        let amp = -(a as f32) * half * half;
        if amp.abs() < 0.5 {
            continue;
        }
        deviations.push((x0, x1, amp));
        used += 1;
    }
    if used < 3 {
        return None;
    }

    // Campo di spostamento: media pesata delle parabole di ogni riga.
    let n = bw;
    let mut shift = vec![0f32; n];
    let mut weight = vec![0f32; n];
    for (x0, x1, amp) in &deviations {
        let xm = (x0 + x1) / 2.0;
        let half = (x1 - x0) / 2.0;
        let from = (*x0).max(0.0) as usize;
        let to = (*x1).min((n - 1) as f32) as usize;
        for (x, s) in shift.iter_mut().enumerate().take(to + 1).skip(from) {
            let t = (x as f32 - xm) / half;
            let shape = 1.0 - t * t; // parabola normalizzata: 1 al centro, 0 agli estremi
            *s += amp * shape;
            weight[x] += 1.0;
        }
    }
    let mut filled: Vec<f32> = shift
        .iter()
        .zip(weight.iter())
        .map(|(s, w)| if *w > 0.0 { s / w } else { f32::NAN })
        .collect();
    // Interpola i buchi (colonne senza righe) e smussa.
    interpolate_nan(&mut filled);
    let sm = smooth(&filled, (n / 40).max(3));

    // Porta alla risoluzione originale.
    let scaled: Vec<f32> = sm.iter().map(|v| v / scale).collect();
    let amplitude = scaled.iter().fold(0f32, |m, v| m.max(v.abs()));
    Some(CurvatureField {
        shift: scaled,
        amplitude,
        lines: used,
    })
}

/// Applica il campo a un'immagine in scala di grigi.
pub fn apply_gray(gray: &Gray, field: &CurvatureField) -> Gray {
    if field.is_flat() {
        return gray.clone();
    }
    let shift = resample_field(&field.shift, gray.w);
    scannio_core::image::unwarp_columns(gray, &shift)
}

/// Applica il campo a un'immagine RGB (per colonna, tutti i canali).
pub fn apply_rgb(img: &Rgb, field: &CurvatureField) -> Rgb {
    if field.is_flat() {
        return img.clone();
    }
    let shift = resample_field(&field.shift, img.w);
    let (w, h) = (img.w, img.h);
    let mut data = vec![255u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let sy = y as f32 - shift[x];
            if sy < 0.0 || sy > h as f32 - 1.0 {
                continue;
            }
            let y0 = sy.floor() as usize;
            let y1 = (y0 + 1).min(h - 1);
            let t = sy - y0 as f32;
            for c in 0..3 {
                let a = img.data[(y0 * w + x) * 3 + c] as f32;
                let b = img.data[(y1 * w + x) * 3 + c] as f32;
                data[(y * w + x) * 3 + c] = (a + (b - a) * t).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Rgb::from_vec(w, h, data)
}

fn resample_field(field: &[f32], w: usize) -> Vec<f32> {
    if field.len() == w {
        return field.to_vec();
    }
    let mut out = vec![0f32; w];
    for (x, o) in out.iter_mut().enumerate() {
        let pos = x as f32 * (field.len() as f32 - 1.0) / (w.max(2) as f32 - 1.0);
        let i0 = pos.floor() as usize;
        let i1 = (i0 + 1).min(field.len() - 1);
        let t = pos - i0 as f32;
        *o = field[i0] + (field[i1] - field[i0]) * t;
    }
    out
}

fn gauss3(m: &mut [[f64; 4]; 3]) -> bool {
    for col in 0..3 {
        let mut piv = col;
        for r in col + 1..3 {
            if m[r][col].abs() > m[piv][col].abs() {
                piv = r;
            }
        }
        if m[piv][col].abs() < 1e-9 {
            return false;
        }
        m.swap(col, piv);
        let p = m[col][col];
        for c in col..4 {
            m[col][c] /= p;
        }
        for r in 0..3 {
            if r != col {
                let f = m[r][col];
                for c in col..4 {
                    m[r][c] -= f * m[col][c];
                }
            }
        }
    }
    true
}

fn interpolate_nan(v: &mut [f32]) {
    let n = v.len();
    let first = v.iter().position(|x| x.is_finite());
    let last = v.iter().rposition(|x| x.is_finite());
    let (first, last) = match (first, last) {
        (Some(a), Some(b)) => (a, b),
        _ => return,
    };
    for x in 0..first {
        v[x] = v[first];
    }
    for x in last + 1..n {
        v[x] = v[last];
    }
    let mut x = first;
    while x <= last {
        if v[x].is_finite() {
            x += 1;
            continue;
        }
        let start = x;
        let mut end = x;
        while end < n && !v[end].is_finite() {
            end += 1;
        }
        let a = v[start - 1];
        let b = v[end.min(n - 1)];
        let span = (end - start + 1) as f32;
        for (k, i) in (start..end).enumerate() {
            v[i] = a + (b - a) * ((k + 1) as f32 / span);
        }
        x = end;
    }
}

fn smooth(v: &[f32], radius: usize) -> Vec<f32> {
    let n = v.len();
    let mut out = vec![0f32; n];
    for i in 0..n {
        let mut sum = 0f32;
        let mut cnt = 0f32;
        for d in -(radius as i32)..=(radius as i32) {
            let j = i as i32 + d;
            if j >= 0 && (j as usize) < n {
                sum += v[j as usize];
                cnt += 1.0;
            }
        }
        out[i] = sum / cnt.max(1.0);
    }
    out
}

fn components(bin: &Gray) -> Vec<Component> {
    let w = bin.w;
    let h = bin.h;
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut queue: Vec<usize> = Vec::new();
    for start in 0..w * h {
        if seen[start] || bin.data[start] != 0 {
            continue;
        }
        queue.clear();
        queue.push(start);
        seen[start] = true;
        let mut minx = usize::MAX;
        let mut maxx = 0usize;
        let mut miny = usize::MAX;
        let mut maxy = 0usize;
        let mut sx = 0f64;
        let mut sy = 0f64;
        let mut count = 0usize;
        let mut head = 0;
        while head < queue.len() {
            let idx = queue[head];
            head += 1;
            let x = idx % w;
            let y = idx / w;
            minx = minx.min(x);
            maxx = maxx.max(x);
            miny = miny.min(y);
            maxy = maxy.max(y);
            sx += x as f64;
            sy += y as f64;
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
        if count < 4 {
            continue;
        }
        out.push(Component {
            cx: (sx / count as f64) as f32,
            cy: (sy / count as f64) as f32,
            w: maxx - minx + 1,
            h: maxy - miny + 1,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unroll_matches_arc_length() {
        // Arco di cerchio: z = sqrt(R² - (x - c)²), lunghezza nota.
        let (r, c, step) = (300.0f32, 0.0f32, 2.0f32);
        let z: Vec<f32> = (0..=100).map(|i| (r * r - (i as f32 * step - c).powi(2)).sqrt()).collect();
        let (xs, total) = unroll_table(&z, step, 50);
        let exact = r * (200.0f32 / r).asin();
        assert!((total - exact).abs() < 1.0, "arco {total} atteso {exact}");
        assert!(xs[0].abs() < 1e-3 && (xs[49] - 200.0).abs() < 0.5);
        // Dove la superficie è più ripida la stessa uscita copre meno sorgente.
        assert!(xs[49] - xs[48] < xs[1] - xs[0]);
        let flat = unroll_table(&[0.0; 11], 10.0, 5);
        assert!((flat.1 - 100.0).abs() < 1e-3);
    }

    #[test]
    fn flat_page_has_no_curvature() {
        let (w, h) = (700, 900);
        let mut g = Gray::new(w, h, 245);
        for line in 0..30 {
            let y = 60 + line * 26;
            for yy in y..y + 9 {
                for x in 60..600 {
                    g.set(x, yy, 30);
                }
            }
        }
        let f = estimate(&g);
        assert!(f.map(|f| f.is_flat()).unwrap_or(true));
    }

    #[test]
    fn curved_page_is_detected() {
        let (w, h) = (700, 900);
        let mut g = Gray::new(w, h, 245);
        // Righe con curvatura parabolica di 18 px.
        for line in 0..24 {
            let y0 = 60 + line * 30;
            for x in (60..630).step_by(12) {
                let t = (x as f32 - 350.0) / 290.0;
                let dy = 18.0 * (1.0 - t * t);
                for dx in 0..6 {
                    for d in 0..10 {
                        let y = (y0 as f32 + dy) as usize + d;
                        if y < h && x + dx < w {
                            g.set(x + dx, y, 30);
                        }
                    }
                }
            }
        }
        let f = estimate(&g).expect("curvatura non rilevata");
        assert!(f.amplitude > 6.0, "ampiezza {}", f.amplitude);
        let out = apply_gray(&g, &f);
        assert_eq!((out.w, out.h), (w, h));
    }
}
