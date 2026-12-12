"""Aggiunge alla GUI la modalità --screenshot per catturare il frame renderizzato."""

import pathlib

p = pathlib.Path("crates/scannio-gui/src/main.rs")
t = p.read_text(encoding="utf-8")


def rep(old, new):
    global t
    assert old in t, old[:80]
    t = t.replace(old, new, 1)


# 1. Campi per la modalità screenshot.
rep(
    """    demo: bool,
    show_settings: bool,
}""",
    """    demo: bool,
    show_settings: bool,
    screenshot_path: Option<PathBuf>,
    frames: u32,
    page_format_dirty: bool,
}""",
)

rep(
    """            demo,
            show_settings: true,
        };""",
    """            demo,
            show_settings: true,
            screenshot_path: std::env::args().nth(2).map(PathBuf::from),
            frames: 0,
            page_format_dirty: false,
        };""",
)

# 2. Argomenti: --demo e --screenshot <path>.
rep(
    """    let demo = std::env::args().any(|a| a == "--demo");""",
    """    let args: Vec<String> = std::env::args().collect();
    let demo = args.iter().any(|a| a == "--demo");
    let screenshot = args
        .iter()
        .position(|a| a == "--screenshot")
        .and_then(|i| args.get(i + 1))
        .cloned();
    if let Some(path) = &screenshot {
        std::env::set_var("SCANNIO_SHOT", path);
    }""",
)

# 3. Nel ciclo di update: richiesta e salvataggio.
rep(
    """    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain(ctx);""",
    """    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain(ctx);
        self.frames += 1;
        if self.screenshot_path.is_some() {
            // Il frame deve essere disegnato almeno una volta prima dello scatto.
            if self.frames == 6 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
            let shot = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = shot {
                if let Some(path) = &self.screenshot_path {
                    save_color_image(path, &image);
                    std::process::exit(0);
                }
            }
            ctx.request_repaint();
        }""",
)

# 4. Helper di salvataggio.
rep(
    """fn chip(ui: &mut egui::Ui, text: &str, color: Color32) {""",
    """fn save_color_image(path: &std::path::Path, image: &egui::ColorImage) {
    let (w, h) = (image.size[0] as u32, image.size[1] as u32);
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for px in &image.pixels {
        data.extend_from_slice(&[px.r(), px.g(), px.b(), px.a()]);
    }
    if let Some(buf) = image::RgbaImage::from_raw(w, h, data) {
        let _ = buf.save(path);
    }
}

fn chip(ui: &mut egui::Ui, text: &str, color: Color32) {""",
)

p.write_text(t, encoding="utf-8", newline="\n")
print("screenshot mode ok")
