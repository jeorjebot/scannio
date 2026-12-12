//! Verità sull'orientamento di un progetto: legge ogni pagina nei due versi.
//! Sola lettura. `cargo run --release -p scannio-scan --example orientcheck -- <progetto> [processi]`
//! Stampa CSV: indice;orient;book_page;punteggio_dritta;punteggio_capovolta;stima_geometrica;confidenza

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use scannio_core::image::{downscale_to, rotate90_gray, Gray};
use scannio_ocr::OcrConfig;
use scannio_scan::project::load_jpeg;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = Path::new(&args[0]);
    let workers: usize = args.get(1).map(|s| s.parse().unwrap()).unwrap_or(8);
    let side: usize = args.get(2).map(|s| s.parse().unwrap()).unwrap_or(1400);
    let band: f32 = args.get(3).map(|s| s.parse().unwrap()).unwrap_or(1.0);
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("project.json")).unwrap()).unwrap();
    let pages = json["documents"][0]["pages"].as_array().unwrap();
    let cfg = OcrConfig { single_thread: true, ..Default::default() };
    let score = |g: &Gray| -> f32 {
        scannio_ocr::recognize(&g.to_rgb(), &cfg)
            .map(|r| r.words.iter().map(|w| w.confidence * (w.text.chars().count() as f32 + 1.0)).sum())
            .unwrap_or(0.0)
    };
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while let Some(p) = pages.get(next.load(Ordering::Relaxed)).map(|_| next.fetch_add(1, Ordering::Relaxed)).and_then(|i| pages.get(i).map(|p| (i, p))) {
                    let (i, p) = p;
                    let img = load_jpeg(&dir.join(p["rendered"].as_str().unwrap())).unwrap();
                    let (g, _) = downscale_to(&Gray::from_rgb(&img), side);
                    let est = scannio_vision::orient::detect(&g);
                    // Fascia centrale: il controllo del verso non legge tutta la pagina.
                    let g = if band < 1.0 { g.crop(0, ((g.h as f32) * (0.5 - band / 2.0)) as i32, g.w as i32, ((g.h as f32) * band) as i32) } else { g };
                    let (a, b) = (score(&g), score(&rotate90_gray(&g, 2)));
                    println!("{i};{};{};{a:.0};{b:.0};{};{:.2}", p["orient"], p["book_page"], est.quarters, est.confidence);
                }
            });
        }
    });
}
