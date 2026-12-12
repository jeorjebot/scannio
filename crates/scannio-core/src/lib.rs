//! Tipi fondamentali condivisi da tutta la pipeline `scannio`.
//!
//! Il crate non conosce né la cattura né l'export: contiene solo geometria
//! (quadrilateri, omografie) e immagini con le primitive di elaborazione
//! che servono alla visione artificiale.

pub mod geom;
pub mod image;
pub mod types;

pub use geom::{order_quad, Quad, H, P};
pub use image::{Gray, Rgb};
