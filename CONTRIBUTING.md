# Contributing / Sviluppo

Grazie per l'interesse verso **scannio**. Questo documento riassume come
compilare, testare e dove mettere le mani.

## Prerequisiti

- **Rust** stabile (`rustup`). Il progetto dichiara `rust-version = "1.80"`.
- Per la **cattura video** e la **GUI** su Windows conviene la toolchain GNU,
  così non serve l'SDK MSVC:

  ```powershell
  rustup default stable-x86_64-pc-windows-gnu
  winget install Gyan.FFmpeg   # solo per la cattura DirectShow
  ```

- L'OCR è opzionale e usa **Tesseract** come processo esterno (`--ocr`).

> I crate `scannio-core`, `scannio-vision`, `scannio-export` e `scannio-ocr`
> sono indipendenti dalla piattaforma. `scannio-capture` (DirectShow) e
> `scannio-gui` sono pensati per Windows.

## Compilare e testare

```bash
cargo build --release
cargo test            # test di core, vision, capture, export
```

Demo senza hardware (genera una scena sintetica e la elabora):

```bash
cargo run --release -p scannio-cli -- selftest --out demo
```

## Struttura

```
crates/
  scannio-core/     geometria, immagini, filtri, morfologia, warping
  scannio-vision/   detection, deskew, dewarp, illuminazione, binarize, orient
  scannio-capture/  enumerazione dispositivi, cattura MJPEG, decodifica
  scannio-export/   PDF 1.7, JPEG, PNG, TIFF multi-pagina
  scannio-ocr/      OCR opzionale (Tesseract)
  scannio-cli/      binario `scannio`
  scannio-gui/      interfaccia desktop
  scannio-scan/     orchestrazione condivisa CLI/GUI
docs/               note sugli algoritmi e reverse engineering
tools/              utilità di sviluppo (vedi tools/README.md)
```

## Linee guida

- Ogni stadio della pipeline è una **funzione pura** su immagini: mantienila
  testabile e sostituibile.
- Preferisci algoritmi **deterministici** (seed fisso per RANSAC) e confronti
  misurati invece di euristiche opache.
- Aggiungi un test per ogni correzione di comportamento in `scannio-vision` o
  `scannio-core` quando possibile.
- Segui lo stile esistente (`rustfmt` di default) e mantieni i commenti
  essenziali.
- Non committare artefatti di build (`target/`), pacchetti (`dist/`), scansioni
  personali o log: sono già in `.gitignore`.
