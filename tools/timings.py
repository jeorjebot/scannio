"""Strumentazione tempi per stadio nella pipeline."""

import pathlib

p = pathlib.Path("crates/scannio-vision/src/pipeline.rs")
t = p.read_text(encoding="utf-8")


def rep(old, new):
    global t
    assert old in t, old[:80]
    t = t.replace(old, new, 1)


rep(
    """pub fn process_page(src: &Rgb, params: &ProcessParams) -> PageResult {
    let mut analysis = PageAnalysis::default();
    let mut working = src.clone();""",
    """pub fn process_page(src: &Rgb, params: &ProcessParams) -> PageResult {
    let t_all = std::time::Instant::now();
    let mut analysis = PageAnalysis::default();
    let mut working = src.clone();""",
)

rep(
    """    // 1. Rilevamento del foglio e rettifica prospettica.
    let mut quad = None;""",
    """    // 1. Rilevamento del foglio e rettifica prospettica.
    let t_stage = std::time::Instant::now();
    let mut quad = None;""",
)

rep(
    """    // 2. Orientamento: prima del deskew, perché entrambi gli algoritmi
    //    assumono righe di testo orizzontali.""",
    """    log::debug!("tempo rilevamento+warp: {} ms", t_stage.elapsed().as_millis());
    let t_stage = std::time::Instant::now();

    // 2. Orientamento: prima del deskew, perché entrambi gli algoritmi
    //    assumono righe di testo orizzontali.""",
)

rep(
    """    // 3. Deskew fine, iterato""",
    """    log::debug!("tempo orientamento: {} ms", t_stage.elapsed().as_millis());
    let t_stage = std::time::Instant::now();

    // 3. Deskew fine, iterato""",
)

rep(
    """    // 4. Dewarping delle pagine curve.""",
    """    log::debug!("tempo deskew: {} ms", t_stage.elapsed().as_millis());
    let t_stage = std::time::Instant::now();

    // 4. Dewarping delle pagine curve.""",
)

rep(
    """    // 5. Illuminazione, colore e binarizzazione.""",
    """    log::debug!("tempo dewarp: {} ms", t_stage.elapsed().as_millis());
    let t_stage = std::time::Instant::now();

    // 5. Illuminazione, colore e binarizzazione.""",
)

rep(
    """    // 6. Rettifica di secondo passaggio""",
    """    log::debug!("tempo effetto: {} ms", t_stage.elapsed().as_millis());
    let t_stage = std::time::Instant::now();

    // 6. Rettifica di secondo passaggio""",
)

rep(
    """    // 8. Metriche.""",
    """    log::debug!("tempo secondo passaggio+ritaglio: {} ms", t_stage.elapsed().as_millis());
    log::debug!("tempo totale pipeline: {} ms", t_all.elapsed().as_millis());

    // 8. Metriche.""",
)

p.write_text(t, encoding="utf-8", newline="\n")
print("timings ok")
