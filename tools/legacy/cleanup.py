"""Pulizia delle stampe di debug e correzione della scena demo."""

import pathlib

V = pathlib.Path("crates")

def patch(path: str, old: str, new: str, must: bool = True) -> None:
    p = pathlib.Path(path)
    t = p.read_text(encoding="utf-8")
    if old not in t:
        if must:
            print(f"{path}: NON TROVATO -> {old[:50]!r}")
        return
    p.write_text(t.replace(old, new, 1), encoding="utf-8", newline="\n")
    print(f"{path}: ok")

# --- dewarp: via i debug ---
patch(
    "crates/scannio-vision/src/dewarp.rs",
    '    eprintln!("[dbg dewarp] componenti={}", comps.len());\n',
    "",
)
patch(
    "crates/scannio-vision/src/dewarp.rs",
    '    eprintln!("[dbg dewarp] righe utili={used}");\n',
    "",
)
patch(
    "crates/scannio-vision/src/dewarp.rs",
    """        if amp.abs() < 0.5 {
            if used < 3 {
                eprintln!("[dbg dewarp] riga scartata n={} amp={amp:.3}", line.len());
            }
            continue;
        }""",
    """        if amp.abs() < 0.5 {
            continue;
        }""",
)
patch("crates/scannio-vision/src/dewarp.rs", "        let n = line.len() as f64;", "        let count = line.len() as f64;")
patch("crates/scannio-vision/src/dewarp.rs", "            s0 += 1.0;", "            s0 += 1.0;")
patch("crates/scannio-vision/src/dewarp.rs", "        let xm = (x0 + x1) / 2.0;\n        let half = (x1 - x0) / 2.0;", "        let half = (x1 - x0) / 2.0;")
patch("crates/scannio-vision/src/dewarp.rs", "            let n = line.len() as f64;", "            let _ = line.len();")

# --- pipeline: via il debug ---
patch(
    "crates/scannio-vision/src/pipeline.rs",
    """        eprintln!(
            "[dbg pipeline] {}x{} ink={:.4} quad={:?} conf={:.3} rot={} skew={:.2}",
            res.image.w,
            res.image.h,
            res.analysis.ink_ratio,
            res.analysis.quad.map(|q| (q.size_estimate())),
            res.analysis.confidence,
            res.analysis.rotate_quarters,
            res.analysis.skew_deg
        );
""",
    "",
)

# --- import inutilizzati ---
patch(
    "crates/scannio-vision/src/illum.rs",
    "use scannio_core::image::{dilate, erode, gaussian_blur, resize_area, resize_bilinear, Gray, Rgb};",
    "use scannio_core::image::{dilate, erode, gaussian_blur, resize_bilinear, Gray, Rgb};",
)
patch(
    "crates/scannio-core/src/geom.rs",
    "            let (l, r) = pts.split_at(best_i);",
    "            let (l, _rest) = pts.split_at(best_i);",
)

# --- scena demo: foglio in verticale e DPI coerenti ---
patch(
    "crates/scannio-cli/src/main.rs",
    """    let quad = Quad::new(
        P::new(430.0, 150.0),
        P::new(1470.0, 220.0),
        P::new(1390.0, 1120.0),
        P::new(360.0, 1030.0),
    );""",
    """    let quad = Quad::new(
        P::new(560.0, 60.0),
        P::new(1430.0, 110.0),
        P::new(1400.0, 1250.0),
        P::new(520.0, 1200.0),
    );""",
)
patch(
    "crates/scannio-cli/src/main.rs",
    "    let color = scannio_vision::process_page(&photo, &ProcessParams::default());",
    """    // La scena sintetica riproduce un A4 fotografato a ~105 dpi.
    let dpi = 105.0;
    let color = scannio_vision::process_page(
        &photo,
        &ProcessParams {
            dpi,
            ..Default::default()
        },
    );""",
)
patch(
    "crates/scannio-cli/src/main.rs",
    """    let bw_params = ProcessParams {
        effect: Effect::BlackAndWhite,
        ..Default::default()
    };""",
    """    let bw_params = ProcessParams {
        effect: Effect::BlackAndWhite,
        dpi,
        ..Default::default()
    };""",
)
patch(
    "crates/scannio-cli/src/main.rs",
    """        PdfPage {
            image: color.image,
            dpi: 300.0,
            text: Vec::new(),
        },
        PdfPage {
            image: bw.image,
            dpi: 300.0,
            text: Vec::new(),
        },""",
    """        PdfPage {
            image: color.image,
            dpi,
            text: Vec::new(),
        },
        PdfPage {
            image: bw.image,
            dpi,
            text: Vec::new(),
        },""",
)
