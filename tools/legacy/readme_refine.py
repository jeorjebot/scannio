"""Aggiorna il README con gli affinamenti e la nuova GUI."""

import pathlib

p = pathlib.Path("README.md")
t = p.read_text(encoding="utf-8")

t = t.replace("Test: `cargo test` — 40 test (core, vision, capture, export, ocr), tutti verdi.",
              "Test: `cargo test` — 43 test (core, vision, capture, export, ocr, scan), tutti verdi.")

t = t.replace(
    "| `scannio-gui` | completo | interfaccia desktop: anteprima live, riquadro, scatto, galleria, PDF |",
    "| `scannio-gui` | completo | interfaccia desktop: anteprima live, riquadro, scatto, galleria, PDF |\n"
    "| `scannio-scan` | completo | orchestrazione condivisa CLI/GUI: orientamento OCR, pipeline, formato carta, PDF |",
)

t += '''

---

## Affinamenti della pipeline (2024-11)

- **Rilevamento**: il candidato "carta" ora è un **quadrilatero approssimato dal
  contorno** (Douglas-Peucker a 4 vertici), non un rettangolo allineato agli
  assi: corregge prospettiva e rotazione insieme.
- **Rettifica di secondo passaggio** (coarse-to-fine) sull'immagine già
  raddrizzata.
- **Orientamento prima del deskew**, con decisione affidata all'OCR quando
  disponibile.
- **Deskew iterato** fino a tre passaggi: il residuo scende sotto 0,1°.
- **Bilanciamento del bianco sulla carta**: elimina le dominanti delle luci a
  LED che il "gray world" lasciava.
- **Formato carta** (`--page-size A4|A3|Letter…`): pagina normalizzata a
  2480×3508 px a 300 dpi, contenuto centrato.
- **PDF senza ricodifica**: i JPEG vengono incorporati così come sono.

Dettagli e riferimenti: [docs/ALGORITHMS.md](docs/ALGORITHMS.md).
'''
p.write_text(t, encoding="utf-8", newline="\n")
print("readme aggiornato")
