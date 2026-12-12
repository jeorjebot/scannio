"""Aggiunge il comando `selftest` al CLI: genera una scena sintetica e la elabora."""

import pathlib

p = pathlib.Path("crates/scannio-cli/src/main.rs")
t = p.read_text(encoding="utf-8")

old_enum = """    /// Compone un PDF da immagini.
    Pdf(PdfArgs),
}"""
new_enum = """    /// Compone un PDF da immagini.
    Pdf(PdfArgs),
    /// Genera una scena sintetica, la elabora e salva i risultati (demo).
    #[command(hide = true)]
    Selftest {
        #[arg(long, default_value = "demo")]
        out: PathBuf,
    },
}"""
assert old_enum in t
t = t.replace(old_enum, new_enum, 1)

old_match = """        Cmd::Pdf(args) => run_pdf(args),
    }
}"""
new_match = """        Cmd::Pdf(args) => run_pdf(args),
        Cmd::Selftest { out } => run_selftest(&out),
    }
}"""
assert old_match in t
t = t.replace(old_match, new_match, 1)

t += '''
// ---------------------------------------------------------------------------
// Self test / demo
// ---------------------------------------------------------------------------

/// Costruisce una scena plausibile: foglio A4 con testo e tabella, visto in
/// prospettiva su un piano scuro con illuminazione non uniforme e rumore.
fn synthetic_photo() -> Rgb {
    let (pw, ph) = (1240usize, 1754usize);
    let mut page = Gray::new(pw, ph, 250);
    // Titolo.
    for y in 110..150 {
        for x in 120..760 {
            page.set(x, y, 25);
        }
    }
    // Paragrafi.
    let mut y = 220;
    for line in 0..42 {
        let len = 520 + ((line * 53) % 380);
        for dy in 0..9 {
            for x in 120..(120 + len).min(pw - 120) {
                page.set(x, y + dy, 40);
            }
        }
        y += 26;
        if y > ph - 200 {
            break;
        }
    }
    // Tabella.
    let top = y + 20;
    for i in 0..5 {
        let yy = top + i * 46;
        for x in 120..1080 {
            page.set(x, yy, 60);
            page.set(x, yy + 1, 60);
        }
    }
    for i in 0..4 {
        let xx = 120 + i * 240;
        for yy in top..top + 4 * 46 {
            page.set(xx, yy, 60);
            page.set(xx + 1, yy, 60);
        }
    }

    // Prospettiva: foglio sul piano, vista da una videocamera leggermente alta.
    let quad = Quad::new(
        P::new(430.0, 150.0),
        P::new(1470.0, 220.0),
        P::new(1390.0, 1120.0),
        P::new(360.0, 1030.0),
    );
    let h = H::from_quad_to_quad(
        &[
            P::new(0.0, 0.0),
            P::new(pw as f32, 0.0),
            P::new(pw as f32, ph as f32),
            P::new(0.0, ph as f32),
        ],
        &quad.corners(),
    )
    .unwrap();
    let (cw, ch) = (1900usize, 1200usize);
    let mut scene = scannio_core::image::warp_gray(
        &page,
        &h,
        cw,
        ch,
        scannio_core::image::Fill::Value(32),
    );
    // Fondo: gradiente + leggera vignettatura + rumore deterministico.
    let mut seed = 0x1234_5678u32;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % 1000) as f32 / 1000.0
    };
    for yy in 0..ch {
        for xx in 0..cw {
            let inside = scannio_vision::detect::point_in_poly(
                &quad.poly(),
                P::new(xx as f32, yy as f32),
            );
            if inside {
                continue;
            }
            let gx = xx as f32 / cw as f32;
            let gy = yy as f32 / ch as f32;
            let vign = 1.0 - 0.35 * ((gx - 0.5).powi(2) + (gy - 0.5).powi(2));
            let v = (26.0 + 34.0 * gx) * vign + 6.0 * rnd();
            scene.set(xx, yy, v.clamp(0.0, 255.0) as u8);
        }
    }
    scene.to_rgb()
}

fn run_selftest(out: &Path) -> Result<()> {
    std::fs::create_dir_all(out)?;
    let photo = synthetic_photo();
    let input = out.join("input.jpg");
    save_jpeg(&input, &photo, 92)?;
    println!("scena sintetica: {}", input.display());

    let color = scannio_vision::process_page(&photo, &ProcessParams::default());
    save_jpeg(&out.join("page_color.jpg"), &color.image, 92)?;
    println!(
        "colore: {}x{} ink={:.3} formato={:?} conf={:.2}",
        color.image.w,
        color.image.h,
        color.analysis.ink_ratio,
        color.analysis.page_format,
        color.analysis.confidence
    );

    let bw_params = ProcessParams {
        effect: Effect::BlackAndWhite,
        ..Default::default()
    };
    let bw = scannio_vision::process_page(&photo, &bw_params);
    save_png(&out.join("page_bw.png"), &bw.image)?;
    println!(
        "b/n: {}x{} ink={:.3}",
        bw.image.w, bw.image.h, bw.analysis.ink_ratio
    );

    let pages = vec![
        PdfPage {
            image: color.image,
            dpi: 300.0,
            text: Vec::new(),
        },
        PdfPage {
            image: bw.image,
            dpi: 300.0,
            text: Vec::new(),
        },
    ];
    let opts = PdfOptions {
        title: "scannio demo".to_string(),
        ..PdfOptions::default()
    };
    write_pdf(&out.join("demo.pdf"), &pages, &opts)?;
    println!("pdf: {}", out.join("demo.pdf").display());
    Ok(())
}
'''

# Import necessari per il self test.
t = t.replace(
    "use scannio_core::geom::Quad;",
    "use scannio_core::geom::{H, P, Quad};",
    1,
)

p.write_text(t, encoding="utf-8", newline="\n")
print("selftest aggiunto")
