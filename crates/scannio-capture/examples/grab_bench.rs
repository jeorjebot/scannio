//! Latenza di `grab` e fps di `grab_preview` sulla camera reale.
//! `SCANNIO_CAPTURE=ffmpeg` misura il vecchio percorso.
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    // Con un JPEG come argomento misura solo la decodifica (RGB vs luminanza).
    if let Some(path) = std::env::args().nth(1) {
        use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
        let data = std::fs::read(path)?;
        for cs in [ColorSpace::RGB, ColorSpace::Luma] {
            let t = Instant::now();
            for _ in 0..10 {
                let opts = DecoderOptions::default().jpeg_set_out_colorspace(cs);
                zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(&data), opts)
                    .decode()
                    .map_err(|e| anyhow::anyhow!("{e:?}"))?;
            }
            println!("decode {cs:?}: {:.1} ms", t.elapsed().as_secs_f64() * 100.0);
        }
        return Ok(());
    }
    let t = Instant::now();
    let mut cam = scannio_capture::Camera::open(&Default::default())?;
    println!("open: {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    let mut ms = Vec::new();
    for _ in 0..10 {
        let t = Instant::now();
        cam.grab()?;
        ms.push(t.elapsed().as_secs_f64() * 1e3);
    }
    ms.sort_by(f64::total_cmp);
    println!("grab 8MP: mediana {:.0} ms, max {:.0} ms", ms[5], ms[9]);
    let t = Instant::now();
    for _ in 0..30 {
        cam.grab_preview(520)?;
    }
    println!("preview: {:.1} fps", 30.0 / t.elapsed().as_secs_f64());
    Ok(())
}
