//! Misura la codifica JPEG su un'immagine: `jpegbench <img>`.
fn main() {
    let p = std::env::args().nth(1).unwrap();
    let img = image::open(p).unwrap().to_rgb8();
    let rgb = scannio_core::image::Rgb::from_vec(img.width() as usize, img.height() as usize, img.into_raw());
    for _ in 0..3 {
        let t = std::time::Instant::now();
        let j = scannio_export::encode_jpeg(&rgb, 92).unwrap();
        let t1 = t.elapsed();
        let t = std::time::Instant::now();
        let mut v = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, 92)
            .encode(&rgb.data, rgb.w as u32, rgb.h as u32, image::ExtendedColorType::Rgb8)
            .unwrap();
        println!("jpeg-encoder {:?} ({} KB)  image {:?} ({} KB)", t1, j.len() / 1024, t.elapsed(), v.len() / 1024);
    }
}
