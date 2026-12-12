# tools

Script di supporto usati durante lo sviluppo della pipeline. Non fanno parte
del prodotto: sono utilità per il debug e per misurare/riprodurre i risultati.

## Strumenti correnti

| File | Scopo |
|---|---|
| `show_cands.py` | Disegna sull'immagine i candidati del rilevatore salvati con `SCANNIO_DEBUG_DIR`. |
| `timings.py` | Strumentazione dei tempi per stadio della pipeline. |
| `screenshot.ps1` | Cattura schermate della GUI per la documentazione (`shots/`). |

## `legacy/`

Script **una tantum** usati per rifattorizzare o migliorare incrementalmente il
codice (aggiunta di feature, fix di orientamento/dewarp, ottimizzazioni,
rigenerazione del README, …). Sono conservati solo come traccia storica: molti
modificano i sorgenti Rust e non vanno rieseguiti così come sono.
