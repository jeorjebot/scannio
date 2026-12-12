//! Stabilità del rilevamento del foglio su fotogrammi consecutivi.
//! `cargo run --release -p scannio-cli --example detect_frames -- [n] [dir]`
//! legge `n` anteprime a 520 px dalla camera (come la GUI), le salva in
//! `dir` come PGM e stampa il quadrilatero di ognuna. Con `dir` già pieno di
//! PGM, JPG o PNG (`SCANNIO_OFFLINE=1`) rifà solo il rilevamento.
use scannio_core::image::Gray;

fn read_pgm(path: &std::path::Path) -> Gray {
    let data = std::fs::read(path).unwrap();
    let head = String::from_utf8_lossy(&data[..32]).to_string();
    let mut it = head.split_whitespace().skip(1);
    let w: usize = it.next().unwrap().parse().unwrap();
    let h: usize = it.next().unwrap().parse().unwrap();
    Gray::from_vec(w, h, data[data.len() - w * h..].to_vec())
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let n: usize = args.first().and_then(|s| s.parse().ok()).unwrap_or(20);
    let dir = std::path::PathBuf::from(args.get(1).map(String::as_str).unwrap_or("frames"));
    std::fs::create_dir_all(&dir)?;
    let frames: Vec<Gray> = if std::env::var_os("SCANNIO_OFFLINE").is_some() {
        let mut files: Vec<_> = std::fs::read_dir(&dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "pgm" || e == "jpg" || e == "png"))
            .collect();
        files.sort();
        files
            .iter()
            .map(|p| match p.extension().is_some_and(|e| e == "pgm") {
                true => read_pgm(p),
                // Foto a piena risoluzione: lo stesso percorso di `Scanner::scan`.
                false => {
                    let img = image::open(p).unwrap().to_rgb8();
                    let (w, h) = (img.width() as usize, img.height() as usize);
                    Gray::from_rgb(&scannio_core::image::Rgb::from_vec(w, h, img.into_raw()))
                }
            })
            .collect()
    } else {
        let mut cam = scannio_capture::Camera::open(&Default::default())?;
        (0..n)
            .map(|i| {
                let g = cam.grab_preview(520)?;
                let mut data = format!("P5 {} {} 255\n", g.w, g.h).into_bytes();
                data.extend_from_slice(&g.data);
                std::fs::write(dir.join(format!("f{i:03}.pgm")), data)?;
                Ok(g)
            })
            .collect::<anyhow::Result<_>>()?
    };
    let mut prev: Option<scannio_core::geom::Quad> = None;
    let mut max_jump = 0f32;
    for (i, g) in frames.iter().enumerate() {
        let det = scannio_vision::detect_page(g, &Default::default());
        match det {
            Some(d) => {
                let c = d.quad.corners();
                let jump = prev.map_or(0.0, |p| {
                    c.iter().zip(p.corners().iter()).map(|(a, b)| a.dist(*b)).fold(0.0, f32::max)
                });
                max_jump = max_jump.max(jump);
                println!(
                    "{i:3} {:<10} conf {:.3} jump {jump:5.1}  tl ({:.0},{:.0}) tr ({:.0},{:.0}) br ({:.0},{:.0}) bl ({:.0},{:.0})",
                    d.method.as_str(), d.confidence, c[0].x, c[0].y, c[1].x, c[1].y, c[2].x, c[2].y, c[3].x, c[3].y
                );
                prev = Some(d.quad);
            }
            None => println!("{i:3} none"),
        }
    }
    println!("max jump {max_jump:.1} px");
    Ok(())
}
