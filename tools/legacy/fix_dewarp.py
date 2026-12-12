"""Raggruppamento righe robusto per il dewarp + ritocchi ai test."""

import pathlib

V = pathlib.Path("crates/scannio-vision/src")

def patch(name: str, old: str, new: str) -> None:
    p = V / name
    t = p.read_text(encoding="utf-8")
    if old not in t:
        print(f"{name}: PATTERN NON TROVATO")
        return
    p.write_text(t.replace(old, new, 1), encoding="utf-8", newline="\n")
    print(f"{name}: ok")

OLD_GROUP = """    let avg_h: f32 = chars.iter().map(|c| c.h as f32).sum::<f32>() / chars.len() as f32;
    let mut lines: Vec<Vec<Component>> = Vec::new();
    let mut current: Vec<Component> = Vec::new();
    let mut last_cy = chars[0].cy;
    for c in &chars {
        if !current.is_empty() && (c.cy - last_cy).abs() > avg_h * 1.6 {
            lines.push(std::mem::take(&mut current));
        }
        last_cy = c.cy;
        current.push(*c);
    }
    if !current.is_empty() {
        lines.push(current);
    }
"""

NEW_GROUP = """    let avg_h: f32 = chars.iter().map(|c| c.h as f32).sum::<f32>() / chars.len() as f32;
    let avg_w: f32 = chars.iter().map(|c| c.w as f32).sum::<f32>() / chars.len() as f32;

    // Raggruppamento in righe con union-find sui vicini in x.
    // Un confronto globale sulla y non funziona con pagine curve: la curvatura
    // sposta i caratteri della stessa riga di decine di pixel, mentre due righe
    // adiacenti distano solo ~1,5 volte l'altezza del carattere. Il confronto
    // locale (caratteri vicini orizzontalmente) è invece stabile.
    let count = chars.len();
    let mut parent: Vec<usize> = (0..count).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by(|&a, &b| chars[a].cx.partial_cmp(&chars[b].cx).unwrap());
    for oi in 0..count {
        let i = order[oi];
        let mut oj = oi + 1;
        while oj < count {
            let j = order[oj];
            if chars[j].cx - chars[i].cx > avg_w * 9.0 {
                break;
            }
            if (chars[j].cy - chars[i].cy).abs() < avg_h * 1.15 {
                let ri = root(&mut parent, i);
                let rj = root(&mut parent, j);
                if ri != rj {
                    parent[ri] = rj;
                }
            }
            oj += 1;
        }
    }
    let mut buckets: std::collections::HashMap<usize, Vec<Component>> =
        std::collections::HashMap::new();
    for i in 0..count {
        let r = root(&mut parent, i);
        buckets.entry(r).or_default().push(chars[i]);
    }
    let mut lines: Vec<Vec<Component>> = buckets.into_values().collect();
    lines.sort_by(|a, b| {
        let ay: f32 = a.iter().map(|c| c.cy).sum::<f32>() / a.len().max(1) as f32;
        let by: f32 = b.iter().map(|c| c.cy).sum::<f32>() / b.len().max(1) as f32;
        ay.partial_cmp(&by).unwrap()
    });
"""

patch("dewarp.rs", OLD_GROUP, NEW_GROUP)
patch("dewarp.rs", "    chars.sort_by(|a, b| a.cy.partial_cmp(&b.cy).unwrap());\n\n", "\n")

# Il foglio sintetico è quasi quadrato: l'asserzione sull'orientamento non ha senso.
patch(
    "pipeline.rs",
    """        // La pagina raddrizzata deve essere più alta che larga (A4 verticale).
        assert!(
            res.image.h > res.image.w,
            "orientamento errato: {}x{}",
            res.image.w,
            res.image.h
        );""",
    """        // Il ritaglio deve corrispondere al foglio, non all'intera foto.
        assert!(
            (res.image.w as i32 - 500).abs() < 120 && (res.image.h as i32 - 490).abs() < 130,
            "dimensioni inattese: {}x{}",
            res.image.w,
            res.image.h
        );""",
)

# illum: stampa i valori effettivi per capire l'assert che fallisce.
patch(
    "illum.rs",
    "        assert!((top - bottom).abs() < 40.0, \"fondo non uniforme: {top} vs {bottom}\");",
    "        eprintln!(\"[dbg illum] top={top} bottom={bottom}\");\n        assert!((top - bottom).abs() < 40.0, \"fondo non uniforme: {top} vs {bottom}\");",
)
