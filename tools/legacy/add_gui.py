"""Aggiunge il crate GUI al workspace."""

import pathlib

p = pathlib.Path("Cargo.toml")
t = p.read_text(encoding="utf-8")
if "scannio-gui" not in t:
    t = t.replace('    "crates/scannio-cli",', '    "crates/scannio-cli",\n    "crates/scannio-gui",', 1)
    p.write_text(t, encoding="utf-8", newline="\n")
    print("workspace aggiornato")
else:
    print("già presente")
