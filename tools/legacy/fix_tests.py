"""Correzioni dei test (errori di costruzione delle scene sintetiche)."""

import pathlib

V = pathlib.Path("crates/scannio-vision/src")

def patch(name: str, old: str, new: str, count: int = 1) -> None:
    p = V / name
    t = p.read_text(encoding="utf-8")
    if old not in t:
        print(f"{name}: PATTERN NON TROVATO: {old[:60]!r}")
        return
    p.write_text(t.replace(old, new, count), encoding="utf-8", newline="\n")
    print(f"{name}: ok")


# 1. illum: il testo sta nelle righe 25..47, non alla riga 5.
patch("illum.rs", "assert!(f.get(100, 5) < 80, \"testo non conservato: {}\", f.get(100, 5));",
      "assert!(f.get(100, 30) < 80, \"testo non conservato: {}\", f.get(100, 30));")

# 2. pipeline: il foglio sintetico deve stare dentro l'inquadratura 800x600.
patch(
    "pipeline.rs",
    """        let quad = scannio_core::geom::Quad::new(
            P::new(160.0, 60.0),
            P::new(580.0, 100.0),
            P::new(560.0, 620.0),
            P::new(120.0, 580.0),
        );""",
    """        let quad = scannio_core::geom::Quad::new(
            P::new(150.0, 40.0),
            P::new(650.0, 70.0),
            P::new(640.0, 560.0),
            P::new(110.0, 530.0),
        );""",
)

# 3. orient: le "maiuscole" devono stare SOPRA la banda di testo, altrimenti
#    non creano asimmetria (sono già dentro la riga nera).
patch(
    "orient.rs",
    """            // "Maiuscole": massa in alto per distinguere l'orientamento.
            for yy in y..y + 4 {
                for x in 50..70 {
                    g.set(x, yy, 20);
                }
            }""",
    """            // "Maiuscole": massa sopra la riga, per distinguere 0° da 180°.
            for yy in y.saturating_sub(4)..y {
                for x in 50..75 {
                    g.set(x, yy, 20);
                }
            }""",
)

# 4. dewarp: conteggio delle righe scartate per ampiezza insufficiente.
patch(
    "dewarp.rs",
    "        if amp.abs() < 0.5 {\n            continue;\n        }",
    "        if amp.abs() < 0.5 {\n            if used < 3 {\n                eprintln!(\"[dbg dewarp] riga scartata n={} amp={amp:.3}\", line.len());\n            }\n            continue;\n        }",
)
