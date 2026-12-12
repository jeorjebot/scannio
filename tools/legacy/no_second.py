"""Disattiva il secondo passaggio Hough (instabile) e rende stabile il ritaglio."""

import pathlib

P = pathlib.Path("crates/scannio-vision/src/pipeline.rs")
t = P.read_text(encoding="utf-8")

start = t.index("    // 6. Rettifica di secondo passaggio")
end = t.index("    // 6b. Ritaglio sulla regione \"carta\"")
new = """    // 6. Il secondo passaggio con Hough è stato rimosso: su pagine reali
    //    accettava a volte un riquadro interno al testo (righe spezzate a metà)
    //    e il risultato cambiava da un fotogramma all'altro. Il ritaglio sulla
    //    regione "carta" (6b) fa lo stesso lavoro in modo deterministico.

"""
t = t[:start] + new + t[end:]
P.write_text(t, encoding="utf-8", newline="\n")
print("secondo passaggio rimosso")
