"""Aggiunge la sezione GUI al README."""

import pathlib

p = pathlib.Path("README.md")
t = p.read_text(encoding="utf-8")

t = t.replace(
    "| `scannio-cli` | completo | `devices`, `formats`, `capture`, `process`, `pdf`, `selftest` |",
    "| `scannio-cli` | completo | `devices`, `formats`, `capture`, `process`, `pdf`, `selftest` |\n"
    "| `scannio-gui` | completo | interfaccia desktop: anteprima live, riquadro, scatto, galleria, PDF |",
    1,
)

t += '''

---

## Interfaccia grafica

`dist\\scansiona-gui.cmd` (o `scannio-gui.exe`) apre la finestra di scansione:

- **anteprima live** a 720 px con il quadrilatero rilevato disegnato sopra
  (verde = confidenza alta, giallo = incerta);
- **scelta della videocamera**, dell'effetto (colore, grigio, b/n, foto) e dei DPI;
- **Scatta** manuale e **scatto automatico** quando il foglio resta fermo;
- **galleria** delle pagine appena acquisite;
- **Salva PDF** con livello testo (se "OCR nel PDF" è attivo);
- stato in tempo reale: confidenza del rilevamento, fps, messaggi di errore.

L'anteprima gira in un thread separato: l'interfaccia resta reattiva mentre la
camera consegna 8 MP e la pipeline elabora la pagina.
'''
p.write_text(t, encoding="utf-8", newline="\n")
print("readme gui ok")
