//! Algoritmi di visione: rilevamento pagina, deskew, dewarp, illuminazione,
//! binarizzazione, orientamento, controllo qualità e pipeline completa.

pub mod autocap;
pub mod binarize;
pub mod book;
pub mod deskew;
pub mod detect;
pub mod dewarp;
pub mod illum;
pub mod lines;
pub mod orient;
pub mod pipeline;
pub mod quality;

pub use detect::{detect_page, detect_with_background, DetectConfig, Detection, Method};
pub use pipeline::{process_page, process_page_with_quad, process_spread, PageResult};

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
