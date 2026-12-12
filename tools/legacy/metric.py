"""Sostituisce la metrica di orientamento con la frazione di righe vuote."""

import pathlib

p = pathlib.Path("crates/scannio-vision/src/orient.rs")
t = p.read_text(encoding="utf-8")

OLD = """fn row_concentration(bin: &Gray) -> f32 {
    let mut hist = vec![0u32; bin.h];
    for y in 0..bin.h {
        let mut c = 0u32;
        for x in 0..bin.w {
            if bin.data[y * bin.w + x] == 0 {
                c += 1;
            }
        }
        hist[y] = c;
    }
    let total: f64 = hist.iter().map(|&v| v as f64).sum();
    if total < 100.0 {
        return 0.0;
    }
    let sum_sq: f64 = hist.iter().map(|&v| (v as f64) * (v as f64)).sum();
    (sum_sq / (total * total)) as f32
}"""

NEW = """fn row_concentration(bin: &Gray) -> f32 {
    let mut rows = vec![0u32; bin.h];
    let mut max = 0u32;
    for y in 0..bin.h {
        let mut c = 0u32;
        for x in 0..bin.w {
            if bin.data[y * bin.w + x] == 0 {
                c += 1;
            }
        }
        rows[y] = c;
        max = max.max(c);
    }
    if max == 0 {
        return 0.0;
    }
    // Frazione di righe quasi vuote: il testo orizzontale alterna righe piene e
    // spazi bianchi; ruotato di 90° ogni riga attraversa le righe di testo.
    let limit = (max as f32 * 0.05) as u32;
    let blank = rows.iter().filter(|&&v| v < limit).count();
    blank as f32 / rows.len().max(1) as f32
}"""

assert OLD in t
t = t.replace(OLD, NEW, 1)
assert "vertical > horizontal * 1.6" in t
t = t.replace("vertical > horizontal * 1.6", "vertical > horizontal * 1.15", 1)
p.write_text(t, encoding="utf-8", newline="\n")
print("metric replaced")
