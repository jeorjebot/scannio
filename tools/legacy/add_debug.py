"""Inserisce stampe diagnostiche temporanee nei punti critici (solo per debug)."""

import pathlib

V = pathlib.Path("crates/scannio-vision/src")

def patch(name: str, old: str, new: str) -> None:
    p = V / name
    t = p.read_text(encoding="utf-8")
    if old not in t:
        print(f"{name}: PATTERN NON TROVATO")
        return
    p.write_text(t.replace(old, new, 1), encoding="utf-8", newline="\n")
    print(f"{name}: patch ok")

patch(
    "pipeline.rs",
    "        let res = process_page(&photo, &params);\n        assert!(res.image.w > 200 && res.image.h > 200);",
    "        let res = process_page(&photo, &params);\n        eprintln!(\n            \"[dbg pipeline] {}x{} ink={:.4} quad={:?} conf={:.3} rot={} skew={:.2}\",\n            res.image.w,\n            res.image.h,\n            res.analysis.ink_ratio,\n            res.analysis.quad.map(|q| (q.size_estimate())),\n            res.analysis.confidence,\n            res.analysis.rotate_quarters,\n            res.analysis.skew_deg\n        );\n        assert!(res.image.w > 200 && res.image.h > 200);",
)

patch(
    "dewarp.rs",
    "    let comps = components(&bin);",
    "    let comps = components(&bin);\n    eprintln!(\"[dbg dewarp] componenti={}\", comps.len());",
)

patch(
    "dewarp.rs",
    "    if used < 3 {\n        return None;\n    }",
    "    eprintln!(\"[dbg dewarp] righe utili={used}\");\n    if used < 3 {\n        return None;\n    }",
)

patch(
    "orient.rs",
    "    let mut best = 0usize;",
    "    eprintln!(\"[dbg orient] scores={scores:?}\");\n    let mut best = 0usize;",
)

patch(
    "illum.rs",
    "        let top = f.get(5, 5) as f32;",
    "        eprintln!(\"[dbg illum] lo={} hi={} mid={}\", g.get(5, 5), g.get(190, 5), g.get(100, 5));\n        let top = f.get(5, 5) as f32;",
)
