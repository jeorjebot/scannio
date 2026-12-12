//! Salvataggio di singole immagini RGB in JPEG e PNG.
//!
//! Entrambi i formati usano i codificatori del crate `image`, quindi non
//! servono librerie C esterne (importante sul target GNU senza MSVC).

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::{bail, Context, Result};
use image::codecs::png::PngEncoder;
use image::ImageEncoder;
use scannio_core::image::Rgb;

/// Verifica che l'immagine sia coerente e che le dimensioni siano gestibili.
fn validate(img: &Rgb) -> Result<(u32, u32)> {
    if img.w == 0 || img.h == 0 {
        bail!("immagine con dimensioni nulle ({}x{})", img.w, img.h);
    }
    let expected = img
        .w
        .checked_mul(img.h)
        .and_then(|pixels| pixels.checked_mul(3))
        .context("dimensioni dell'immagine fuori scala")?;
    if img.data.len() != expected {
        bail!(
            "buffer RGB incoerente: attesi {expected} byte, trovati {} ({}x{})",
            img.data.len(),
            img.w,
            img.h
        );
    }
    let width = u32::try_from(img.w).context("larghezza immagine troppo grande")?;
    let height = u32::try_from(img.h).context("altezza immagine troppo grande")?;
    Ok((width, height))
}

/// Scrive `img` come JPEG con la qualità indicata (1..=100, valori esterni
/// vengono limitati all'intervallo).
///
/// Il codificatore di `image` 0.25 usa fattori di campionamento 1x1 per tutti i
/// canali, quindi il file è 4:4:4 senza sottocampionamento della crominanza:
/// adatto a testo e bordi netti.
pub fn save_jpeg(path: &Path, img: &Rgb, quality: u8) -> Result<()> {
    let (width, height) = validate(img)?;
    if width > 65_535 || height > 65_535 {
        bail!("immagine troppo grande per JPEG ({width}x{height}, massimo 65535)");
    }
    let data = encode_jpeg(img, quality)?;
    let file = File::create(path)
        .with_context(|| format!("impossibile creare il JPEG {}", path.display()))?;
    let mut out = BufWriter::new(file);
    out.write_all(&data).context("scrittura JPEG non riuscita")?;
    out.flush().context("scrittura JPEG non riuscita")?;
    log::debug!(
        "JPEG scritto: {} ({}x{}, qualità {})",
        path.display(),
        width,
        height,
        quality.clamp(1, 100)
    );
    Ok(())
}

/// Scrive `img` come PNG RGB a 8 bit per canale.
pub fn save_png(path: &Path, img: &Rgb) -> Result<()> {
    let (width, height) = validate(img)?;
    let file = File::create(path)
        .with_context(|| format!("impossibile creare il PNG {}", path.display()))?;
    let mut out = BufWriter::new(file);
    PngEncoder::new(&mut out)
        .write_image(
            &img.data,
            width,
            height,
            image::ExtendedColorType::Rgb8,
        )
        .context("codifica PNG non riuscita")?;
    out.flush().context("scrittura PNG non riuscita")?;
    log::debug!("PNG scritto: {} ({width}x{height})", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{contains, unique_file};
    use std::fs;

    fn sample_image() -> Rgb {
        let mut img = Rgb::new(64, 48, 240);
        for y in 10..30 {
            for x in 5..40 {
                img.set(x, y, [20, 90, 200]);
            }
        }
        img
    }

    #[test]
    fn jpeg_is_written_with_expected_header() {
        let path = unique_file("immagine", "jpg");
        save_jpeg(&path, &sample_image(), 92).expect("scrittura JPEG");
        let data = fs::read(&path).expect("lettura JPEG");
        fs::remove_file(&path).ok();

        assert_eq!(&data[..2], &[0xFF, 0xD8], "marcatore SOI JPEG assente");
        assert!(
            contains(&data, b"JFIF"),
            "intestazione JFIF assente nel JPEG"
        );
        assert!(data.len() > 128, "JPEG troppo piccolo: {} byte", data.len());
    }

    #[test]
    fn png_is_written_with_signature() {
        let path = unique_file("immagine", "png");
        save_png(&path, &sample_image()).expect("scrittura PNG");
        let data = fs::read(&path).expect("lettura PNG");
        fs::remove_file(&path).ok();

        assert_eq!(
            &data[..8],
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
            "firma PNG errata"
        );
        assert!(data.len() > 64, "PNG troppo piccolo: {} byte", data.len());
    }

    #[test]
    fn invalid_image_is_rejected() {
        let path = unique_file("invalida", "png");
        let broken = Rgb {
            w: 10,
            h: 10,
            data: vec![0; 10],
        };
        assert!(save_png(&path, &broken).is_err());
        assert!(save_jpeg(&path, &broken, 80).is_err());
        assert!(!path.exists(), "non deve restare un file parziale");
    }
}

/// Codifica un'immagine in JPEG in memoria (usato dal PDF senza ricodifica).
pub fn encode_jpeg(img: &Rgb, quality: u8) -> anyhow::Result<Vec<u8>> {
    // `jpeg-encoder` con SIMD AVX2: diverse volte più veloce del codificatore
    // di `image`, stessa qualità (4:4:4, nessun sottocampionamento).
    let (width, height) = validate(img)?;
    if width > 65_535 || height > 65_535 {
        anyhow::bail!("immagine troppo grande per JPEG ({width}x{height})");
    }
    let mut buffer = Vec::with_capacity(img.data.len() / 8);
    let mut enc = jpeg_encoder::Encoder::new(&mut buffer, quality.clamp(1, 100));
    enc.set_sampling_factor(jpeg_encoder::SamplingFactor::R_4_4_4);
    enc.encode(&img.data, width as u16, height as u16, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| anyhow::anyhow!("codifica JPEG: {e}"))?;
    Ok(buffer)
}
