# Analisi del software originale (IRIScan Desk Pro Duo 4.0.7)

Analisi svolta con **REA** (`npx rea-agents`, skill `reverse-engineer-anything`)
sull'installazione presente sulla macchina, più ispezione diretta di
configurazioni, modelli e driver. Le conclusioni distinguono ciò che è stato
**osservato** da ciò che è **inferito**.

## Artefatti analizzati

| Artefatto | Dimensione | Natura |
|---|---|---|
| `IRIScan Desk Pro Duo.exe` | 8,9 MB | .NET Framework 4.8, WPF, CIL only, x86 |
| `CamSDK/CmImage.dll` | 20 MB | elaborazione immagini nativa (C++) |
| `CamSDK/DesktopDetection_64/` | — | NCNN + OpenCV 3.10 + modelli |
| `OCR/idrs*.dll` | ~35 MB | I.R.I.S. OCR SDK 15 |
| `Configuration/*.xml` | — | parametri e modalità operative |

Comando usato per l'identità gestita:

```powershell
npx -y rea-agents@6.7.0 inspect-managed-artifact "C:\Program Files (x86)\IRIScan Desk Pro Duo\IRIScan Desk Pro Duo.exe" --format json
```

Risultato rilevante (osservato): assembly `IRIScan Desk Pro Duo` 4.0.7.0,
`.NETFramework,Version=v4.8`, 1654 tipi, 14716 metodi, architettura gestita x86,
nessuna firma forte.

## Pipeline ricostruita

### 1. Rilevamento documento — reti neurali, non CV classica

`CamSDK\DesktopDetection_64\models` contiene:

- `mlsd_tiny_512_fp32sim.param/.bin` — Mobile Line Segment Detection
  (512×512), cioè **segmenti di linea**, non contorni;
- `myu2net1`, `myu2net2` — U²-Net (salienza/segmentazione) in due varianti;
- `ncnn.dll` + `opencv_world310.dll` + `vulkan-1.dll`.

Inferenza: il rilevamento del foglio non usa `findContours`, ma una rete che
produce linee e una maschera di salienza, poi combinate geometricamente. Questa
scelta spiega la qualità su sfondi complessi e il costo (modelli + Vulkan).

### 2. Modalità operative e parametri

`Configuration\LastSetting\Document.xml` (osservato):

```
Document_Crop="Automatic"      Document_Deskew (bDeskew)
Document_Timing="Manual"       Document_Effect="BlackAndWhiteDocument"
Document_RemoveFinger="False"  Document_EdgeRestore="False"
Document_AutoRotate="False"    Document_OutPut="PDF"
```

Stringhe del binario (osservate) confermano le stesse funzioni:
`camSetImageAutoCrop`, `camSetImageAutoCropCropInflate`, `camSetImageRotateMode`,
`BookPageEditor_BookMode_CurveFitting`, `BookPageEditor_BookMode_StraightFitting`,
`AutoSealDocEnhanceW`, `bDetectTextOrientation`, `bPerspectiveCorrection`.

Inferenza: per il dewarp dei libri esistono due modelli di fitting ("curve" e
"straight") e una correzione di prospettiva separata dal ritaglio.

### 3. Dispositivo

`devicesettings.xml` e `DevMode.xml` (osservati) elencano le videocamere
supportate. Per `VID 2e5a PID 0d1a` (la IRIScan Desk 6 Pro installata):
`XDPI 240`, risoluzione base `4160×3120`, risoluzioni personalizzate fino a
`10400×7800`, `DesignType 8`, `Book=1`, `PZT=1`, `Laser=1`.

La videocamera espone **solo MJPEG**:

```
vcodec=mjpeg min s=4160x3120 fps=8
vcodec=mjpeg min s=3264x2448 fps=8
vcodec=mjpeg min s=2048x1536 fps=30
```

Conseguenza progettuale: la cattura deve negoziare MJPEG e decodificarlo; non
esiste un percorso RAW/YUY2 utilizzabile.

### 4. OCR e PDF

`OCR\` contiene la SDK I.R.I.S. 15 (`idrsocr15.dll`, `idrspdf15.dll`) e
`Aspose.Pdf.dll` (33 MB) per la composizione. Il PDF prodotto conserva un
livello testo (verificato estraendo testo dal PDF con PyMuPDF).

### 5. Catena di cattura

`CamSDK\` include filtri DirectShow (`exvmuvc.ax`, `ScnCap.ax`) e `ffmpeg`;
`build.bat` registra i filtri con `regsvr32`. Il software originale usa quindi
DirectShow + filtri proprietari, non Media Foundation.

## Decisioni di reimplementazione

| Osservazione | Scelta in `scannio` |
|---|---|
| Rilevamento neurale pesante e opaco | Hough + regione + RANSAC, deterministico, testabile |
| MJPEG-only | cattura MJPEG via DirectShow, decodifica Rust |
| OCR/PDF proprietari (35 MB + Aspose) | PDF scritto a mano; OCR opzionale futuro |
| Dewarp a fitting quadratico | campo di spostamento da linee di testo, stesso principio ma esplicito |
| Molte modalità nascoste in XML | parametri esposti su CLI |
| 32 bit, .NET, DLL miste | binario singolo Rust, 64 bit |

## Limiti dell'analisi

- I corpi dei metodi CIL non sono stati decompilati in C#: le conclusioni su
  `CmImage.dll` (nativo, 20 MB) sono **inferenze** dai nomi esportati e dalle
  configurazioni, non letture di codice.
- Il formato esatto dei modelli NCNN non è stato riprodotto: `scannio` non usa
  quei pesi, quindi non serve.
- Non è stato tracciato il protocollo USB/vendor (`UsbHidKeyTools.dll`,
  `hrydevice.dll`) usato per luci e pulsanti: fuori dal perimetro della
  scansione documenti.
