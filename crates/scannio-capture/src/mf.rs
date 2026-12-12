//! Cattura in-process con Media Foundation (`IMFSourceReader`).
//!
//! Chiediamo il tipo nativo MJPEG della camera senza convertitori: il frame
//! arriva già compresso (~1 MB invece dei 24 MB RGB24 del pipe ffmpeg) e lo
//! decodifichiamo noi con zune-jpeg, a piena risoluzione o solo in luminanza
//! per l'anteprima.

use anyhow::{anyhow, bail, Context, Result};
use windows::core::PWSTR;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};

pub struct Reader {
    source: IMFMediaSource,
    reader: IMFSourceReader,
    pub fps: u32,
}

fn startup() -> Result<()> {
    unsafe {
        // RPC_E_CHANGED_MODE (thread già STA) va bene: MF funziona comunque.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE).context("MFStartup")?;
    }
    Ok(())
}

/// Videocamere viste da Media Foundation, con il relativo `IMFActivate`.
fn enumerate() -> Result<Vec<(String, IMFActivate)>> {
    startup()?;
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(|| anyhow!("MFCreateAttributes"))?;
        attrs.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&attrs, &mut list, &mut count).context("MFEnumDeviceSources")?;
        let mut out = Vec::new();
        for i in 0..count as usize {
            if let Some(act) = (*list.add(i)).take() {
                let mut name = PWSTR::null();
                let mut len = 0u32;
                if act
                    .GetAllocatedString(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, &mut name, &mut len)
                    .is_ok()
                {
                    out.push((name.to_string().unwrap_or_default(), act));
                    CoTaskMemFree(Some(name.0 as _));
                }
            }
        }
        CoTaskMemFree(Some(list as _));
        Ok(out)
    }
}

pub fn list_devices() -> Result<Vec<String>> {
    Ok(enumerate()?.into_iter().map(|(n, _)| n).collect())
}

fn pair(t: &IMFMediaType, key: &windows::core::GUID) -> (u32, u32) {
    let v = unsafe { t.GetUINT64(key) }.unwrap_or(0);
    ((v >> 32) as u32, v as u32)
}

impl Reader {
    /// Restituisce il lettore e il nome effettivo del dispositivo.
    pub fn open(device: Option<&str>, width: u32, height: u32) -> Result<(Self, String)> {
        let (name, act) = enumerate()?
            .into_iter()
            .find(|(n, _)| device.map_or(true, |d| n == d))
            .ok_or_else(|| anyhow!("videocamera non trovata da Media Foundation"))?;
        unsafe {
            let source: IMFMediaSource = act.ActivateObject().context("attivazione camera")?;
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 1)?;
            let attrs = attrs.ok_or_else(|| anyhow!("MFCreateAttributes"))?;
            attrs.SetUINT32(&MF_READWRITE_DISABLE_CONVERTERS, 1)?;
            let reader = MFCreateSourceReaderFromMediaSource(&source, &attrs)
                .context("creazione IMFSourceReader")?;
            let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            // Tra i tipi nativi scegliamo l'MJPEG alla risoluzione chiesta,
            // col frame rate più alto.
            let mut best: Option<(IMFMediaType, u32)> = None;
            let mut i = 0;
            while let Ok(t) = reader.GetNativeMediaType(stream, i) {
                i += 1;
                if t.GetGUID(&MF_MT_SUBTYPE).ok() != Some(MFVideoFormat_MJPG)
                    || pair(&t, &MF_MT_FRAME_SIZE) != (width, height)
                {
                    continue;
                }
                let (n, d) = pair(&t, &MF_MT_FRAME_RATE);
                let fps = n / d.max(1);
                if best.as_ref().map_or(true, |(_, f)| fps > *f) {
                    best = Some((t, fps));
                }
            }
            let Some((t, fps)) = best else {
                let _ = source.Shutdown();
                bail!("la camera non offre MJPEG {width}x{height}");
            };
            reader.SetCurrentMediaType(stream, None, &t).context("SetCurrentMediaType")?;
            reader.SetStreamSelection(stream, true)?;
            log::info!("Media Foundation: {name} MJPEG {width}x{height}@{fps}");
            Ok((
                Reader {
                    source,
                    reader,
                    fps,
                },
                name,
            ))
        }
    }

    /// Passa a `f` il JPEG del prossimo frame (buffer bloccato, nessuna copia).
    pub fn with_frame<R>(&mut self, f: impl FnOnce(&[u8]) -> Result<R>) -> Result<R> {
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        unsafe {
            loop {
                let mut flags = 0u32;
                let mut sample: Option<IMFSample> = None;
                self.reader
                    .ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))
                    .context("ReadSample")?;
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    bail!("la camera ha chiuso lo stream");
                }
                // Senza campione = stream tick o cambio formato: si riprova.
                let Some(sample) = sample else { continue };
                let buf = sample.ConvertToContiguousBuffer()?;
                let mut ptr = std::ptr::null_mut();
                let mut len = 0u32;
                buf.Lock(&mut ptr, None, Some(&mut len))?;
                let r = f(std::slice::from_raw_parts(ptr, len as usize));
                let _ = buf.Unlock();
                return r;
            }
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // Senza Shutdown la camera resta occupata fino all'uscita del processo.
        unsafe {
            let _ = self.source.Shutdown();
        }
    }
}
