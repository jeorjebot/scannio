"""Ottimizzazione core: luma veloce, integrale parallelo, remap generico, H::mul."""
import pathlib

root = pathlib.Path(__file__).resolve().parent.parent / "crates" / "scannio-core" / "src"
p = root / "image.rs"
t = p.read_text(encoding="utf-8")


def rep(old, new):
    global t
    assert old in t, old[:80]
    t = t.replace(old, new, 1)


rep('''    pub fn from_rgb(img: &Rgb) -> Self {
        let mut data = Vec::with_capacity(img.w * img.h);
        for px in img.data.chunks_exact(3) {
            // Luma Rec.601: sufficiente per l'analisi strutturale.
            let y = 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
            data.push(y.round().clamp(0.0, 255.0) as u8);
        }
        Self {
            w: img.w,
            h: img.h,
            data,
        }
    }''', '''    pub fn from_rgb(img: &Rgb) -> Self {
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
    }''')

start = t.index("impl Integral {")
end = t.index("    #[inline]\n    fn rect(")
t = t[:start] + '''impl Integral {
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

''' + t[end:]

rep('''/// Rimappa verticalmente una colonna secondo un profilo di spostamento.''', '''/// Bilineare su coordinate in pixel (centri a interi), `fill` fuori dai bordi.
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

/// Rimappa verticalmente una colonna secondo un profilo di spostamento.''')
p.write_text(t, encoding="utf-8")

g = root / "geom.rs"
t = g.read_text(encoding="utf-8")
rep('''    #[inline]
    pub fn apply(&self, p: P) -> P {''', '''    /// Composizione `self ∘ o`: applica prima `o`, poi `self`.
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
    pub fn apply(&self, p: P) -> P {''')
g.write_text(t, encoding="utf-8")
print("ok")
