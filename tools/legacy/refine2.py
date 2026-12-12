"""Affinamenti: deskew iterativo e rettifica di secondo passaggio."""

import pathlib

p = pathlib.Path("crates/scannio-vision/src/pipeline.rs")
t = p.read_text(encoding="utf-8")


def rep(old: str, new: str) -> None:
    global t
    assert old in t, old[:90]
    t = t.replace(old, new, 1)


# 1. Deskew iterativo: ri-stima il residuo dopo la rotazione.
rep(
    """    // 3. Deskew fine.
    if params.deskew {
        let est = deskew::estimate_skew(&Gray::from_rgb(&working), 8.0);
        if est.confidence > 0.18 && est.angle_deg.abs() > 0.04 {
            working = deskew::apply_rgb(&working, est.angle_deg);
            analysis.skew_deg = est.angle_deg;
        }
        log::debug!(
            "deskew: angolo={:.2} conf={:.2}",
            est.angle_deg,
            est.confidence
        );
    }""",
    """    // 3. Deskew fine, iterato: dopo la rotazione si ri-stima il residuo, così
    //    un errore di sottostima al primo giro non resta nel risultato.
    if params.deskew {
        let mut total = 0.0f32;
        for pass in 0..3 {
            let est = deskew::estimate_skew(&Gray::from_rgb(&working), 6.0);
            log::debug!(
                "deskew pass {pass}: angolo={:.2} conf={:.2}",
                est.angle_deg,
                est.confidence
            );
            if est.confidence < 0.15 || est.angle_deg.abs() < 0.08 {
                break;
            }
            working = deskew::apply_rgb(&working, est.angle_deg);
            total += est.angle_deg;
        }
        analysis.skew_deg = total;
    }""",
)

# 2. Rettifica di secondo passaggio sui bordi reali del foglio.
rep(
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
    }""",
    """    // 6. Rettifica di secondo passaggio: la prima passata può essere partita da
    //    un rettangolo approssimato (ipotesi "carta"); qui si cercano i bordi
    //    reali del foglio nell'immagine già raddrizzata e si corregge la
    //    prospettiva residua. È lo schema coarse-to-fine dei detector moderni.
    if params.crop == CropMode::Auto {
        if let Some(det2) = detect::detect_page(
            &Gray::from_rgb(&working),
            &detect::DetectConfig::default(),
        ) {
            let area = det2.area_frac(working.w, working.h);
            let geometric = matches!(det2.method, detect::Method::Hough | detect::Method::Region);
            log::debug!(
                "secondo passaggio: metodo={:?} conf={:.3} area={:.3}",
                det2.method,
                det2.confidence,
                area
            );
            if geometric && det2.confidence >= 0.30 && (0.35..0.98).contains(&area) {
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
            }
        }
    }

    // 6b. Ritaglio sulla regione "carta" (toglie la scrivania residua).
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
    }""",
)

p.write_text(t, encoding="utf-8", newline="\n")
print("pipeline: deskew iterativo + secondo passaggio")
