//! Lampada LED dell'IRIScan Desk.
//!
//! Il software del produttore (`CmCapture4.dll`, `camSetLightCtrl(dev, 2, on)`)
//! non passa da HID: manda un comando alla camera attraverso la sua UVC
//! Extension Unit `{46394292-0CD0-4AE3-8783-3133F9EAAA3B}`, selettore 10,
//! pacchetto da 12 byte:
//! `26 16 <id BE32> 01 <valore BE32> <checksum>`, checksum = `!Σ byte[0..11]`.
//! La lampada è il comando id 2 con valore 1/0.

use anyhow::{anyhow, bail, Context, Result};
use windows::core::{w, Interface, BSTR, GUID, VARIANT};
use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::DirectShow::{IBaseFilter, ICreateDevEnum};
use windows::Win32::Media::KernelStreaming::*;
use windows::Win32::Media::MediaFoundation::{CLSID_SystemDeviceEnum, CLSID_VideoInputDeviceCategory};
use windows::Win32::System::Com::StructuredStorage::IPropertyBag;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IEnumMoniker, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};

const XU: GUID = GUID::from_u128(0x46394292_0cd0_4ae3_8783_3133f9eaaa3b);
const SELECTOR: u32 = 10;
const CMD_LAMP: u32 = 2;

fn packet(id: u32, value: u32) -> [u8; 12] {
    let mut b = [0u8; 12];
    b[0] = 0x26;
    b[1] = 0x16;
    b[2..6].copy_from_slice(&id.to_be_bytes());
    b[6] = 0x01;
    b[7..11].copy_from_slice(&value.to_be_bytes());
    b[11] = !b[..11].iter().fold(0u8, |a, &x| a.wrapping_add(x));
    b
}

fn xu(ks: &IKsControl, node: u32, flags: u32, buf: &mut [u8]) -> (windows::core::Result<()>, u32) {
    let mut p = KSP_NODE::default();
    p.Property.Anonymous.Anonymous = KSIDENTIFIER_0_0 {
        Set: XU,
        Id: SELECTOR,
        Flags: flags | KSPROPERTY_TYPE_TOPOLOGY,
    };
    p.NodeId = node;
    let mut ret = 0u32;
    let r = unsafe {
        ks.KsProperty(
            &p as *const KSP_NODE as *const KSIDENTIFIER,
            std::mem::size_of::<KSP_NODE>() as u32,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut ret,
        )
    };
    (r, ret)
}

fn set_on_filter(ks: &IKsControl, on: bool) -> Result<()> {
    // Il nodo dell'XU è quello che dichiara 12 byte per il selettore 10
    // (GET a buffer vuoto = ERROR_MORE_DATA con la dimensione richiesta).
    // ponytail: si provano i primi id invece di leggere la topologia.
    let node = (0..16)
        .find(|&n| xu(ks, n, KSPROPERTY_TYPE_GET, &mut []).1 == 12)
        .ok_or_else(|| anyhow!("extension unit della lampada assente"))?;
    let mut b = packet(CMD_LAMP, on as u32);
    log::debug!("lampada: nodo {node}, pacchetto {b:02x?}");
    xu(ks, node, KSPROPERTY_TYPE_SET, &mut b).0.context("comando lampada")
}

/// Accende o spegne la lampada. Con `device = None` usa la prima camera che
/// espone l'extension unit (cioè l'IRIScan, anche se non è la prima in elenco).
/// Funziona anche mentre la camera sta già catturando (stesso processo o un
/// altro): l'XU si comanda dal filtro DirectShow, come fa il produttore,
/// indipendentemente dal backend di cattura (Media Foundation o ffmpeg).
pub fn set_lamp(device: Option<&str>, on: bool) -> Result<()> {
    let mut errors = Vec::new();
    unsafe {
        // RPC_E_CHANGED_MODE (thread già STA) va bene.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let devenum: ICreateDevEnum =
            CoCreateInstance(&CLSID_SystemDeviceEnum, None, CLSCTX_INPROC_SERVER)
                .context("ICreateDevEnum")?;
        let mut monikers: Option<IEnumMoniker> = None;
        devenum
            .CreateClassEnumerator(&CLSID_VideoInputDeviceCategory, &mut monikers, 0)
            .context("enumerazione videocamere")?;
        // S_FALSE senza enumeratore = nessuna videocamera.
        let monikers = monikers.ok_or_else(|| anyhow!("nessuna videocamera trovata"))?;
        let mut slot = [None];
        while monikers.Next(&mut slot, None) == S_OK {
            let Some(m) = slot[0].take() else { break };
            let name = m
                .BindToStorage::<_, _, IPropertyBag>(None, None)
                .and_then(|bag| {
                    let mut v = VARIANT::default();
                    bag.Read(w!("FriendlyName"), &mut v, None)?;
                    BSTR::try_from(&v)
                })
                .map(|b| b.to_string())
                .unwrap_or_default();
            if device.is_some_and(|d| d != name) {
                continue;
            }
            let r = m
                .BindToObject::<_, _, IBaseFilter>(None, None)
                .context("apertura filtro")
                .and_then(|f| f.cast::<IKsControl>().context("IKsControl assente"))
                .and_then(|ks| set_on_filter(&ks, on));
            match r {
                Ok(()) => {
                    log::info!("lampada {} su {name}", if on { "accesa" } else { "spenta" });
                    return Ok(());
                }
                Err(e) => errors.push(format!("{name}: {e:#}")),
            }
        }
    }
    if errors.is_empty() {
        bail!("videocamera non trovata");
    }
    bail!("lampada non comandata: {}", errors.join("; "))
}

#[cfg(test)]
mod tests {
    use super::packet;

    #[test]
    fn packet_layout_matches_vendor() {
        // 0x26+0x16+0x02+0x01+0x01 = 0x40 -> checksum !0x40 = 0xbf
        assert_eq!(packet(2, 1), [0x26, 0x16, 0, 0, 0, 2, 1, 0, 0, 0, 1, 0xbf]);
        assert_eq!(packet(2, 0)[11], !0x3fu8);
    }
}
