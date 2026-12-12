"""Collega OCR/duplicati al flusso di cattura e di elaborazione."""

import pathlib

p = pathlib.Path("crates/scannio-cli/src/main.rs")
t = p.read_text(encoding="utf-8")


def rep(old: str, new: str) -> None:
    global t
    assert old in t, old[:110]
    t = t.replace(old, new, 1)


# --- Cattura: stato duplicati e passaggio a capture_one ---
rep(
    """    let mut trigger = AutoTrigger::new();
    let mut pages: Vec<PdfPage> = Vec::new();""",
    """    let mut trigger = AutoTrigger::new();
    let mut duplicates = Duplicates::default();
    let mut pages: Vec<PdfPage> = Vec::new();""",
)
rep(
    """            match capture_one(&frame, &args, &params, saved + 1) {
                Ok((path, page)) => {
                    saved += 1;
                    last_page_at = Instant::now();
                    if let Some(p) = page {
                        pages.push(p);
                    }
                    log::info!("pagina {} salvata: {}", saved, path.display());
                    println!("{}", path.display());
                }
                Err(e) => log::warn!("elaborazione fallita: {e:#}"),
            }""",
    """            match capture_one(&frame, &args, &params, saved + 1, &mut duplicates) {
                Ok(Some((path, page))) => {
                    saved += 1;
                    last_page_at = Instant::now();
                    if let Some(p) = page {
                        pages.push(p);
                    }
                    log::info!("pagina {} salvata: {}", saved, path.display());
                    println!("{}", path.display());
                }
                Ok(None) => log::info!("pagina duplicata: ignorata"),
                Err(e) => log::warn!("elaborazione fallita: {e:#}"),
            }""",
)

# --- capture_one: OCR, duplicati, testo ---
rep(
    """fn capture_one(
    frame: &Rgb,
    args: &CaptureArgs,
    params: &ProcessParams,
    index: u32,
) -> Result<(PathBuf, Option<PdfPage>)> {
    let res = scannio_vision::process_page(frame, params);
    let ext = args.image_format.to_ascii_lowercase();
    let name = format!("page_{index:04}.{}", if ext == "png" { "png" } else { "jpg" });
    let path = args.out.join(name);
    save_raster(&path, &res.image, 92)?;
    let page = args.pdf.as_ref().map(|_| PdfPage {
        image: res.image.clone(),
        dpi: args.quality.dpi,
        text: Vec::new(),
    });
    Ok((path, page))
}""",
    """fn capture_one(
    frame: &Rgb,
    args: &CaptureArgs,
    params: &ProcessParams,
    index: u32,
    duplicates: &mut Duplicates,
) -> Result<Option<(PathBuf, Option<PdfPage>)>> {
    // Con l'OCR attivo l'orientamento lo decide il testo riconosciuto, che è
    // più affidabile dell'analisi geometrica su pagine reali.
    let params = if args.ocr.ocr {
        ProcessParams {
            auto_rotate: false,
            ..params.clone()
        }
    } else {
        params.clone()
    };
    let res = scannio_vision::process_page(frame, &params);
    let (image, ocr_result) = refine_with_ocr(&res.image, &args.ocr);

    if args.ocr.skip_duplicates {
        let hash = scannio_vision::quality::phash(&Gray::from_rgb(&image));
        if duplicates.seen(hash) {
            return Ok(None);
        }
    }

    let ext = args.image_format.to_ascii_lowercase();
    let name = format!("page_{index:04}.{}", if ext == "png" { "png" } else { "jpg" });
    let path = args.out.join(name);
    save_raster(&path, &image, 92)?;
    if let Some(r) = &ocr_result {
        let txt = path.with_extension("txt");
        std::fs::write(&txt, &r.text).ok();
    }
    let text = ocr_result
        .as_ref()
        .map(|r| to_text_words(r, args.quality.dpi))
        .unwrap_or_default();
    let page = args.pdf.as_ref().map(|_| PdfPage {
        image: image.clone(),
        dpi: args.quality.dpi,
        text,
    });
    Ok(Some((path, page)))
}""",
)

# --- Process: stesso trattamento per i file ---
rep(
    """    let mut pages = Vec::new();
    let mut index = 0u32;
    for file in files {
        let img = load_image(&file)?;
        let res = scannio_vision::process_page(&img, &params);""",
    """    let mut pages = Vec::new();
    let mut duplicates = Duplicates::default();
    let mut index = 0u32;
    let params = if args.ocr.ocr {
        ProcessParams {
            auto_rotate: false,
            ..params
        }
    } else {
        params
    };
    for file in files {
        let img = load_image(&file)?;
        let res = scannio_vision::process_page(&img, &params);
        let (image, ocr_result) = refine_with_ocr(&res.image, &args.ocr);
        if args.ocr.skip_duplicates {
            let hash = scannio_vision::quality::phash(&Gray::from_rgb(&image));
            if duplicates.seen(hash) {
                log::info!("duplicato ignorato: {}", file.display());
                continue;
            }
        }""",
)
rep(
    """        let path = args.out.join(format!("{stem}.{ext}"));
        save_raster(&path, &res.image, 92)?;
        println!("{}", path.display());
        if args.pdf.is_some() {
            pages.push(PdfPage {
                image: res.image,
                dpi: args.quality.dpi,
                text: Vec::new(),
            });
        }""",
    """        let path = args.out.join(format!("{stem}.{ext}"));
        save_raster(&path, &image, 92)?;
        if let Some(r) = &ocr_result {
            std::fs::write(path.with_extension("txt"), &r.text).ok();
        }
        println!("{}", path.display());
        if args.pdf.is_some() {
            let text = ocr_result
                .as_ref()
                .map(|r| to_text_words(r, args.quality.dpi))
                .unwrap_or_default();
            pages.push(PdfPage {
                image: image.clone(),
                dpi: args.quality.dpi,
                text,
            });
        }""",
)

p.write_text(t, encoding="utf-8", newline="\n")
print("flow patch ok")
