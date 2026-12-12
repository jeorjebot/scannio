//! Velocità dell'OCR al variare dei Tesseract simultanei:
//! `cargo run --release -p scannio-scan --example ocrbench -- <cartella jpg> <pagine> <processi>...`

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use scannio_ocr::OcrConfig;
use scannio_scan::project::{load_jpeg, ocr_words};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let n: usize = args[1].parse().unwrap();
    let mut files: Vec<_> = std::fs::read_dir(&args[0]).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    // Pagine sparse nel libro, non solo le prime.
    let step = (files.len() / n).max(1);
    let files: Vec<_> = files.into_iter().step_by(step).take(n).collect();
    for w in args[2..].iter().map(|s| s.parse::<usize>().unwrap()) {
        let cfg = OcrConfig { single_thread: w > 1, ..Default::default() };
        let next = AtomicUsize::new(0);
        let chars = AtomicUsize::new(0);
        let t = Instant::now();
        std::thread::scope(|s| {
            for _ in 0..w {
                s.spawn(|| {
                    while let Some(p) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let (_, text) = ocr_words(&load_jpeg(p).unwrap(), &cfg).unwrap();
                        chars.fetch_add(text.chars().count(), Ordering::Relaxed);
                    }
                });
            }
        });
        let secs = t.elapsed().as_secs_f32();
        println!(
            "{w:>2} processi: {:.1} pagine/min  ({} pagine in {secs:.1} s, {} caratteri)",
            files.len() as f32 / secs * 60.0,
            files.len(),
            chars.load(Ordering::Relaxed)
        );
    }
}
