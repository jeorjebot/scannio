//! Banco di prova: `cargo run --release -p scannio-scan --example bench -- <out_dir> <effect> <img>...`
//! Elabora ogni immagine 5 volte e stampa il tempo migliore.

use std::time::Instant;

use scannio_core::image::Rgb;
use scannio_core::types::Effect;
use scannio_scan::{ScanOptions, Scanner};

fn main() {
    env_logger::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = std::path::PathBuf::from(&args[0]);
    let effect = Effect::parse(&args[1]).expect("effetto");
    std::fs::create_dir_all(&out).unwrap();
    for path in &args[2..] {
        let t = Instant::now();
        let img = image::open(path).unwrap().to_rgb8();
        let decode = t.elapsed();
        let src = Rgb::from_vec(img.width() as usize, img.height() as usize, img.into_raw());
        let mut best = f64::MAX;
        let mut page = None;
        for _ in 0..5 {
            let mut sc = Scanner::new(ScanOptions { effect, smart_rotate: std::env::var_os("SMART").is_some(), ..Default::default() });
            let t = Instant::now();
            page = sc.scan(&src).unwrap();
            best = best.min(t.elapsed().as_secs_f64() * 1000.0);
        }
        let page = page.unwrap();
        let name = std::path::Path::new(path).file_stem().unwrap().to_string_lossy().to_string();
        std::fs::write(out.join(format!("{name}.jpg")), &page.jpeg).unwrap();
        println!(
            "{name}: {}x{} -> {}x{}  decode {:.0} ms  scan {:.0} ms",
            src.w, src.h, page.image.w, page.image.h, decode.as_secs_f64() * 1000.0, best
        );
    }
}
