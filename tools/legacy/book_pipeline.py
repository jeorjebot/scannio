"""Pipeline: fasi riusabili (prepara/completa), spread di libro, dita."""
import pathlib

root = pathlib.Path(__file__).resolve().parent.parent / "crates" / "scannio-vision" / "src"
p = root / "pipeline.rs"
t = p.read_text(encoding="utf-8")


def rep(old, new):
    global t
    assert old in t, old[:80]
    t = t.replace(old, new, 1)


rep('''    /// Rotazione attorno al centro con tela espansa (come `rotate_*`).''',
    '''    /// Sotto-fotogramma verticale `[x0, x0 + w)`: una pagina dello spread.
    fn sub(&self, x0: f32, w: f32) -> Geo {
        let t = H::from_rows([1.0, 0.0, x0 as f64], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        Geo { m: self.m.mul(&t), w, h: self.h, warp: None }
    }

    /// Rotazione attorno al centro con tela espansa (come `rotate_*`).''')

# Fase 1: prepara (rilevamento, rettifica, orientamento).
rep('''/// Come [`process_page`], ma con il quadrilatero del foglio già noto
/// (tipicamente dal rilevamento per sottrazione dello sfondo).
pub fn process_page_with_quad(
    src: &Rgb,
    params: &ProcessParams,
    known_quad: Option<Quad>,
) -> PageResult {
    let t_all = Instant::now();
    let t = Instant::now();
    let mut analysis = PageAnalysis::default();''', '''/// Come [`process_page`], ma con il quadrilatero del foglio già noto
/// (tipicamente dal rilevamento per sottrazione dello sfondo).
pub fn process_page_with_quad(
    src: &Rgb,
    params: &ProcessParams,
    known_quad: Option<Quad>,
) -> PageResult {
    let (geo, an, view, analysis) = prepare(src, params, known_quad);
    finish(src, params, geo, &an, view, analysis, None)
}

/// Libro aperto: trova la piega e restituisce le due pagine (sinistra,
/// destra), ciascuna con il proprio deskew, dewarp e rifilo e con le dita
/// tolte dal margine esterno. Se l'immagine non è uno spread restituisce
/// una sola pagina, come [`process_page_with_quad`].
pub fn process_spread(src: &Rgb, params: &ProcessParams, known_quad: Option<Quad>) -> Vec<PageResult> {
    let (geo, an, view, analysis) = prepare(src, params, known_quad);
    let Some(g) = book::find_gutter(&view) else {
        return vec![finish(src, params, geo, &an, view, analysis, None)];
    };
    let gx = g.x / an.k;
    log::debug!("spread: piega a {gx:.0} px (conf {:.2})", g.confidence);
    let split = g.x.round() as i32;
    let left_view = view.crop(0, 0, split, view.h as i32);
    let right_view = view.crop(split, 0, view.w as i32 - split, view.h as i32);
    let (left, right) = rayon::join(
        || {
            let mut a = analysis.clone();
            a.book_page = 1;
            finish(src, params, geo.sub(0.0, gx), &an, left_view, a, Some(book::Side::Left))
        },
        || {
            let mut a = analysis.clone();
            a.book_page = 2;
            finish(src, params, geo.sub(gx, geo.w - gx), &an, right_view, a, Some(book::Side::Right))
        },
    );
    vec![left, right]
}

/// Rilevamento, rettifica e orientamento: tutto ciò che vale per l'intera
/// inquadratura (una pagina o uno spread).
fn prepare(src: &Rgb, params: &ProcessParams, known_quad: Option<Quad>) -> (Geo, Analysis, Gray, PageAnalysis) {
    let t = Instant::now();
    let mut analysis = PageAnalysis::default();''')

rep('''    log::debug!("tempo rilevamento: {} ms", t.elapsed().as_millis());
    let t = Instant::now();

    let k = ''', '''    log::debug!("tempo rilevamento: {} ms", t.elapsed().as_millis());

    let k = ''')

