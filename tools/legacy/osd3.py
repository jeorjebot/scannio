"""Log OSD su una riga sola."""

import pathlib

p = pathlib.Path("crates/scannio-ocr/src/lib.rs")
t = p.read_text(encoding="utf-8")
old_start = t.index('    log::debug!("OSD grezzo:')
old_end = t.index("    parse_osd(&text)")
new = '''    let compact: String = text.lines().collect::<Vec<_>>().join(" | ");
    log::debug!("OSD grezzo: {compact}");
'''
t = t[:old_start] + new + t[old_end:]
p.write_text(t, encoding="utf-8", newline="\n")
print("log ok")
