# scannio

Reimplementazione in **Rust** di IRIScan Desk Pro Duo: acquisizione da
videocamera UVC, rilevamento automatico del foglio, correzione prospettica,
deskew, dewarp, pulizia dell'illuminazione, binarizzazione e PDF.

L'obiettivo non è clonare l'interfaccia del software originale, ma sostituirne
la **pipeline di elaborazione** con algoritmi più semplici da verificare,
deterministici e misurabili, senza modelli neurali proprietari né DLL a 32 bit.

![demo](demo/page_color.jpg)

---

## Stato attuale

| Componente | Stato | Note |
|---|---|---|
| `scannio-core` | completo | geometria (quad, omografie), immagini, filtri, warping |
| `scannio-vision` | completo | detection, deskew, dewarp, illuminazione, binarizzazione, orientamento, qualità, pipeline |
| `scannio-capture` | completo | cattura UVC via DirectShow (driver `ffmpeg`), decodifica JPEG in Rust |
| `scannio-export` | completo | PDF 1.7 scritto a mano (immagini + livello testo), JPEG, PNG, TIFF multi-pagina |
| `scannio-ocr` | stub | previsto: Tesseract opzionale + livello testo nel PDF |
| `scannio-cli` | completo | `devices`, `formats`, `capture`, `process`, `pdf`, `selftest` |
| `scannio-gui` | completo | interfaccia desktop: anteprima live, riquadro, scatto, galleria, PDF |
| `scannio-scan` | completo | orchestrazione condivisa CLI/GUI: orientamento OCR, pipeline, formato carta, PDF |

Test: `cargo test` — 33 test (core, vision, capture, export), tutti verdi.

---

## Perché gli algoritmi sono migliori

Il software originale (analizzato con REA, vedi `docs/REVERSE_ENGINEERING.md`)
delega il rilevamento a due reti neurali NCNN (`mlsd_tiny_512` per i segmenti,
`myu2net` per la salienza) su OpenCV 3.10, e l'OCR alla SDK I.R.I.S. 15.
È efficace ma: dipende da pesi opachi, da Vulkan/CPU in base alla build, non è
ispezionabile e non è testabile su casi sintetici.

`scannio` sostituisce ogni stadio con un metodo classico ma **multi-ipotesi e
misurato**:

| Stadio | IRIScan (dedotto) | scannio |
|---|---|---|
| Rilevamento foglio | NCNN MLSD + U²-Net, soglia su maschera | 3 ipotesi concorrenti: Hough con deduplica e raggruppamento per asse, regione chiusa dai bordi (componenti connesse), rifinitura RANSAC per lato; punteggio composito (copertura bordi, contrasto interno/esterno, uniformità, angoli, area) |
| Deskew | non documentato | profilo di proiezione con **shear** + interpolazione parabolica del picco (0,1°), fino a ±10° |
| Dewarp | "CurveFitting" interno | campo di spostamento verticale stimato dalle **linee di testo** (union-find sui caratteri, fit quadratico per riga, campo medio smussato) |
| Illuminazione | non documentato | chiusura morfologica su piramide + divisione (`out = 255·v/fondo`), con fusione regolabile |
| Binarizzazione | "BlackAndWhiteDocument" | Sauvola / Wolf / Niblack / Otsu con scelta automatica, despeckle e riempimento buchi |
| Orientamento | non documentato | concentrazione del profilo righe (0/90/180/270) + coerenza della **linea di base** per distinguere 0° da 180° |
| Qualità | non documentato | pHash 64 bit, pagina vuota, formato carta (A4/A3/Letter/ID-1…), DPI stimati, nitidezza |

Vantaggi concreti:

- **Nessun modello da scaricare**, nessuna dipendenza da GPU o da DLL a 32 bit:
  tutto compila e gira su `x86_64-pc-windows-gnu` con Rust puro.
- **Deterministico**: stessi input → stessi output (RANSAC con seed fisso),
  quindi i risultati sono riproducibili e testabili.
- **Spiegabile**: ogni ipotesi di rilevamento ha un punteggio; i test
  sintetici verificano l'errore massimo sui vertici (< 30 px su 1000).
- **PDF autonomo**: niente Aspose (33 MB) né PDFlib; il writer è ~700 righe di
  Rust con xref verificata, immagini DCTDecode e testo invisibile cercabile.

---

## Installazione

```powershell
# Toolchain Rust (GNU, nessun SDK MSVC richiesto)
rustup default stable-x86_64-pc-windows-gnu

# ffmpeg serve solo per la cattura DirectShow
winget install Gyan.FFmpeg

cargo build --release
```

L'eseguibile è `target\release\scannio.exe`.