rep('''    // 2. Orientamento.
    if params.auto_rotate {''', '''    // 2. Orientamento: imposto (pagina già vista, ruotata a mano) o stimato.
    if let Some(q) = params.force_quarters {
        geo.rot90(q % 4);
        view = rotate90_gray(&view, q % 4);
        analysis.rotate_quarters = q % 4;
    } else if params.auto_rotate {''')

rep('''        log::debug!("orientamento: quarti={} conf={:.2}", o.quarters, o.confidence);
    }
''', '''        log::debug!("orientamento: quarti={} conf={:.2}", o.quarters, o.confidence);
    }
    (geo, an, view, analysis)
}

/// Deskew, dewarp, rifilo, render finale e metriche di una pagina.
/// `book` indica il lato della pagina in uno spread (dita sul margine esterno).
fn finish(
    src: &Rgb,
    params: &ProcessParams,
    mut geo: Geo,
    an: &Analysis,
    mut view: Gray,
    mut analysis: PageAnalysis,
    book: Option<book::Side>,
) -> PageResult {
    let t_all = Instant::now();
    let t = Instant::now();
    let k = an.k;
    let render = |geo: &Geo| render(geo, an);
''')

rep('''            geo.rotate(est.angle_deg);
            total += est.angle_deg;
            view = render(&geo, &an);''', '''            geo.rotate(est.angle_deg);
            total += est.angle_deg;
            view = render(&geo);''')
rep('''            geo.warp = Some(grid.scaled(1.0 / k));
            view = render(&geo, &an);''', '''            geo.warp = Some(grid.scaled(1.0 / k));
            view = render(&geo);''')

# Maschera delle dita sul fotogramma già rifilato, a risoluzione di analisi.
rep('''    let map = |x: f32, y: f32| geo.map(x + ox, y + oy);
    let (fw, fh) = (ow as f32, oh as f32);''', '''    let map = |x: f32, y: f32| geo.map(x + ox, y + oy);
    let (fw, fh) = (ow as f32, oh as f32);
    let fingers = book.and_then(|side| {
        book::finger_mask(view.w, view.h, side, |x, y| {
            let (sx, sy) = map((x as f32 + 0.5) / k, (y as f32 + 0.5) / k);
            scannio_core::image::bilinear_rgb_f(src, sx - 0.5, sy - 0.5)
        })
    });
    analysis.fingers_removed = fingers.is_some();
    // Pixel coperti da un dito: carta bianca.
    let finger = |x: usize, y: usize| match &fingers {
        Some(m) => {
            let mx = ((x as f32 * k) as usize).min(m.w - 1);
            let my = ((y as f32 * k) as usize).min(m.h - 1);
            m.data[my * m.w + mx] != 0
        }
        None => false,
    };''')
rep('''            remap_rgb(src, ow, oh, 255, map, |x, y, c| {
                let b = sample_map(&bg, (x as f32 + 0.5) / fw, (y as f32 + 0.5) / fh).max(10.0);''',
    '''            remap_rgb(src, ow, oh, 255, map, |x, y, c| {
                if finger(x, y) {
                    return [255; 3];
                }
                let b = sample_map(&bg, (x as f32 + 0.5) / fw, (y as f32 + 0.5) / fh).max(10.0);''')
rep('''            let out = remap_rgb_to_gray(src, ow, oh, 255, map, |x, y, c| {
                let b = ''', '''            let out = remap_rgb_to_gray(src, ow, oh, 255, map, |x, y, c| {
                if finger(x, y) {
                    return 255;
                }
                let b = ''')
rep('''    let mut image = image;
    if matches!(params.effect, Effect::Color | Effect::Grayscale) {
        scannio_core::image::sharpen_luma(&mut image, 0.7);
    }''', '''    let mut image = image;
    if matches!(params.effect, Effect::Color | Effect::Grayscale) {
        scannio_core::image::sharpen_luma(&mut image, 0.7);
    }
    params.tone.apply(&mut image.data);''')

rep("use crate::{binarize, deskew, detect, dewarp, illum, orient, quality};",
    "use crate::{binarize, book, deskew, detect, dewarp, illum, orient, quality};")
p.write_text(t, encoding="utf-8")

l = root / "lib.rs"
t = l.read_text(encoding="utf-8")
print(t)
