"""Ottimizzazioni: colore in un solo passaggio, binarizzazione parallela,
analisi a bassa risoluzione per il secondo passaggio."""

import pathlib

V = pathlib.Path("crates/scannio-vision/src")

# ----------------------------------------------------------------- illum.rs
p = V / "illum.rs"
t = p.read_text(encoding="utf-8")

anchor = "/// Stira il contrasto fra due percentili"
fused = '''/// Normalizzazione del colore in **un solo passaggio**.
///
/// Fonde il bilanciamento sulla carta e l'appiattimento del fondo: il fondo
/// viene stimato una volta, i guadagni di neutralità dai pixel più luminosi, e
/// il tutto viene applicato con un solo ciclo sui pixel. È la versione veloce
/// di `paper_balance` + `white_balance` + `flatten_rgb`.
pub fn normalize_color(img: &Rgb, strength: f32) -> Rgb {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.001 {
        return img.clone();
    }
    let gray = Gray::from_rgb(img);
    let bg = estimate_background(&gray, 0.07);

    // Stima della carta: istogramma della luminanza (nessun sort).
    let mut hist = [0u32; 256];
    let step = 7;
    let mut sampled = 0u32;
    for v in gray.data.iter().step_by(step) {
        hist[*v as usize] += 1;
        sampled += 1;
    }
    let target = sampled as f32 * 0.92;
    let mut acc = 0f32;
    let mut threshold = 200u8;
    for (i, &count) in hist.iter().enumerate() {
        acc += count as f32;
        if acc >= target {
            threshold = i as u8;
            break;
        }
    }
    let mut sum = [0f64; 3];
    let mut count = 0f64;
    for (i, px) in img.data.chunks_exact(3).enumerate() {
        if i % step != 0 {
            continue;
        }
        if gray.data[i] >= threshold {
            for c in 0..3 {
                sum[c] += px[c] as f64;
            }
            count += 1.0;
        }
    }
    let neutral = if count > 16.0 {
        let mean = [sum[0] / count, sum[1] / count, sum[2] / count];
        let target = (mean[0] + mean[1] + mean[2]) / 3.0;
        [
            (target / mean[0].max(1.0)).clamp(0.6, 1.7) as f32,
            (target / mean[1].max(1.0)).clamp(0.6, 1.7) as f32,
            (target / mean[2].max(1.0)).clamp(0.6, 1.7) as f32,
        ]
    } else {
        [1.0, 1.0, 1.0]
    };

    let mut data = vec![255u8; img.data.len()];
    for i in 0..gray.w * gray.h {
        let b = bg.data[i].max(10) as f32;
        let gain = 255.0 / b;
        let mixed = (1.0 - s) + s * gain;
        for c in 0..3 {
            let g = mixed * (1.0 + (neutral[c] - 1.0) * s);
            data[i * 3 + c] = (img.data[i * 3 + c] as f32 * g)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
    }
    Rgb::from_vec(img.w, img.h, data)
}

/// Come [`paper_balance`] ma con istogramma: nessun ordinamento dei pixel.
pub fn paper_balance_fast(img: &Rgb, strength: f32) -> Rgb {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.001 {
        return img.clone();
    }
    let gray = Gray::from_rgb(img);
    let mut hist = [0u32; 256];
    let mut sampled = 0u32;
    for v in gray.data.iter().step_by(5) {
        hist[*v as usize] += 1;
        sampled += 1;
    }
    let target = sampled as f32 * 0.92;
    let mut acc = 0f32;
    let mut threshold = 200u8;
    for (i, &count) in hist.iter().enumerate() {
        acc += count as f32;
        if acc >= target {
            threshold = i as u8;
            break;
        }
    }
    let mut sum = [0f64; 3];
    let mut count = 0f64;
    for (i, px) in img.data.chunks_exact(3).enumerate() {
        if i % 5 != 0 {
            continue;
        }
        if gray.data[i] >= threshold {
            for c in 0..3 {
                sum[c] += px[c] as f64;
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
        (target / mean[0].max(1.0)).clamp(0.55, 1.8) as f32,
        (target / mean[1].max(1.0)).clamp(0.55, 1.8) as f32,
        (target / mean[2].max(1.0)).clamp(0.55, 1.8) as f32,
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
t = t.replace(anchor, fused, 1)
p.write_text(t, encoding="utf-8", newline="\n")
print("illum: normalize_color + paper_balance_fast")

# --------------------------------------------------------------- binarize.rs
p = V / "binarize.rs"
t = p.read_text(encoding="utf-8")
t = t.replace(
    "use scannio_core::image::{histogram, Integral, Gray};",
    "use rayon::prelude::*;\nuse scannio_core::image::{histogram, Integral, Gray};",
    1,
)

# Sauvola parallela.
old_s = """    let mut data = vec![255u8; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(half);
        let y1 = (y + half + 1).min(h);
        for x in 0..w {
            let x0 = x.saturating_sub(half);
            let x1 = (x + half + 1).min(w);
            let (mean, std) = it.mean_std(x0, y0, x1, y1);
            let t = mean * (1.0 + k * (std / r - 1.0));
            data[y * w + x] = if gray.data[y * w + x] as f32 > t {
                255
            } else {
                0
            };
        }
    }
    Gray::from_vec(w, h, data)"""
new_s = """    let mut data = vec![255u8; w * h];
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
    Gray::from_vec(w, h, data)"""
assert old_s in t
t = t.replace(old_s, new_s, 1)

# Wolf parallela.
old_w = """    let mut data = vec![255u8; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(half);
        let y1 = (y + half + 1).min(h);
        for x in 0..w {
            let x0 = x.saturating_sub(half);
            let x1 = (x + half + 1).min(w);
            let (mean, std) = it.mean_std(x0, y0, x1, y1);
            // Wolf: T = mean - k * (mean - min) * (1 - std / R)
            let t = mean - k * (mean - min_global) * (1.0 - std / 128.0);
            data[y * w + x] = if gray.data[y * w + x] as f32 > t {
                255
            } else {
                0
            };
        }
    }
    Gray::from_vec(w, h, data)"""
new_w = """    let mut data = vec![255u8; w * h];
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
    Gray::from_vec(w, h, data)"""
assert old_w in t
t = t.replace(old_w, new_w, 1)

# Niblack parallela.
old_n = """    let mut data = vec![255u8; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(half);
        let y1 = (y + half + 1).min(h);
        for x in 0..w {
            let x0 = x.saturating_sub(half);
            let x1 = (x + half + 1).min(w);
            let (mean, std) = it.mean_std(x0, y0, x1, y1);
            let t = mean + k * std;
            data[y * w + x] = if gray.data[y * w + x] as f32 > t {
                255
            } else {
                0
            };
        }
    }
    Gray::from_vec(w, h, data)"""
new_n = """    let mut data = vec![255u8; w * h];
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
    Gray::from_vec(w, h, data)"""
assert old_n in t
t = t.replace(old_n, new_n, 1)
p.write_text(t, encoding="utf-8", newline="\n")
print("binarize: parallelo")

# --------------------------------------------------------------- pipeline.rs
p = V / "pipeline.rs"
t = p.read_text(encoding="utf-8")
t = t.replace(
    """        Effect::Color => {
            // Prima la dominante di colore (stimata sulla carta), poi il fondo.
            let pb = illum::paper_balance(&working, 1.0);
            let wb = illum::white_balance(&pb, 0.6);
            illum::flatten_rgb(&wb, 0.9)
        }""",
    """        Effect::Color => illum::normalize_color(&working, 0.92),""",
    1,
)
t = t.replace(
    """        Effect::Grayscale => {
            let balanced = illum::paper_balance(&working, 1.0);""",
    """        Effect::Grayscale => {
            let balanced = illum::paper_balance_fast(&working, 1.0);""",
    1,
)
t = t.replace(
    """        Effect::BlackAndWhite => {
            let balanced = illum::paper_balance(&working, 1.0);""",
    """        Effect::BlackAndWhite => {
            let balanced = illum::paper_balance_fast(&working, 1.0);""",
    1,
)

# Secondo passaggio a bassa risoluzione.
old_second = """    if params.crop == CropMode::Auto {
        if let Some(det2) = detect::detect_page(
            &Gray::from_rgb(&working),
            &detect::DetectConfig::default(),
        ) {"""
new_second = """    if params.crop == CropMode::Auto {
        // Analisi a bassa risoluzione: il rilevamento non ha bisogno degli 8 MP.
        let (small, scale2) = scannio_core::image::downscale_to(&Gray::from_rgb(&working), 1000);
        if let Some(det2) = detect::detect_page(&small, &detect::DetectConfig::default()) {"""
assert old_second in t
t = t.replace(old_second, new_second, 1)

old_apply = """            if geometric && det2.confidence >= 0.30 && (0.35..0.98).contains(&area) {
                let (qw, qh) = det2.quad.size_estimate();
                let (ow, oh) = capped_size(qw, qh, 6000);
                let rect = [
                    P::new(0.0, 0.0),
                    P::new(ow as f32, 0.0),
                    P::new(ow as f32, oh as f32),
                    P::new(0.0, oh as f32),
                ];
                if let Some(h) = H::from_quad_to_quad(&det2.quad.corners(), &rect) {
                    working = warp_rgb(&working, &h, ow, oh, 255);
                }
            }"""
new_apply = """            if geometric && det2.confidence >= 0.30 && (0.35..0.98).contains(&area) {
                let back = |p: P| P::new(p.x / scale2, p.y / scale2);
                let quad_full = Quad::new(
                    back(det2.quad.tl),
                    back(det2.quad.tr),
                    back(det2.quad.br),
                    back(det2.quad.bl),
                );
                let (qw, qh) = quad_full.size_estimate();
                let (ow, oh) = capped_size(qw, qh, 6000);
                let rect = [
                    P::new(0.0, 0.0),
                    P::new(ow as f32, 0.0),
                    P::new(ow as f32, oh as f32),
                    P::new(0.0, oh as f32),
                ];
                if let Some(h) = H::from_quad_to_quad(&quad_full.corners(), &rect) {
                    working = warp_rgb(&working, &h, ow, oh, 255);
                }
            }"""
assert old_apply in t
t = t.replace(old_apply, new_apply, 1)
t = t.replace(
    "use scannio_core::geom::{P, H};",
    "use scannio_core::geom::{Quad, H, P};",
    1,
)
p.write_text(t, encoding="utf-8", newline="\n")
print("pipeline: colore fuso + secondo passaggio ridotto")
