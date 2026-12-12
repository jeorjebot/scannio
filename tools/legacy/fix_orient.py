"""Orientamento: asse orizzontale/verticale con margine forte, 180° con bias di riga."""

import pathlib

p = pathlib.Path("crates/scannio-vision/src/orient.rs")
t = p.read_text(encoding="utf-8")


def rep(old: str, new: str) -> None:
    global t
    assert old in t, old[:90]
    t = t.replace(old, new, 1)


rep("""    log::debug!("orient scores={scores:?}");
    let mut best = 0usize;
    for q in 1..4 {
        if scores[q] > scores[best] {
            best = q;
        }
    }
    let mut second = f32::MIN;
    for q in 0..4 {
        if q != best {
            second = second.max(scores[q]);
        }
    }
    let mut confidence = ((scores[best] - second) / scores[best].max(1e-9)).clamp(0.0, 1.0);

    // 0 e 180 (così come 90 e 270) hanno lo stesso profilo: decide la linea di base.
    let rotated = rotate90_gray(&bin, best as u8);
    let baseline = baseline_score(&rotated);
    let quarters = if baseline >= 0.0 {
        best as u8
    } else {
        (best as u8 + 2) % 4
    };
    // L'evidenza della linea di base è l'unico segnale che distingue 0° da 180°:
    // se è forte, la stima è affidabile anche se i profili sono in pareggio.
    let baseline_strength = (baseline.abs() / 0.02).clamp(0.0, 1.0);
    confidence = confidence.max(baseline_strength * 0.9);

    OrientationEstimate {
        quarters,
        confidence,
        baseline_strength,
    }""",
    """    let horizontal = scores[0].max(scores[2]);
    let vertical = scores[1].max(scores[3]);
    log::debug!("orient scores={scores:?} H={horizontal:.5} V={vertical:.5}");

    // Il ribaltamento di 90° viene accettato solo con un margine netto: su una
    // pagina di testo il profilo verticale può risultare leggermente più
    // "concentrato" per ragioni di impaginazione, e non è un documento ruotato.
    let use_vertical = vertical > horizontal * 1.6;
    let axis_best = if use_vertical {
        if scores[1] >= scores[3] {
            1u8
        } else {
            3
        }
    } else if scores[2] > scores[0] {
        // 0 e 180 hanno lo stesso profilo: il pareggio viene risolto sotto.
        0
    } else {
        0
    };

    // 0° vs 180°: dentro ogni riga di testo l'inchiostro è più denso sopra la
    // mezzeria (maiuscole e ascendenti), quindi il baricentro verticale del
    // testo diritto è leggermente negativo (più in alto). Capovolgendo la
    // pagina il segno si inverte.
    let rotated = rotate90_gray(&bin, axis_best);
    let bias = row_ink_bias(&rotated);
    let quarters = if bias >= 0.0 {
        axis_best
    } else {
        (axis_best + 2) % 4
    };
    let baseline_strength = (bias.abs() / 0.08).clamp(0.0, 1.0);
    let axis_margin = if use_vertical {
        (vertical / horizontal.max(1e-9) - 1.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let confidence = (baseline_strength.max(axis_margin * 0.5)).clamp(0.0, 1.0);
    log::debug!(
        "orient axis={axis_best} bias={bias:.4} quarters={quarters} conf={confidence:.2}"
    );

    OrientationEstimate {
        quarters,
        confidence,
        baseline_strength,
    }""",
)

# Sostituisce la vecchia euristica con il bias di riga.
start = t.index("/// Quanto è più \"concentrata\" la linea di base")
end = t.index("struct Comp {", start)
new_fn = """/// Baricentro verticale dell'inchiostro dentro le righe di testo.
///
/// Positivo = inchiostro sopra la mezzeria (testo diritto: maiuscole e
/// ascendenti pesano più delle discese). Negativo = pagina capovolta.
fn row_ink_bias(bin: &Gray) -> f32 {
    let w = bin.w;
    let h = bin.h;
    let mut rows = vec![0u32; h];
    for y in 0..h {
        let mut c = 0u32;
        for x in 0..w {
            if bin.data[y * w + x] == 0 {
                c += 1;
            }
        }
        rows[y] = c;
    }
    let max = rows.iter().copied().max().unwrap_or(0) as f32;
    if max < 5.0 {
        return 0.0;
    }
    let threshold = (max * 0.22) as u32;
    let mut acc = 0f32;
    let mut weight = 0f32;
    let mut band: Option<usize> = None;
    for y in 0..=h {
        let inside = y < h && rows[y] > threshold;
        match (inside, band) {
            (true, None) => band = Some(y),
            (false, Some(start)) => {
                let end = y;
                if end > start + 2 {
                    let center = (start + end) as f32 / 2.0;
                    let half = ((end - start) as f32 / 2.0).max(1.0);
                    for (yy, &count) in rows.iter().enumerate().take(end).skip(start) {
                        let dev = (center - yy as f32) / half;
                        acc += dev * count as f32;
                        weight += count as f32;
                    }
                }
                band = None;
            }
            _ => {}
        }
    }
    if weight < 1.0 {
        0.0
    } else {
        acc / weight
    }
}

"""
t = t[:start] + new_fn + t[end:]
p.write_text(t, encoding="utf-8", newline="\n")
print("orient rewrite ok")