> **Nota sull'integrità di Windows.** DirectShow (e quindi la videocamera) è
> accessibile solo a processi con integrità *Media*. Se il progetto si trova in
> una cartella con etichetta *Bassa* (tipico delle cartelle sincronizzate o
> delle sandbox), l'eseguibile eredita l'etichetta e la cattura fallisce con
> `Unable to BindToObject`. Rimedio una tantum:
>
> ```powershell
> icacls .\target\release\scannio.exe /setintegritylevel Medium
> ```

---

## Uso

```powershell
# Elenca le videocamere e i formati
scannio devices
scannio formats --device "IRIScan Desk 6 Pro"

# Scansione automatica: scatta quando il foglio è fermo, crea anche il PDF
scannio capture --out pagine --auto --max 20 --pdf documento.pdf `
    --width 3264 --height 2448 --fps 8 --effect color

# Fotogramma singolo (modalità manuale)
scannio capture --out pagine --max 1

# Elabora immagini già esistenti (anche intere cartelle)
scannio process C:\scansioni --out pulite --effect black_and_white --pdf libro.pdf

# Compone un PDF da immagini
scannio pdf pagine\*.jpg --out album.pdf --dpi 300

# Demo senza hardware: genera una scena sintetica e la elabora
scannio selftest --out demo
```

Parametri di qualità comuni: `--effect color|grayscale|black_and_white|photo`,
`--no-deskew`, `--no-dewarp`, `--no-rotate`, `--dpi`.

---

## Architettura

```
crates/
  scannio-core/     geometria, immagini, filtri, morfologia, warping
  scannio-vision/   detection, lines, deskew, dewarp, illum, binarize,
                    orient, quality, pipeline
  scannio-capture/  enumerazione dispositivi, cattura MJPEG, decodifica
  scannio-export/   PDF, JPEG, PNG, TIFF
  scannio-ocr/      OCR opzionale (Tesseract)
  scannio-cli/      binario `scannio`
  scannio-gui/      interfaccia desktop (anteprima live, editor, export)
  scannio-scan/     orchestrazione condivisa CLI/GUI
