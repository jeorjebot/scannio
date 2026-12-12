# Pipeline di elaborazione

Documento di riferimento per gli algoritmi usati da `scannio`, con le fonti
open source consultate e ciò che ne è stato adottato.

## Ordine degli stadi

1. **Rilevamento** del foglio
2. **Rettifica prospettica** verso un rettangolo
3. **Orientamento** (0/90/180/270)
4. **Deskew** fine
5. **Dewarp** delle pagine curve
6. **Illuminazione e colore**
7. **Effetto** (colore, grigio, b/n)
8. **Rettifica di secondo passaggio** e ritaglio
9. **Formato carta** (opzionale) e metriche

L'ordine conta: deskew e dewarp assumono righe di testo orizzontali, quindi
l'orientamento viene deciso *prima*.

## 1. Rilevamento multi-ipotesi

Quattro ipotesi concorrenti, ognuna con un punteggio composito (copertura dei
bordi, contrasto interno/esterno, uniformità, angoli, area, penalità di
disordine):

| Ipotesi | Come funziona | Quando vince |
|---|---|---|
| **Hough** | rette dominanti, deduplica, raggruppamento per asse mod 90°, intersezioni | bordi netti, prospettiva marcata |
| **Regione** | componenti connesse di "non bordo", contorno con inviluppo convesso | foglio interamente inquadrato |
| **Testo** | riquadro dell'inchiostro (solo componenti compatibili con caratteri) | documenti senza bordi visibili |
| **Carta** | regione più chiara e compatta, contorno approssimato a 4 vertici | carta bianca su piano chiaro |

Il vincolo di contenimento (il foglio deve contenere tutto il testo) penalizza
le colonne di testo scambiate per fogli.

La novità rispetto alla versione precedente è l'**approssimazione poligonale**
del contorno della regione "carta" (Douglas-Peucker spinto fino a 4 vertici):
un foglio fotografato è un quadrilatero, non un rettangolo allineato agli assi,
quindi si correggono insieme ritaglio *e* prospettiva.

## 2. Rettifica di secondo passaggio

Dopo la prima rettifica si cerca di nuovo il foglio nell'immagine già
raddrizzata (schema *coarse-to-fine*): se si trovano quattro lati credibili, si
applica una seconda omografia. Serve perché la prima passata può essere partita
da un rettangolo approssimato.

## 3. Orientamento

Due segnali indipendenti, poi la fusione:

- **asse**: frazione di righe quasi vuote (il testo orizzontale alterna righe
  piene e spazi; ruotato di 90° ogni riga attraversa le righe di testo). Il
  ribaltamento di 90° è accettato solo con margine 1,15×, perché su una pagina
  di testo il profilo verticale può risultare più "concentrato" per
  impaginazione;
- **0° vs 180°**: baricentro verticale dell'inchiostro dentro le righe. La parte
  densa (x-height) sta in basso: baricentro negativo = testo diritto.

Con `--ocr` (o nella GUI con OCR attivo) l'orientamento viene deciso dal testo
riconosciuto: si provano le quattro rotazioni e vince quella con più parole ad
alta confidenza. È il criterio più affidabile su pagine reali.

## 4. Deskew

Profilo di proiezione con *shear*: per ogni angolo candidato le righe vengono
riallineate con uno spostamento orizzontale progressivo e si misura la
concentrazione dell'istogramma; il picco viene interpolato parabolicamente
(precisione ~0,1°).

È **iterato**: dopo la rotazione si ri-stima il residuo, fino a tre passaggi,
così un errore di sottostima al primo giro non resta nel risultato. Nei test
reali il residuo scende sotto 0,1°.

## 5. Dewarp

Le righe di testo di una pagina curva sono archi. Il campo di spostamento
verticale è ricavato confrontando ogni riga con la propria corda (retta che
unisce i suoi estremi):

1. componenti connesse compatibili con caratteri;
2. raggruppamento in righe con **union-find sui vicini orizzontali** (un
   confronto globale sulla y non funziona: la curvatura sposta i caratteri
   della stessa riga di decine di pixel);
3. fit quadratico per riga, deviazione massima rispetto alla corda;
4. campo medio per colonna, interpolato e smussato;
5. rimappatura delle colonne.

Stesso principio del modello a "foglio cubico" di `page_dewarp`, limitato alla
componente verticale.

## 6. Illuminazione e colore

- **Bilanciamento sulla carta**: l'illuminante è stimato dai pixel più luminosi
  (la carta), non dalla media globale; le luci a LED danno dominanti che il
  "gray world" sottostima.
- **Appiattimento del fondo**: chiusura morfologica su piramide (il testo
  scompare, resta la carta) e divisione `255·v/fondo`, con fusione regolabile.
- **Equalizzazione del bianco** residua e stiramento del contrasto.

## 7. Binarizzazione

Sauvola / Wolf / Niblack / Otsu con scelta automatica, despeckle sulle
componenti più piccole, riempimento dei buchi interni alle lettere.

## 8. Formato carta e PDF

- `--page-size A4` normalizza a 2480×3508 px a 300 dpi, contenuto scalato e
  centrato su carta bianca (comportamento dei veri scanner).
- Il PDF incorpora i **JPEG già codificati**, senza ricodifica: stessa qualità
  del file su disco e file più piccolo.
- Con OCR, ogni parola diventa testo invisibile in coordinate tipografiche:
  il PDF è cercabile e selezionabile.

## Fonti open source consultate

- [page_dewarp](https://github.com/mzucker/page_dewarp) — dewarping con modello
  a foglio cubico e righe di testo; da qui l'idea di raggruppare i caratteri in
  righe e correggere per colonna.
- [page_dewarp API/opzioni](https://page-dewarp.vercel.app/api/options) —
  parametri del modello.
- [img2pdf](https://browse.dgit.debian.org/img2pdf.git/plain/src/img2pdf.egg-info/PKG-INFO) —
  incorporamento lossless dei JPEG nel PDF.
- [OCRmyPDF, advanced features](https://raw.githubusercontent.com/ocrmypdf/OCRmyPDF/v15.0.2/docs/advanced.rst) —
  flusso "PDF cercabile" con livello testo invisibile.
- Valutazione Otsu vs Sauvola su documenti strutturati
  ([PDF](https://journal.unnes.ac.id/journals/plugins/generic/pdfJsViewer/pdf.js/web/viewer.html?file=https%3A%2F%2Fjournal.unnes.ac.id%2Fjournals%2Fsji%2Farticle%2Fdownload%2F40245%2F8880%2F150288)) —
  conferma della scelta di Sauvola per fondo non uniforme.

Non adottati, con motivo:

- Reti neurali per il dewarping (UVDoc, DocTr++): richiedono ONNX Runtime e
  pesi esterni, incompatibili con il target GNU senza SDK MSVC e con
  l'obiettivo di un binario autosufficiente.
- `unpaper`: le sue funzioni (deskew, bordi, rumore) sono coperte; il codice C
  non è linkabile nel target attuale.
