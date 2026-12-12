//! Scrittura dei risultati: PDF multi-pagina, JPEG, PNG e TIFF.
//!
//! Il crate non dipende da librerie native: il PDF e il TIFF multi-pagina sono
//! composti direttamente, mentre JPEG e PNG usano i codificatori puri del
//! crate `image`. Questo lo rende utilizzabile anche sul target
//! `x86_64-pc-windows-gnu`, dove non è disponibile alcun SDK MSVC.
//!
//! # Esempio
//!
//! ```no_run
//! use scannio_core::image::Rgb;
//! use scannio_export::{write_pdf, PdfOptions, PdfPage, TextWord};
//!
//! # fn main() -> anyhow::Result<()> {
//! let mut image = Rgb::new(1240, 1754, 255);
//! image.set(10, 10, [0, 0, 0]);
//!
//! let page = PdfPage {
//!     image,
//!     dpi: 150.0,
//!     text: vec![TextWord {
//!         text: "Documento di prova".to_string(),
//!         x: 72.0,
//!         y: 72.0,
//!         size: 12.0,
//!     }],
//! };
//!
//! let options = PdfOptions {
//!     title: "Prova".to_string(),
//!     ..PdfOptions::default()
//! };
//! write_pdf(std::path::Path::new("documento.pdf"), &[page], &options)?;
//! # Ok(())
//! # }
//! ```

pub mod pdf;
pub mod raster;
pub mod tiff;

#[cfg(test)]
mod test_support;

pub use pdf::{write_pdf, write_pdf_gray, write_pdf_jpeg, GrayPage, JpegPage, PdfOptions, PdfPage, TextWord};
pub use raster::{encode_jpeg, save_jpeg, save_png};
pub use tiff::save_tiff;

/// Versione del crate, usata dal CLI nelle informazioni di build.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

