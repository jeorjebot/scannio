"""Ripara i file sorgente riscritti da PowerShell in una codifica non UTF-8.

Uso: python tools/fix_encoding.py [file...]
Senza argomenti controlla i sorgenti del workspace.
"""

import pathlib
import sys

DEFAULT_FILES = [
    r"crates\scannio-vision\src\orient.rs",
    r"crates\scannio-vision\src\illum.rs",
    r"crates\scannio-vision\src\dewarp.rs",
    r"crates\scannio-vision\src\pipeline.rs",
    r"crates\scannio-vision\src\quality.rs",
    r"crates\scannio-vision\src\detect.rs",
    r"crates\scannio-vision\src\deskew.rs",
    r"crates\scannio-vision\src\binarize.rs",
    r"crates\scannio-core\src\image.rs",
    r"crates\scannio-core\src\geom.rs",
    r"crates\scannio-core\src\types.rs",
]


def main(argv: list[str]) -> int:
    files = argv[1:] or DEFAULT_FILES
    problems = 0
    for f in files:
        p = pathlib.Path(f)
        if not p.exists():
            print(f"{f}: MANCANTE")
            problems += 1
            continue
        raw = p.read_bytes()
        try:
            raw.decode("utf-8")
            continue
        except UnicodeDecodeError as exc:
            print(f"{f}: non UTF-8 ({exc}); converto da cp1252")
            text = raw.decode("cp1252")
            p.write_text(text, encoding="utf-8", newline="\n")
            problems += 1
    print(f"file riparati: {problems}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
