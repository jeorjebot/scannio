"""Affinamenti: bilanciamento del bianco sulla carta e ritaglio di secondo passaggio."""

import pathlib

V = pathlib.Path("crates/scannio-vision/src")

# ---------------------------------------------------------------- illum.rs
p = V / "illum.rs"
t = p.read_text(encoding="utf-8")
anchor = "/// Stira il contrasto fra due percentili"
new_fn = '''/// Bilanciamento del bianco basato sulla **carta**.
///
/// Le luci a LED di un desk scanner (o l'illuminazione della stanza) danno una
/// dominante che il "gray world" sottostima, perché il foglio occupa solo una
/// parte dell'inquadratura. Qui l'illuminante viene stimato dai pixel più
/// luminosi — cioè la carta — e i canali vengono riportati a un neutro.
pub fn paper_balance(img: &Rgb, strength: f32) -> Rgb {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.001 {
        return img.clone();
    }
    let n = img.w * img.h;
    let mut lum = Vec::with_capacity(n);
    for px in img.data.chunks_exact(3) {
        lum.push(0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32);
    }
    let mut sorted = lum.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // Il 92° percentile della luminanza separa la carta dallo sfondo.
    let thr = sorted[(sorted.len() as f32 * 0.92) as usize];
    let mut sum = [0f64; 3];
    let mut count = 0f64;
    for (i, &l) in lum.iter().enumerate() {
        if l >= thr {
            for c in 0..3 {
                sum[c] += img.data[i * 3 + c] as f64;
            }
            count += 1.0;
        }
    }
    if count < 16.0 {
        return img.clone();
    }
    let mean = [sum[0] / count, sum[1] / count, sum[2] / count];
    let target = (mean[0] + mean[1] + mean[2]) / 3.0;
    let gains = [
        (target / mean[0].max(1.0)).clamp(0.55, 1.8),
        (target / mean[1].max(1.0)).clamp(0.55, 1.8),
        (target / mean[2].max(1.0)).clamp(0.55, 1.8),
    ];
    let mut data = vec![255u8; img.data.len()];
    for (i, px) in img.data.chunks_exact(3).enumerate() {
        for c in 0..3 {
            let g = 1.0 + (gains[c] - 1.0) * s;
            data[i * 3 + c] = (px[c] as f32 * g).round().clamp(0.0, 255.0) as u8;
        }
    }
    Rgb::from_vec(img.w, img.h, data)
}

''' + anchor
assert anchor in t
t = t.replace(anchor, new_fn, 1)
p.write_text(t, encoding="utf-8", newline="\n")
print("illum.rs: paper_balance aggiunto")

# ---------------------------------------------------------------- detect.rs
p = V / "detect.rs"
t = p.read_text(encoding="utf-8")
anchor = "// ---------------------------------------------------------------------------\n// Ipotesi \"carta chiara\""
assert anchor in t
public = '''/// Quadrilatero della regione "carta" (la parte più chiara e compatta).
///
/// Usato anche per un secondo ritaglio dopo la rettifica prospettica, quando
/// l'inquadratura include ancora una striscia di scrivania.
pub fn paper_quad(gray: &Gray) -> Option<Quad> {
    bright_paper_candidate(gray).map(|(q, _)| q)
}

'''
t = t.replace(anchor, public + anchor, 1)
p.write_text(t, encoding="utf-8", newline="\n")
print("detect.rs: paper_quad esposto")

# ---------------------------------------------------------------- pipeline.rs
p = V / "pipeline.rs"
t = p.read_text(encoding="utf-8")


def rep(old, new):
    global t
    assert old in t, old[:80]
    t = t.replace(old, new, 1)


rep(
    """        Effect::Color => {
            let wb = illum::white_balance(&working, 0.85);
            illum::flatten_rgb(&wb, 0.9)
        }""",
    """        Effect::Color => {
            // Prima la dominante di colore (stimata sulla carta), poi il fondo.
            let pb = illum::paper_balance(&working, 1.0);
            let wb = illum::white_balance(&pb, 0.6);
            illum::flatten_rgb(&wb, 0.9)
        }""",
)
rep(
    """        Effect::Grayscale => {
            let g = Gray::from_rgb(&working);""",
    """        Effect::Grayscale => {
            let balanced = illum::paper_balance(&working, 1.0);
            let g = Gray::from_rgb(&balanced);""",
)
rep(
    """        Effect::BlackAndWhite => {
            let g = Gray::from_rgb(&working);""",
    """        Effect::BlackAndWhite => {
            let balanced = illum::paper_balance(&working, 1.0);
            let g = Gray::from_rgb(&balanced);""",
)

# Secondo ritaglio: dopo la rettifica, togli la scrivania rimasta.
rep(
    """    // 6. Rifilo dei margini residui (bordo camera o tela della rotazione).
    if params.crop != CropMode::None {
        working = trim_margins(&working, 0.012);
    }""",
    """    // 6. Secondo ritaglio: dopo la rettifica può restare una striscia di
    //    scrivania ai bordi; la regione "carta" la elimina.
    if params.crop == CropMode::Auto {
        let g = Gray::from_rgb(&working);
        if let Some(q) = detect::paper_quad(&g) {
            let area = q.area() / (working.w * working.h) as f32;
            if (0.45..0.97).contains(&area) {
                let (qw, qh) = q.size_estimate();
                let (ow, oh) = capped_size(qw, qh, 6000);
                let rect = [
                    P::new(0.0, 0.0),
                    P::new(ow as f32, 0.0),
                    P::new(ow as f32, oh as f32),
                    P::new(0.0, oh as f32),
                ];
                if let Some(h) = H::from_quad_to_quad(&q.corners(), &rect) {
                    working = warp_rgb(&working, &h, ow, oh, 255);
                }
            }
        }
    }

    // 7. Rifilo dei margini residui (bordo camera o tela della rotazione).
    if params.crop != CropMode::None {
        working = trim_margins(&working, 0.008);
    }""",
)
rep(
    """    // 7. Metriche.""",
    """    // 8. Metriche.""",
)
p.write_text(t, encoding="utf-8", newline="\n")
print("pipeline.rs: paper balance + secondo ritaglio")