docs/               note sugli algoritmi e reverse engineering
tools/              utilità di sviluppo (vedi tools/README.md)
```

Flusso di `process_page`:

1. **Rilevamento** del quadrilatero del foglio (o immagine intera se assente).
2. **Rettifica prospettica** verso un rettangolo con le proporzioni del foglio.
3. **Deskew** fine sul testo rettificato.
4. **Dewarp** se la pagina è curva (libri).
5. **Illuminazione** (bilanciamento del bianco + appiattimento del fondo) e
   **effetto** (colore, grigio, b/n, foto).
6. **Rotazione** automatica di multipli di 90°.
7. **Rifilo** dei margini residui.
8. **Metriche** (inchiostro, nitidezza, formato, pagina vuota).

Ogni stadio è una funzione pura su immagini: facilmente testabile e
sostituibile.

---

## Limiti e prossimi passi

- **OCR**: il PDF supporta già il livello testo invisibile (`TextWord`); il
  backend usa Tesseract come processo esterno, ma un motore Rust puro sarebbe
  il passo successivo.
- **GUI**: l'interfaccia desktop (`scannio-gui`) offre anteprima live, riquadro,
  galleria ed export; restano da rifinire alcuni flussi (vedi sezione GUI).
- **Dewarp**: corregge la curvatura verticale (libri aperti); la distorsione
  orizzontale non è modellata.
- **Rimozione dita/mano**: non implementata (IRIScan la offre in modalità libro).
- **Barcode**: non implementato; la libreria zbar è presente nell'installazione
  originale ma non serve alla pipeline di scansione.

Dettagli su come è stato analizzato il software originale e su cosa è stato
scartato: `docs/REVERSE_ENGINEERING.md`.


---

## OCR e PDF cercabile

Con --ocr (Tesseract installato) ogni pagina produce:

- un .txt con il testo in ordine di lettura;
- un PDF con **livello testo invisibile**, quindi selezionabile e cercabile;
- l'orientamento deciso dal testo riconosciuto: si provano le quattro rotazioni
  e vince quella con più parole ad alta confidenza. Su pagine reali è molto più
  affidabile dell'analisi geometrica, che resta il fallback senza OCR.

```powershell
scannio process scansioni --out pulite --ocr --pdf raccolta.pdf --effect color
```

Con --skip-duplicates le pagine identiche (distanza di Hamming ≤ 4 su hash
percettivo) vengono saltate, utile quando la videocamera resta accesa e il
foglio non viene rimosso subito.

## Pacchetto pronto (cartella dist)

- dist\scannio.exe — binario, già con etichetta di integrità *Media*;
- dist\scansiona.cmd — scansione automatica con OCR e PDF;
- dist\scansiona-manuale.cmd — un solo fotogramma;
- dist\elabora-cartella.cmd — elabora immagini già esistenti.

## Se la videocamera restituisce frame neri

Capita quando il dispositivo resta in uno stato anomalo dopo molti cicli di
apertura/chiusura (o se IRIScan lo tiene occupato): anche fmpeg da solo
produce frame neri o rossastri. Rimedi, in ordine:

1. chiudere IRIScan Desk;
2. scollegare e ricollegare il cavo USB della videocamera;
3. verificare che la luce del dispositivo sia accesa;
4. rilanciare scansiona.cmd.


---

## Interfaccia grafica

`dist\scansiona-gui.cmd` (o `scannio-gui.exe`) apre la finestra di scansione:

- **anteprima live** a 720 px con il quadrilatero rilevato disegnato sopra
  (verde = confidenza alta, giallo = incerta);
- **scelta della videocamera**, dell'effetto (colore, grigio, b/n, foto) e dei DPI;
- **Scatta** manuale e **scatto automatico** quando il foglio resta fermo;
- **galleria** delle pagine appena acquisite;
- **Salva PDF** con livello testo (se "OCR nel PDF" è attivo);
- stato in tempo reale: confidenza del rilevamento, fps, messaggi di errore.

L'anteprima gira in un thread separato: l'interfaccia resta reattiva mentre la
camera consegna 8 MP e la pipeline elabora la pagina.

### Schermate

| Scansione live | Editor pagina |
|---|---|
| ![scan](shots/cam_scan.png) | ![editor](shots/cam_editor.png) |

| Revisione | Export |
|---|---|
| ![review](shots/cam_review.png) | ![export](shots/cam_export.png) |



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

---

## Prestazioni e precisione (2026-11)

**Architettura "stima in piccolo, ricampiona una volta".** Tutte le decisioni
(foglio, orientamento, deskew, dewarp, rifilo, luce) si prendono su
un'immagine di analisi in grigio di ~1400 px, ricostruita ogni volta dalla
sorgente con la geometria cumulata. Prospettiva, rotazioni, dewarp e ritaglio
sono poi composti in un'unica mappa e il colore finale si ottiene con **un solo**
ricampionamento bilineare dell'originale, con correzione di luce, bilanciamento
e maschera di contrasto fusi nello stesso passo. Prima c'erano fino a 5 warp
RGB a piena risoluzione in cascata: più lenti e più sfocati.

| Pagina (i7-12700T, colore, senza OCR) | prima | ora |
|---|---|---|
| `raw2.jpg` 3264×2448 | 734 ms | ~380 ms |
| `raw.jpg` 3264×2448 | 724 ms | ~320 ms |
| `iriscan_page_1.png` 3467×2600 | 569 ms | ~330 ms |
| `page_0001.jpg` 3573×2879 | 1673 ms | ~450 ms |

Nitidezza misurata (varianza del laplaciano sullo stesso dettaglio): +78%.

**Rilevamento del foglio su scrivania chiara** (carta ~249, piano ~220):
- bordi Canny veri (soppressione dei non-massimi) filtrati per catene lunghe e
  sottili: le parole non dominano più Hough;
- un solo punteggio per tutte le ipotesi, basato sul **contrasto orientato**
  (dentro carta, fuori piano, con segno costante lungo il lato) e sul
  parallelismo dei lati opposti;
- i bordi del fotogramma sono lati validi solo se tagliano carta (foglio che
  esce dall'inquadratura);
- ottimizzazione locale: ogni lato dei 5 migliori candidati scorre parallelo
  fino al massimo del contrasto.

**Orientamento:** asse dal vicino più prossimo fra i caratteri, verso 0°/180°
da baricentro della riga + allineamento a sinistra. L'OCR (due letture in
parallelo, solo 0° vs 180°) interviene solo se la geometria è incerta.

**Dewarp:** campo 2D su griglia (disparità verticale per riga, poi fit
quadratico lungo Y per colonna, come in Leptonica), applicato solo se rende le
righe più dritte. La distorsione orizzontale (accorciamento vicino al dorso)
non è ancora modellata.

Build: `.cargo/config.toml` compila per `x86-64-v3` (AVX2/FMA), LTO completo;
JPEG con `jpeg-encoder` SIMD. Banco di prova:

```powershell
cargo run --release -p scannio-scan --example bench -- out color scansione\raw2.jpg
```

Con `SCANNIO_DEBUG_DIR=<cartella>` la pipeline salva le immagini di analisi e
i candidati del rilevatore (`tools/show_cands.py` li disegna).
