"""Stabilizzazione temporale del quadrilatero (EMA) in CLI e GUI."""

import pathlib

# ---------------------------------------------------------------- CLI
C = pathlib.Path("crates/scannio-cli/src/main.rs")
t = C.read_text(encoding="utf-8")

old = """struct AutoTrigger {
    last_quad: Option<Quad>,
    stable: u32,
    armed: bool,
    empty_frames: u32,
}"""
new = """struct AutoTrigger {
    last_quad: Option<Quad>,
    /// Quadrilatero filtrato nel tempo: evita che il riquadro "balli" tra un
    /// fotogramma e l'altro per effetto del rumore del sensore.
    smoothed: Option<[scannio_core::geom::P; 4]>,
    stable: u32,
    armed: bool,
    empty_frames: u32,
}"""
assert old in t
t = t.replace(old, new, 1)

old = """        Self {
            last_quad: None,
            stable: 0,
            armed: true,
            empty_frames: 0,
        }"""
new = """        Self {
            last_quad: None,
            smoothed: None,
            stable: 0,
            armed: true,
            empty_frames: 0,
        }"""
assert old in t
t = t.replace(old, new, 1)

old = """        match det {
            Some(d) if d.confidence >= 0.2 => {
                self.empty_frames = 0;
                let moved = match self.last_quad {
                    Some(prev) => d
                        .quad
                        .corners()"""
new = """        match det {
            Some(d) if d.confidence >= 0.2 => {
                self.empty_frames = 0;
                // Filtro esponenziale sui quattro vertici.
                let corners = d.quad.corners();
                let smoothed = match self.smoothed {
                    None => corners,
                    Some(prev) => {
                        let jump = corners
                            .iter()
                            .zip(prev.iter())
                            .map(|(a, b)| a.dist(*b))
                            .fold(0.0f32, f32::max);
                        let alpha = if jump > 6.0 { 1.0 } else { 0.35 };
                        let mut out = prev;
                        for i in 0..4 {
                            out[i] = prev[i].lerp(corners[i], alpha);
                        }
                        out
                    }
                };
                self.smoothed = Some(smoothed);
                let quad = Quad::new(smoothed[0], smoothed[1], smoothed[2], smoothed[3]);
                let moved = match self.last_quad {
                    Some(prev) => quad
                        .corners()"""
assert old in t
t = t.replace(old, new, 1)

old = """                self.last_quad = Some(d.quad);"""
new = """                self.last_quad = Some(quad);"""
assert old in t
t = t.replace(old, new, 1)
C.write_text(t, encoding="utf-8", newline="\n")
print("cli: EMA")

# ---------------------------------------------------------------- GUI
G = pathlib.Path("crates/scannio-gui/src/main.rs")
t = G.read_text(encoding="utf-8")

old = """    let mut empty_frames = 0u32;
    let mut prev = Instant::now();"""
new = """    let mut empty_frames = 0u32;
    let mut smoothed: Option<[scannio_core::geom::P; 4]> = None;
    let mut prev = Instant::now();"""
assert old in t
t = t.replace(old, new, 1)

old = """        let _ = tx.send(Msg::Preview {
            image: preview,
            quad: det.as_ref().map(|d| d.quad),"""
new = """        // Filtro esponenziale: il riquadro mostrato non deve tremare.
        let shown_quad = det.as_ref().map(|d| {
            let corners = d.quad.corners();
            let sm = match smoothed {
                None => corners,
                Some(p) => {
                    let jump = corners
                        .iter()
                        .zip(p.iter())
                        .map(|(a, b)| a.dist(*b))
                        .fold(0.0f32, f32::max);
                    let alpha = if jump > 6.0 { 1.0 } else { 0.35 };
                    let mut out = p;
                    for i in 0..4 {
                        out[i] = p[i].lerp(corners[i], alpha);
                    }
                    out
                }
            };
            smoothed = Some(sm);
            Quad::new(sm[0], sm[1], sm[2], sm[3])
        });
        if det.is_none() {
            smoothed = None;
        }

        let _ = tx.send(Msg::Preview {
            image: preview,
            quad: shown_quad,"""
assert old in t
t = t.replace(old, new, 1)
G.write_text(t, encoding="utf-8", newline="\n")
print("gui: EMA")
