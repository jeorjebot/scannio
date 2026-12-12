//! Ripassa gli scatti di un libro nello Scanner vero e conta i versi scelti.
//! Per ogni scatto stampa quarti e tempo. `... --example bookreplay -- <cartella raw>`

use std::collections::BTreeMap;
use std::time::Instant;

use scannio_scan::project::load_jpeg;
use scannio_scan::{ScanOptions, Scanner};

fn main() {
    let dir = std::env::args().nth(1).expect("cartella raw");
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "jpg")).collect();
    files.sort();
    let mut scanner = Scanner::new(ScanOptions { book: true, ..Default::default() });
    let mut count = BTreeMap::new();
    let start = Instant::now();
    for f in &files {
        let frame = load_jpeg(f).unwrap();
        // FLIP=1 simula il libro messo al contrario sul piano.
        let frame = if std::env::var_os("FLIP").is_some() { scannio_core::image::rotate90_rgb(&frame, 2) } else { frame };
        let t = Instant::now();
        let pages = scanner.scan_frame(&frame).unwrap();
        println!("{} {:?} {} ms", f.file_name().unwrap().to_string_lossy(), pages.iter().map(|p| p.rotate_quarters).collect::<Vec<_>>(), t.elapsed().as_millis());
        for p in &pages {
            *count.entry(p.rotate_quarters).or_insert(0u32) += 1;
        }
    }
    println!("quarti->pagine: {count:?}, {} scatti in {:.1} s", files.len(), start.elapsed().as_secs_f32());
}
