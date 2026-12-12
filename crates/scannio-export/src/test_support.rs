//! Supporto comune ai test unitari: file temporanei e utilità sulle sequenze.
//!
//! I test scrivono in [`std::env::temp_dir`], come previsto in condizioni
//! normali. In ambienti sandbox a integrità bassa la cartella temporanea può
//! risultare non scrivibile: in quel caso si ripiega su una cartella dedicata
//! dentro `target/`, senza modificare il resto del sistema.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// Contatore per rendere univoci i nomi anche fra test eseguiti in parallelo.
static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Verifica empirica di scrivibilità (le ACL non bastano: conta l'integrità).
fn directory_is_writable(directory: &Path) -> bool {
    static PROBE: AtomicU64 = AtomicU64::new(0);
    let name = format!(
        ".scannio-export-probe-{}-{}",
        std::process::id(),
        PROBE.fetch_add(1, Ordering::Relaxed)
    );
    let probe = directory.join(name);
    match fs::write(&probe, b"probe") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Cartella di lavoro dei test, scelta una sola volta per processo.
fn base_dir() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let temporary = std::env::temp_dir();
        if directory_is_writable(&temporary) {
            return temporary;
        }
        // Ripiego per sandbox: `target/` è già scrivibile dal processo di test.
        let fallback = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp");
        fs::create_dir_all(&fallback).expect("creazione della cartella temporanea dei test");
        log::debug!(
            "cartella temporanea di sistema non scrivibile: test in {}",
            fallback.display()
        );
        fallback
    })
}

/// Percorso univoco (non ancora creato) dentro la cartella di lavoro dei test.
pub fn unique_file(tag: &str, extension: &str) -> PathBuf {
    let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    base_dir().join(format!(
        "scannio-export-{}-{tag}-{nanos}-{sequence}.{extension}",
        std::process::id()
    ))
}

/// `true` se `needle` compare in `haystack`.
pub fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

/// Posizione dell'ultima occorrenza di `needle` in `haystack`.
pub fn rfind(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .rposition(|window| window == needle)
}
