//! Raddrizza un progetto di libro con pagine ruotate di 180° per errore
//! (`orient == 2`; orientcheck ha confermato che lì sono tutte sbagliate).
//! Copia di sicurezza in `project.prima-del-verso.json`, poi: verso 0, pagine
//! dello stesso scatto riportate in ordine, nuovo render dall'originale, OCR.
//! A progetto chiuso: `cargo run --release -p scannio-scan --example fixorient -- <progetto>`

use std::path::Path;

use scannio_ocr::OcrConfig;
use scannio_scan::project::{render_page, Project};

fn main() -> anyhow::Result<()> {
    let dir = std::env::args().nth(1).expect("cartella del progetto");
    let dir = Path::new(&dir);
    std::fs::copy(dir.join("project.json"), dir.join("project.prima-del-verso.json"))?;
    let mut p = Project::open_or_create(dir)?;
    let dpi = p.dpi;
    let docs: Vec<u64> = p.documents.iter().map(|d| d.id).collect();
    for doc in docs {
        let mut todo = Vec::new();
        let d = p.documents.iter_mut().find(|d| d.id == doc).unwrap();
        for page in d.pages.iter_mut().filter(|x| x.orient == 2 && x.book_page != 0) {
            page.orient = 0;
            page.book_page = 3 - page.book_page;
            todo.push(page.id);
        }
        // Lo scatto capovolto aveva anche invertito sinistra e destra.
        for i in 1..d.pages.len() {
            let (a, b) = (&d.pages[i - 1], &d.pages[i]);
            if a.original == b.original && a.book_page == 2 && b.book_page == 1 {
                d.pages.swap(i - 1, i);
            }
        }
        for (n, id) in todo.iter().enumerate() {
            let page = p.page(*id).unwrap().clone();
            let img = render_page(&p.load_original(&page)?, 1.0, &page, dpi);
            if (img.w > img.h) != (page.size.0 > page.size.1) {
                println!("pagina {id}: forma cambiata {:?} -> {}x{}", page.size, img.w, img.h);
            }
            p.commit_render(*id, &img)?;
            if n % 20 == 0 {
                println!("render {n}/{}", todo.len());
            }
        }
        let failed = p.ensure_ocr(doc, &OcrConfig::default(), &mut |_| true)?;
        println!("documento {doc}: {} pagine raddrizzate, OCR non riuscito su {failed}", todo.len());
    }
    p.save()
}
