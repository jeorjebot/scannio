"""Cattura: pipe PNG invece di MJPEG (frame delimitati in modo affidabile)."""

import pathlib

p = pathlib.Path("crates/scannio-capture/src/lib.rs")
t = p.read_text(encoding="utf-8")


def rep(old: str, new: str) -> None:
    global t
    assert old in t, old[:100]
    t = t.replace(old, new, 1)


# 1. ffmpeg produce PNG (senza perdita, delimitatori certi).
rep(
    """            "-c:v",
            "mjpeg",
            "-q:v",
            "2",
            "-f",
            "image2pipe",""",
    """            "-c:v",
            "png",
            "-compression_level",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "image2pipe",""",
)

# 2. Estrazione frame: firma PNG + chunk IEND.
rep(
    """/// Estrae il primo JPEG completo dal buffer, consumando i byte usati.
fn extract_jpeg(buffer: &mut Vec<u8>) -> Option<Vec<u8>> {
    let start = buffer.windows(2).position(|w| w == [0xFF, 0xD8])?;
    let end = buffer[start + 2..]
        .windows(2)
        .position(|w| w == [0xFF, 0xD9])?;
    let end = start + 2 + end + 2;
    let frame = buffer[start..end].to_vec();
    buffer.drain(..end);
    Some(frame)
}""",
    """const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
const PNG_IEND: [u8; 8] = [0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82];

/// Estrae il primo PNG completo dal buffer, consumando i byte usati.
///
/// Il JPEG non è affidabile su un pipe: la sequenza `FF D9` può comparire nei
/// dati compressi e produrre frame corrotti. Il PNG ha firma e terminatore
/// univoci, quindi il taglio è esatto.
fn extract_frame(buffer: &mut Vec<u8>) -> Option<Vec<u8>> {
    let start = buffer
        .windows(PNG_SIGNATURE.len())
        .position(|w| w == PNG_SIGNATURE)?;
    let end = buffer[start + PNG_SIGNATURE.len()..]
        .windows(PNG_IEND.len())
        .position(|w| w == PNG_IEND)?;
    let end = start + PNG_SIGNATURE.len() + end + PNG_IEND.len();
    let frame = buffer[start..end].to_vec();
    buffer.drain(..end);
    Some(frame)
}""",
)

rep(
    """            if let Some(frame) = extract_jpeg(&mut self.buffer) {""",
    """            if let Some(frame) = extract_frame(&mut self.buffer) {""",
)
rep(
    """    /// Legge un fotogramma JPEG completo.
    pub fn grab_jpeg(&mut self) -> Result<Vec<u8>> {""",
    """    /// Legge un fotogramma PNG completo.
    pub fn grab_frame(&mut self) -> Result<Vec<u8>> {""",
)

# 3. Decodifica con controllo dei frame corrotti.
rep(
    """    /// Legge e decodifica un fotogramma.
    pub fn grab(&mut self) -> Result<Rgb> {
        let jpeg = self.grab_jpeg()?;
        decode_jpeg(&jpeg)
    }""",
    """    /// Legge e decodifica un fotogramma, scartando quelli evidentemente corrotti.
    pub fn grab(&mut self) -> Result<Rgb> {
        for _ in 0..4 {
            let frame = self.grab_frame()?;
            let img = decode_png(&frame)?;
            if !looks_corrupt(&img) {
                return Ok(img);
            }
            log::warn!("frame danneggiato scartato ({}x{})", img.w, img.h);
        }
        bail!("la camera produce solo frame corrotti")
    }""",
)

