"""Dewarp a griglia 2D, fondo piccolo, confidenza orientamento."""
import pathlib

root = pathlib.Path(__file__).resolve().parent.parent / "crates"


def patch(path, pairs):
    p = root / path
    t = p.read_text(encoding="utf-8")
    for old, new in pairs:
        assert old in t, (path, old[:70])
        t = t.replace(old, new, 1)
    p.write_text(t, encoding="utf-8")


patch("scannio-core/src/types.rs", [(
    '''    /// Punteggio di confidenza del rilevamento (0..1).
    pub confidence: f32,''',
    '''    /// Punteggio di confidenza del rilevamento (0..1).
    pub confidence: f32,
    /// Confidenza dell'orientamento geometrico (0..1).
    #[serde(default)]
    pub orient_confidence: f32,''')])

patch("scannio-vision/src/illum.rs", [(
    '''/// Stima del fondo/illuminazione a bassa risoluzione, poi ricampionata.
pub fn estimate_background(gray: &Gray, radius_frac: f32) -> Gray {
    let (small, _) = scannio_core::image::downscale_to(gray, 180);
    let r = ((small.w.min(small.h) as f32) * radius_frac).round().max(1.0) as usize;
    // Chiusura: la dilatazione elimina il testo scuro, l'erosione ripristina i bordi.
    let closed = erode(&dilate(&small, r), r);
    let smooth = gaussian_blur(&closed, (r as f32 * 0.6).max(1.0));
    resize_bilinear(&smooth, gray.w, gray.h)
}''',
    '''/// Fondo/illuminazione a bassa risoluzione (~180 px), non ricampionato:
/// la pipeline lo campiona direttamente durante il render finale.
pub fn background_small(gray: &Gray, radius_frac: f32) -> Gray {
    let (small, _) = scannio_core::image::downscale_to(gray, 180);
    let r = ((small.w.min(small.h) as f32) * radius_frac).round().max(1.0) as usize;
    // Chiusura: la dilatazione elimina il testo scuro, l'erosione ripristina i bordi.
    let closed = erode(&dilate(&small, r), r);
    gaussian_blur(&closed, (r as f32 * 0.6).max(1.0))
}

/// Stima del fondo/illuminazione a bassa risoluzione, poi ricampionata.
pub fn estimate_background(gray: &Gray, radius_frac: f32) -> Gray {
    resize_bilinear(&background_small(gray, radius_frac), gray.w, gray.h)
}''')])

patch("scannio-vision/src/dewarp.rs", [
    (
        '''/// Stima la curvatura della pagina, se abbastanza marcata.
pub fn estimate(gray: &Gray) -> Option<CurvatureField> {
    if gray.w < 200 || gray.h < 200 {
        return None;
    }
    let (small, scale) = downscale_to(gray, 900);''',
        '''/// Campo di spostamento verticale 2D su griglia regolare.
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

    /// Riporta la griglia a un'altra scala (coordinate e spostamenti).
    pub fn scaled(&self, f: f32) -> Grid {
        Grid {
            nx: self.nx,
            ny: self.ny,
            sx: self.sx * f,
            sy: self.sy * f,
            dy: self.dy.iter().map(|v| v * f).collect(),
            amplitude: self.amplitude * f,
        }
    }
}

/// Stima il campo 2D in coordinate di `gray`; `None` se la pagina è piana o
/// se il modello non spiega le righe meglio della pagina piatta.
pub fn estimate_grid(gray: &Gray) -> Option<Grid> {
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
    for i in 0..nx {
        let x = i as f32 * sx;
        let mut m = [[0f64; 4]; 3];
        let mut n = 0usize;
        for f in &fits {
            // Fuori dall'estensione della riga il valore è tenuto costante:
            // pesa meno, per non trascinare i margini.
            let wgt = if x >= f.x0 && x <= f.x1 { 1.0 } else { 0.25 };
            let yv = f.yref as f64;
            let d = (eval(f, x) - f.yref) as f64;
            let row = [yv * yv, yv, 1.0];
            for r in 0..3 {
                for c in 0..3 {
                    m[r][c] += wgt * row[r] * row[c];
                }
                m[r][3] += wgt * row[r] * d;
            }
            n += 1;
        }
        // Regolarizzazione leggera: con poche righe la quadratica degenera
        // verso una retta.
        let reg = 1e-3 * m[2][2].max(1.0);
        m[0][0] += reg * (sh as f64).powi(4) * 1e-6;
        m[1][1] += reg * (sh as f64).powi(2) * 1e-6;
        let coef = if n >= 3 && gauss3(&mut m) {
            [m[0][3], m[1][3], m[2][3]]
        } else {
            [0.0, 0.0, 0.0]
        };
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
    let mut grid = Grid { nx, ny, sx, sy, dy, amplitude: 0.0 };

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
    Some(grid.scaled(1.0 / scale))
}

/// Componenti dei caratteri raggruppate in righe, su una copia ridotta.
/// Restituisce (righe, scala, larghezza, altezza, altezza media carattere).
fn text_lines(gray: &Gray) -> Option<(Vec<Vec<Component>>, f32, usize, usize, f32)> {
    if gray.w < 200 || gray.h < 200 {
        return None;
    }
    let (small, scale) = downscale_to(gray, 1000);'''),
    (
        '''        ay.partial_cmp(&by).unwrap()
    });

    let w = bin.w as f32;''',
        '''        ay.partial_cmp(&by).unwrap()
    });
    Some((lines, scale, bin.w, bin.h, avg_h))
}

/// Stima la curvatura della pagina, se abbastanza marcata.
pub fn estimate(gray: &Gray) -> Option<CurvatureField> {
    let (lines, scale, bw, _, _) = text_lines(gray)?;
    let w = bw as f32;'''),
    (
        '''    // Campo di spostamento: media pesata delle parabole di ogni riga.
    let n = bin.w;''',
        '''    // Campo di spostamento: media pesata delle parabole di ogni riga.
    let n = bw;'''),
]
)
print("ok")
