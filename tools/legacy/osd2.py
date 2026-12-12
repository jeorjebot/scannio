"""Corregge il parser OSD e registra il testo grezzo."""

import pathlib

p = pathlib.Path("crates/scannio-ocr/src/lib.rs")
t = p.read_text(encoding="utf-8")

start = t.index("/// Estrae la rotazione dall")
end = t.index("fn resolve_language(")
new = '''/// Estrae la rotazione dall'output OSD di Tesseract.
///
/// Tesseract stampa `Orientation in degrees` (orientamento del testo) e
/// `Rotate` (rotazione in senso orario da applicare). Si preferisce `Rotate`,
/// che è già nella convenzione del nostro `rotate90`.
pub fn parse_osd(text: &str) -> Option<u8> {
    let mut rotate: Option<u8> = None;
    let mut orientation: Option<i32> = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Rotate:") {
            if let Ok(deg) = rest.trim().parse::<i32>() {
                rotate = Some((((deg.rem_euclid(360)) / 90) % 4) as u8);
            }
        } else if let Some(rest) = line.strip_prefix("Orientation in degrees:") {
            if let Ok(deg) = rest.trim().parse::<i32>() {
                orientation = Some(deg);
            }
        }
    }
    if let Some(r) = rotate {
        return Some(r);
    }
    orientation.map(|deg| ((((360 - deg.rem_euclid(360)) % 360) / 90) % 4) as u8)
}

#[cfg(test)]
mod osd_tests {
    use super::parse_osd;

    #[test]
    fn prefers_rotate_field() {
        let text = "Page number: 0\\nOrientation in degrees: 90\\nRotate: 270\\nScript: Latin\\n";
        assert_eq!(parse_osd(text), Some(3));
    }

    #[test]
    fn falls_back_to_orientation() {
        assert_eq!(parse_osd("Orientation in degrees: 90\\n"), Some(3));
    }

    #[test]
    fn zero_stays_zero() {
        assert_eq!(parse_osd("Orientation in degrees: 0\\nRotate: 0\\n"), Some(0));
    }
}

'''
t = t[:start] + new + t[end:]

# Log del testo grezzo per diagnosi.
t = t.replace(
    """    let text = format!(
        \"{}{}\",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    parse_osd(&text)""",
    """    let text = format!(
        \"{}{}\",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    log::debug!(\"OSD grezzo: {}\", text.replace('\\n', \" | \"));
    parse_osd(&text)""",
    1,
)
p.write_text(t, encoding="utf-8", newline="\n")
print("osd parser ok")
