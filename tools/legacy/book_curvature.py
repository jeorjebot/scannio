"""Dewarp: superficie della pagina dalla disparità verticale, srotolamento orizzontale."""
import pathlib

root = pathlib.Path(__file__).resolve().parent.parent / "crates" / "scannio-vision" / "src"
p = root / "dewarp.rs"
t = p.read_text(encoding="utf-8")


def rep(old, new):
    global t
    assert old in t, old[:80]
    t = t.replace(old, new, 1)


rep('''    /// Ampiezza massima della deformazione (pixel, al netto della traslazione).
    pub amplitude: f32,
}
''', '''    /// Ampiezza massima della deformazione (pixel, al netto della traslazione).
    pub amplitude: f32,
    /// Srotolamento orizzontale: per `xs.len()` ascisse di uscita equispaziate
    /// su `out_w`, l'ascissa sorgente. `None` = pagina piana in orizzontale.
    pub xs: Option<Vec<f32>>,
    /// Larghezza della pagina srotolata (≥ larghezza sorgente).
    pub out_w: f32,
}
''')
rep('''    /// Riporta la griglia a un'altra scala (coordinate e spostamenti).
    pub fn scaled(&self, f: f32) -> Grid {
        Grid {
            nx: self.nx,
            ny: self.ny,
            sx: self.sx * f,
            sy: self.sy * f,
            dy: self.dy.iter().map(|v| v * f).collect(),
            amplitude: self.amplitude * f,
        }
    }''', '''    /// Ascissa sorgente dell'ascissa di uscita `u` (identità se piana).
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
    (xs, total)''')

rep('''pub fn estimate_grid(gray: &Gray) -> Option<Grid> {''',
    '''///
/// `focal` è la focale della camera in pixel di `gray`: serve a ricavare la
/// curvatura della superficie dalla disparità verticale. Con la camera
/// dall'alto, un punto più basso del piano appare più vicino al centro:
/// lo spostamento verticale cresce linearmente con la distanza dalla mezzeria
/// e la pendenza vale `z(x) / focal`. Dall'altezza `z(x)` si ottiene la
/// lunghezza d'arco, cioè quanto la pagina è compressa vicino al dorso.
pub fn estimate_grid(gray: &Gray, focal: f32) -> Option<Grid> {''')

rep('''    let mut dy = vec![0f32; nx * ny];''', '''    let mut dy = vec![0f32; nx * ny];
    let yc = ((ymin + ymax) / 2.0) as f64;
    let mut slope = vec![0f32; nx];''')
rep('''        for j in 0..ny {
            let yv = (j as f32 * sy).clamp(ymin, ymax) as f64;''', '''        slope[i] = (2.0 * coef[0] * yc + coef[1]) as f32;
        for j in 0..ny {
            let yv = (j as f32 * sy).clamp(ymin, ymax) as f64;''')
rep('''    let mut grid = Grid { nx, ny, sx, sy, dy, amplitude: 0.0 };''',
    '''    let mut grid = Grid { nx, ny, sx, sy, dy, amplitude: 0.0, xs: None, out_w: sw as f32 };''')
rep('''    if after > before * 0.7 || grid.amplitude < 1.0 {
        return None;
    }''', '''    if after > before * 0.7 || grid.amplitude < 1.0 {
        return None;
    }
    // Superficie: z = focale · pendenza (in pixel della copia ridotta),
    // smussata; poi lunghezza d'arco. Uno srotolamento oltre il 25% è un
    // errore di stima, non un libro: si ignora la parte orizzontale.
    let mut z: Vec<f32> = slope.iter().map(|s| s * focal * scale).collect();
    for _ in 0..3 {
        let prev = z.clone();
        for i in 0..nx {
            z[i] = 0.25 * prev[i.saturating_sub(1)] + 0.5 * prev[i] + 0.25 * prev[(i + 1).min(nx - 1)];
        }
    }
    let (xs, total) = unroll_table(&z, sx, 96);
    let stretch = total / sw as f32;
    log::debug!("dewarp: srotolamento orizzontale {stretch:.3}");
    if (1.003..1.25).contains(&stretch) {
        grid.xs = Some(xs);
        grid.out_w = total;
    }''')
rep('''    #[test]
    fn flat_page_has_no_curvature() {''', '''    #[test]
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
    fn flat_page_has_no_curvature() {''')
p.write_text(t, encoding="utf-8")

q = root / "pipeline.rs"
t = q.read_text(encoding="utf-8")
rep('''        let y = match &self.warp {
            Some(g) => y + g.dy(x, y),
            None => y,
        };''', '''        let (x, y) = match &self.warp {
            Some(g) => {
                let x = g.src_x(x);
                (x, y + g.dy(x, y))
            }
            None => (x, y),
        };''')
rep('''        if let Some(grid) = dewarp::estimate_grid(&view) {
            analysis.curvature = grid.amplitude / k;
            geo.warp = Some(grid.scaled(1.0 / k));''', '''        // Focale tipica di una camera da documenti (~55° di campo) sul lato
        // lungo, riportata alla scala dell'analisi.
        let focal = src.w.max(src.h) as f32 * 0.95 * k;
        if let Some(grid) = dewarp::estimate_grid(&view, focal) {
            analysis.curvature = grid.amplitude / k;
            let grid = grid.scaled(1.0 / k);
            geo.w = grid.out_w;
            geo.warp = Some(grid);''')
q.write_text(t, encoding="utf-8")
print("ok")