rep(
    """/// Decodifica JPEG RGB8.
pub fn decode_jpeg(bytes: &[u8]) -> Result<Rgb> {
    use image::ImageReader;
    let reader = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .context(\"riconoscimento JPEG\")?;
    let img = reader.decode().context(\"decodifica JPEG\")?;
    let rgb = img.to_rgb8();
    Ok(Rgb::from_vec(
        rgb.width() as usize,
        rgb.height() as usize,
        rgb.into_raw(),
    ))
}""",
    """/// Decodifica un frame PNG in RGB8.
pub fn decode_frame(bytes: &[u8]) -> Result<Rgb> {
    use image::ImageReader;
    let reader = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .context(\"riconoscimento immagine\")?;
    let img = reader.decode().context(\"decodifica frame\")?;
    let rgb = img.to_rgb8();
    Ok(Rgb::from_vec(
        rgb.width() as usize,
        rgb.height() as usize,
        rgb.into_raw(),
    ))
}

/// Un frame è sospetto se è quasi tutto nero o ha pochissima varianza.
fn looks_corrupt(img: &Rgb) -> bool {
    if img.w < 16 || img.h < 16 {
        return true;
    }
    let mut dark = 0usize;
    let mut sum = 0u64;
    let step = 7; // campionamento: basta per statistica
    let mut n = 0usize;
    for (i, px) in img.data.chunks_exact(3).enumerate() {
        if i % step != 0 {
            continue;
        }
        n += 1;
        let v = px[0] as u32 + px[1] as u32 + px[2] as u32;
        sum += v as u64;
        if v < 24 {
            dark += 1;
        }
    }
    let n = n.max(1);
    let mean = sum as f32 / (3.0 * n as f32);
    (dark as f32 / n as f32) > 0.6 || mean < 6.0
}""",
)

rep(
    """pub fn save_snapshot(cam: &mut Camera, path: &Path) -> Result<()> {
    let jpeg = cam.grab_jpeg()?;
    let mut f = std::fs::File::create(path).context(\"creazione snapshot\")?;
    f.write_all(&jpeg).context(\"scrittura snapshot\")?;
    Ok(())
}""",
    """pub fn save_snapshot(cam: &mut Camera, path: &Path) -> Result<()> {
    let frame = cam.grab_frame()?;
    let mut f = std::fs::File::create(path).context(\"creazione snapshot\")?;
    f.write_all(&frame).context(\"scrittura snapshot\")?;
    Ok(())
}""",
)

# 4. Test aggiornati.
rep(
    """    #[test]
    fn extracts_frames_from_stream() {
        let mut buf = vec![0u8, 1, 2, 0xFF, 0xD8, 9, 9, 0xFF, 0xD9, 0xFF, 0xD8, 7];
        let f = extract_jpeg(&mut buf).unwrap();
        assert_eq!(f, vec![0xFF, 0xD8, 9, 9, 0xFF, 0xD9]);
        assert_eq!(buf, vec![0xFF, 0xD8, 7]);
        assert!(extract_jpeg(&mut buf).is_none());
    }""",
    """    #[test]
    fn extracts_frames_from_stream() {
        let mut buf: Vec<u8> = vec![0, 1, 2];
        buf.extend_from_slice(&PNG_SIGNATURE);
        buf.extend_from_slice(&[9, 9]);
        buf.extend_from_slice(&PNG_IEND);
        buf.extend_from_slice(&PNG_SIGNATURE);
        buf.extend_from_slice(&[7]);
        let f = extract_frame(&mut buf).unwrap();
        assert_eq!(f.len(), PNG_SIGNATURE.len() + 2 + PNG_IEND.len());
        assert_eq!(buf, {
            let mut v = PNG_SIGNATURE.to_vec();
            v.push(7);
            v
        });
        assert!(extract_frame(&mut buf).is_none());
    }""",
)
rep(
    """    #[test]
    fn decodes_tiny_jpeg() {
        let img = image::RgbImage::from_pixel(1, 1, image::Rgb([255, 255, 255]));
        let mut bytes = Vec::new();
        let mut cursor = std::io::Cursor::new(&mut bytes);
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut cursor, image::ImageFormat::Jpeg)
            .unwrap();
        let decoded = decode_jpeg(&bytes).unwrap();
        assert_eq!((decoded.w, decoded.h), (1, 1));
    }""",
    """    #[test]
    fn decodes_tiny_png() {
        let img = image::RgbImage::from_pixel(32, 32, image::Rgb([255, 255, 255]));
        let mut bytes = Vec::new();
        let mut cursor = std::io::Cursor::new(&mut bytes);
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut cursor, image::ImageFormat::Png)
            .unwrap();
        let decoded = decode_frame(&bytes).unwrap();
        assert_eq!((decoded.w, decoded.h), (32, 32));
        assert!(!looks_corrupt(&decoded));
    }""",
)

p.write_text(t, encoding="utf-8", newline="\n")
print("capture png ok")
