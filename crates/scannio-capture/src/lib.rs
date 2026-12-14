//! Cattura delle immagini dalla videocamera UVC.
//!
//! Su Windows la videocamera di un desk scanner (IRIScan Desk, e in generale
//! qualsiasi UVC) espone formati compressi MJPEG alle risoluzioni native.
//! Leggere MJPEG da un pipe è fragile — la sequenza `FF D9` compare anche
//! dentro i dati compressi — e la ricodifica PNG a 8 MP è troppo lenta per il
//! live. Il backend chiede quindi a DirectShow **RGB24 non compresso**: ogni
//! frame ha dimensione fissa (`larghezza × altezza × 3`), il taglio è esatto e
//! non c'è alcuna decodifica da fare.
//!
//! On macOS capture goes through AVFoundation (module `avf`): the camera does
//! not hand over its original MJPEG, so frames arrive already decoded. On
//! Linux it goes through V4L2 (module `v4l2`), which, like Media Foundation,
//! hands over the camera's MJPEG.

use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use anyhow::{anyhow, bail, Context, Result};
use scannio_core::image::{downscale_to, Gray, Rgb};
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

#[cfg(windows)]
mod mf;
#[cfg(windows)]
mod lamp;
#[cfg(windows)]
pub use lamp::set_lamp;
#[cfg(target_os = "macos")]
mod avf;
mod modes;
#[cfg(target_os = "linux")]
mod v4l2;

/// Lamp: the extension-unit command exists only on Windows (IRIScan Desk).
#[cfg(not(windows))]
pub fn set_lamp(_device: Option<&str>, _on: bool) -> Result<()> {
    bail!("the lamp command is not available on this system")
}

/// Dispositivo video individuato.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub name: String,
    pub alternative: Option<String>,
}

/// Formato dichiarato dal dispositivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoFormat {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl VideoFormat {
    pub fn label(&self) -> String {
        format!("{}x{}@{}", self.width, self.height, self.fps)
    }
}

/// Parametri di apertura della camera.
#[derive(Clone, Debug)]
pub struct CaptureConfig {
    /// Nome del dispositivo (`None` = primo disponibile).
    pub device: Option<String>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Percorso esplicito di ffmpeg; `None` = ricerca automatica.
    pub ffmpeg: Option<PathBuf>,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            device: None,
            width: 3264,
            height: 2448,
            fps: 8,
            ffmpeg: None,
        }
    }
}

/// Percorso di ffmpeg: variabile d'ambiente, PATH o installazione Chocolatey.
pub fn ffmpeg_path(hint: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = hint {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
        bail!("ffmpeg indicato ma non trovato: {}", p.display());
    }
    if let Ok(p) = std::env::var("SCANNIO_FFMPEG") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Ok(pb);
        }
    }
    let candidates = [
        std::env::var("ProgramData")
            .map(|d| PathBuf::from(d).join("chocolatey").join("bin").join("ffmpeg.exe"))
            .unwrap_or_default(),
        PathBuf::from(r"C:\ffmpeg\bin\ffmpeg.exe"),
    ];
    for c in candidates {
        if c.is_file() {
            return Ok(c);
        }
    }
    let probe = Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if probe.map(|s| s.success()).unwrap_or(false) {
        return Ok(PathBuf::from("ffmpeg"));
    }
    Err(anyhow!(
        "ffmpeg non trovato: installalo con `winget install Gyan.FFmpeg` oppure imposta SCANNIO_FFMPEG"
    ))
}

/// Elenca le videocamere disponibili (solo quelle video, non audio).
pub fn list_devices(ffmpeg: Option<&Path>) -> Result<Vec<DeviceInfo>> {
    #[cfg(target_os = "macos")]
    {
        let _ = ffmpeg;
        return Ok(avf::list_devices()?
            .into_iter()
            .map(|name| DeviceInfo { name, alternative: None })
            .collect());
    }
    #[cfg(target_os = "linux")]
    {
        let _ = ffmpeg;
        return Ok(v4l2::list_devices()?
            .into_iter()
            .map(|(name, path)| DeviceInfo { name, alternative: Some(path) })
            .collect());
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    list_devices_windows(ffmpeg)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn list_devices_windows(ffmpeg: Option<&Path>) -> Result<Vec<DeviceInfo>> {
    #[cfg(windows)]
    if let Ok(names) = mf::list_devices() {
        if !names.is_empty() {
            return Ok(names
                .into_iter()
                .map(|name| DeviceInfo {
                    name,
                    alternative: None,
                })
                .collect());
        }
    }
    let exe = ffmpeg_path(ffmpeg)?;
    let out = Command::new(&exe)
        .args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"])
        .stdin(Stdio::null())
        .output()
        .context("esecuzione ffmpeg -list_devices")?;
    let mut text = String::from_utf8_lossy(&out.stderr).to_string();
    text.push_str(&String::from_utf8_lossy(&out.stdout));
    let mut devices: Vec<DeviceInfo> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        // Le sorgenti video sono marcate "(video)"; quando il dispositivo è
        // occupato da un'altra applicazione il tipo diventa "(none)".
        let is_video = line.contains("(video)") || line.contains("(none)");
        if !is_video || line.contains("Alternative name") {
            continue;
        }
        if let Some(start) = line.find('"') {
            if let Some(end) = line[start + 1..].find('"') {
                let name = line[start + 1..start + 1 + end].to_string();
                if !devices.iter().any(|d| d.name == name) {
                    devices.push(DeviceInfo {
                        name,
                        alternative: None,
                    });
                }
            }
        }
    }
    Ok(devices)
}

/// Interroga i formati dichiarati dal dispositivo.
pub fn list_formats(device: &str, ffmpeg: Option<&Path>) -> Result<Vec<VideoFormat>> {
    #[cfg(target_os = "macos")]
    {
        let _ = ffmpeg;
        return avf::list_formats(device);
    }
    #[cfg(target_os = "linux")]
    {
        let _ = ffmpeg;
        return v4l2::list_formats(device);
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    list_formats_dshow(device, ffmpeg)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn list_formats_dshow(device: &str, ffmpeg: Option<&Path>) -> Result<Vec<VideoFormat>> {
    let exe = ffmpeg_path(ffmpeg)?;
    let out = Command::new(&exe)
        .args([
            "-hide_banner",
            "-f",
            "dshow",
            "-list_options",
            "true",
            "-i",
            &format!("video={device}"),
        ])
        .stdin(Stdio::null())
        .output()
        .context("esecuzione ffmpeg -list_options")?;
    let text = String::from_utf8_lossy(&out.stderr);
    let mut formats = Vec::new();
    for line in text.lines() {
        let Some(pos) = line.find("min s=") else { continue };
        let rest = &line[pos + 6..];
        let Some(size) = rest.split_whitespace().next() else {
            continue;
        };
        let Some((w, h)) = size.split_once('x') else {
            continue;
        };
        let mut fps = 0u32;
        if let Some(f) = rest.split("fps=").nth(1) {
            fps = f
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(0.0) as u32;
        }
        let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>()) else {
            continue;
        };
        if !formats
            .iter()
            .any(|f: &VideoFormat| f.width == w && f.height == h)
        {
            formats.push(VideoFormat {
                width: w,
                height: h,
                fps,
            });
        }
    }
    formats.sort_by(|a, b| (b.width * b.height).cmp(&(a.width * a.height)));
    Ok(formats)
}

enum Backend {
    #[cfg(windows)]
    Mf(mf::Reader),
    #[cfg(target_os = "macos")]
    Avf(avf::Reader),
    #[cfg(target_os = "linux")]
    V4l2(v4l2::Reader),
    Ffmpeg {
        child: Child,
        stdout: BufReader<std::process::ChildStdout>,
        frame_bytes: usize,
    },
}

/// Camera aperta: Media Foundation in-process, ffmpeg come ripiego.
pub struct Camera {
    backend: Backend,
    config: CaptureConfig,
    frames: u64,
}

/// Decodifica un frame MJPEG nello spazio colore indicato.
fn decode_jpeg(jpeg: &[u8], cs: ColorSpace) -> Result<(Vec<u8>, usize, usize)> {
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(cs);
    let mut dec = JpegDecoder::new_with_options(ZCursor::new(jpeg), opts);
    let px = dec
        .decode()
        .map_err(|e| anyhow!("decodifica MJPEG: {e:?}"))?;
    let info = dec.info().ok_or_else(|| anyhow!("MJPEG senza intestazione"))?;
    Ok((px, info.width as usize, info.height as usize))
}

impl Camera {
    /// Apre la camera con Media Foundation; se fallisce (o con
    /// `SCANNIO_CAPTURE=ffmpeg`) usa il pipe RGB24 di ffmpeg.
    pub fn open(config: &CaptureConfig) -> Result<Self> {
        #[cfg(windows)]
        if std::env::var("SCANNIO_CAPTURE").map_or(true, |v| v != "ffmpeg") {
            match mf::Reader::open(config.device.as_deref(), config.width, config.height) {
                Ok((reader, name)) => {
                    let mut cam = Camera {
                        config: CaptureConfig {
                            device: Some(name),
                            fps: reader.fps,
                            ..config.clone()
                        },
                        backend: Backend::Mf(reader),
                        frames: 0,
                    };
                    match cam.grab() {
                        Ok(_) => return Ok(cam),
                        Err(e) => log::warn!("Media Foundation senza fotogrammi ({e:#}): uso ffmpeg"),
                    }
                }
                Err(e) => log::warn!("Media Foundation non disponibile ({e:#}): uso ffmpeg"),
            }
        }
        #[cfg(target_os = "macos")]
        if std::env::var("SCANNIO_CAPTURE").map_or(true, |v| v != "ffmpeg") {
            let (reader, name) = avf::Reader::open(config.device.as_deref(), config.width, config.height)?;
            return Ok(Camera {
                config: CaptureConfig {
                    device: Some(name),
                    width: reader.width,
                    height: reader.height,
                    fps: reader.fps,
                    ..config.clone()
                },
                backend: Backend::Avf(reader),
                frames: 0,
            });
        }
        #[cfg(target_os = "linux")]
        if std::env::var("SCANNIO_CAPTURE").map_or(true, |v| v != "ffmpeg") {
            match v4l2::Reader::open(config.device.as_deref(), config.width, config.height) {
                Ok((reader, name)) => {
                    let mut cam = Camera {
                        config: CaptureConfig {
                            device: Some(name),
                            width: reader.width,
                            height: reader.height,
                            fps: reader.fps,
                            ..config.clone()
                        },
                        backend: Backend::V4l2(reader),
                        frames: 0,
                    };
                    match cam.grab() {
                        Ok(_) => return Ok(cam),
                        Err(e) => log::warn!("V4L2 sends no usable frames ({e:#}): using ffmpeg"),
                    }
                }
                Err(e) => log::warn!("V4L2 capture not available ({e:#}): using ffmpeg"),
            }
        }
        Self::open_ffmpeg(config)
    }

    fn open_ffmpeg(config: &CaptureConfig) -> Result<Self> {
        let exe = ffmpeg_path(config.ffmpeg.as_deref())?;
        let device = match &config.device {
            Some(d) => d.clone(),
            None => list_devices(config.ffmpeg.as_deref())?
                .into_iter()
                .next()
                .map(|d| d.name)
                .ok_or_else(|| anyhow!("nessuna videocamera trovata"))?,
        };
        // On Linux ffmpeg wants the node's path, not the camera's name.
        #[cfg(target_os = "linux")]
        let device = v4l2::device_path(&device).unwrap_or(device);
        let (input_format, input, extra) = modes::ffmpeg_input(modes::Os::current(), &device);
        let mut cmd = Command::new(&exe);
        cmd.args(["-hide_banner", "-loglevel", "error", "-fflags", "nobuffer", "-flags", "low_delay", "-f", &input_format])
            .args(&extra)
            .args([
            "-video_size",
            &format!("{}x{}", config.width, config.height),
            "-framerate",
            &config.fps.to_string(),
            "-i",
            &input,
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        log::debug!("avvio: {} {:?}", exe.display(), cmd.get_args().collect::<Vec<_>>());
        let mut child = cmd.spawn().context("avvio ffmpeg per la cattura")?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("stdout di ffmpeg non disponibile"))?;
        let mut cam = Camera {
            backend: Backend::Ffmpeg {
                child,
                stdout: BufReader::with_capacity(1 << 22, stdout),
                frame_bytes: (config.width as usize) * (config.height as usize) * 3,
            },
            config: CaptureConfig {
                device: Some(device),
                ..config.clone()
            },
            frames: 0,
        };
        if let Err(e) = cam.grab() {
            bail!("la camera non ha prodotto fotogrammi: {e:#}");
        }
        Ok(cam)
    }

    pub fn config(&self) -> &CaptureConfig {
        &self.config
    }

    pub fn frames_read(&self) -> u64 {
        self.frames
    }

    /// Legge un frame a piena risoluzione.
    pub fn grab(&mut self) -> Result<Rgb> {
        let (w, h) = (self.config.width as usize, self.config.height as usize);
        let data = match &mut self.backend {
            #[cfg(windows)]
            Backend::Mf(r) => {
                let (px, fw, fh) = r.with_frame(|j| decode_jpeg(j, ColorSpace::RGB))?;
                if (fw, fh) != (w, h) {
                    bail!("frame {fw}x{fh}, atteso {w}x{h}");
                }
                px
            }
            #[cfg(target_os = "macos")]
            Backend::Avf(r) => r.next()?.to_rgb()?.data,
            #[cfg(target_os = "linux")]
            Backend::V4l2(r) => {
                let (px, fw, fh) = r.with_frame(|j| decode_jpeg(j, ColorSpace::RGB))?;
                if (fw, fh) != (w, h) {
                    bail!("frame {fw}x{fh}, expected {w}x{h}");
                }
                px
            }
            Backend::Ffmpeg {
                child,
                stdout,
                frame_bytes,
            } => {
                let mut data = vec![0u8; *frame_bytes];
                let mut filled = 0usize;
                while filled < *frame_bytes {
                    match stdout.read(&mut data[filled..]) {
                        Ok(0) => {
                            let mut err = String::new();
                            if let Some(mut se) = child.stderr.take() {
                                let _ = se.read_to_string(&mut err);
                            }
                            bail!("ffmpeg ha chiuso lo stream: {}", err.trim());
                        }
                        Ok(n) => filled += n,
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(e) => return Err(e).context("lettura frame dalla camera"),
                    }
                }
                data
            }
        };
        self.count_frame(&data);
        Ok(Rgb::from_vec(w, h, data))
    }

    /// Frame in scala di grigi col lato lungo ridotto a `max_side`, per il
    /// live. Con Media Foundation decodifica solo la luminanza (niente
    /// upsampling del croma né conversione colore).
    pub fn grab_preview(&mut self, max_side: usize) -> Result<Gray> {
        let gray = match &mut self.backend {
            #[cfg(windows)]
            Backend::Mf(r) => {
                let (px, w, h) = r.with_frame(|j| decode_jpeg(j, ColorSpace::Luma))?;
                self.count_frame(&px);
                Gray::from_vec(w, h, px)
            }
            #[cfg(target_os = "macos")]
            Backend::Avf(r) => {
                let small = r.next()?.preview(max_side)?;
                self.count_frame(&small.data);
                Gray::from_rgb(&small)
            }
            #[cfg(target_os = "linux")]
            Backend::V4l2(r) => {
                let (px, w, h) = r.with_frame(|j| decode_jpeg(j, ColorSpace::Luma))?;
                self.count_frame(&px);
                Gray::from_vec(w, h, px)
            }
            Backend::Ffmpeg { .. } => Gray::from_rgb(&self.grab()?),
        };
        Ok(downscale_to(&gray, max_side).0)
    }

    /// Anteprima a colori ridotta a `max_side` più il fotogramma sorgente
    /// (il JPEG, decodificato solo se si scatta).
    fn grab_live(&mut self, max_side: usize) -> Result<Preview> {
        let source = match &mut self.backend {
            #[cfg(windows)]
            Backend::Mf(r) => Source::Jpeg(r.with_frame(|j| Ok(j.to_vec()))?),
            #[cfg(target_os = "macos")]
            Backend::Avf(r) => Source::Pixels(r.next()?),
            #[cfg(target_os = "linux")]
            Backend::V4l2(r) => Source::Jpeg(r.with_frame(|j| Ok(j.to_vec()))?),
            Backend::Ffmpeg { .. } => Source::Rgb(self.grab()?),
        };
        let image = match &source {
            Source::Jpeg(j) => {
                let (px, w, h) = decode_jpeg(j, ColorSpace::RGB)?;
                self.count_frame(&px);
                box_down(&Rgb::from_vec(w, h, px), max_side)
            }
            #[cfg(target_os = "macos")]
            Source::Pixels(f) => {
                let small = f.preview(max_side)?;
                self.count_frame(&small.data);
                small
            }
            Source::Rgb(full) => box_down(full, max_side),
        };
        Ok(Preview { seq: 0, image, source })
    }

    fn count_frame(&mut self, data: &[u8]) {
        self.frames += 1;
        if self.frames <= 3 {
            let mut sum = 0u64;
            let mut n = 0usize;
            for (i, v) in data.iter().enumerate() {
                if i % 97 == 0 {
                    sum += *v as u64;
                    n += 1;
                }
            }
            let mean = sum as f32 / n.max(1) as f32;
            if mean < 12.0 {
                log::warn!(
                    "frame molto scuro (media {mean:.1}): controlla che l'obiettivo non sia coperto e che la luce sia accesa"
                );
            }
        }
    }

    /// Frame grezzo in PNG, per il debug del dispositivo.
    pub fn save_png(&mut self, path: &Path) -> Result<()> {
        let img = self.grab()?;
        let buffer = image::RgbImage::from_raw(img.w as u32, img.h as u32, img.data)
            .ok_or_else(|| anyhow!("dimensioni incoerenti"))?;
        buffer.save(path).context("scrittura frame")?;
        Ok(())
    }
}

/// Riduzione a media di blocchi interi: veloce e senza aliasing.
fn box_down(src: &Rgb, max_side: usize) -> Rgb {
    let k = src.w.max(src.h).div_ceil(max_side.max(1)).max(1);
    let (w, h) = (src.w / k, src.h / k);
    let mut out = vec![0u8; w * h * 3];
    let n = (k * k) as u32;
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0u32; 3];
            for yy in y * k..y * k + k {
                let row = &src.data[(yy * src.w + x * k) * 3..(yy * src.w + x * k + k) * 3];
                for px in row.chunks_exact(3) {
                    acc[0] += px[0] as u32;
                    acc[1] += px[1] as u32;
                    acc[2] += px[2] as u32;
                }
            }
            let o = (y * w + x) * 3;
            for c in 0..3 {
                out[o + c] = (acc[c] / n) as u8;
            }
        }
    }
    Rgb::from_vec(w, h, out)
}

enum Source {
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    Jpeg(Vec<u8>),
    /// A frame already decoded by the system (macOS), converted only when a shot is taken.
    #[cfg(target_os = "macos")]
    Pixels(avf::Frame),
    Rgb(Rgb),
}

/// Fotogramma del live: anteprima ridotta a colori e sorgente intera.
pub struct Preview {
    /// Numero progressivo del fotogramma (salti = fotogrammi scartati).
    pub seq: u64,
    pub image: Rgb,
    source: Source,
}

impl Preview {
    /// Il JPEG della camera, se il fotogramma è arrivato compresso.
    pub fn jpeg(&self) -> Option<&[u8]> {
        match &self.source {
            Source::Jpeg(j) => Some(j),
            _ => None,
        }
    }

    /// Lo **stesso** fotogramma a piena risoluzione: lo scatto usa quello
    /// giudicato fermo, non uno letto dopo (la mano può essere già tornata).
    pub fn full(&self) -> Result<Rgb> {
        match &self.source {
            Source::Jpeg(j) => {
                let (px, w, h) = decode_jpeg(j, ColorSpace::RGB)?;
                Ok(Rgb::from_vec(w, h, px))
            }
            #[cfg(target_os = "macos")]
            Source::Pixels(f) => f.to_rgb(),
            Source::Rgb(full) => Ok(full.clone()),
        }
    }
}

type Slot = (Mutex<Option<Result<Preview, String>>>, Condvar);

/// Camera letta da un thread dedicato che tiene **solo l'ultimo**
/// fotogramma: se l'analisi è più lenta della camera i fotogrammi vecchi si
/// scartano invece di accodarsi (la coda dava ~1 s di ritardo al live).
pub struct LiveCamera {
    slot: Arc<Slot>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    config: CaptureConfig,
}

impl LiveCamera {
    /// Apre la camera nel thread di lettura; anteprime col lato lungo
    /// ridotto a circa `max_side`.
    pub fn open(config: &CaptureConfig, max_side: usize) -> Result<Self> {
        let slot: Arc<Slot> = Arc::new((Mutex::new(None), Condvar::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let (cfg, s, st) = (config.clone(), slot.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut cam = match Camera::open(&cfg) {
                Ok(c) => {
                    let _ = tx.send(Ok(c.config().clone()));
                    c
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            };
            let mut seq = 0u64;
            while !st.load(Ordering::Relaxed) {
                let r = cam.grab_live(max_side).map_err(|e| format!("{e:#}"));
                let failed = r.is_err();
                seq += 1;
                *s.0.lock().unwrap() = Some(r.map(|p| Preview { seq, ..p }));
                s.1.notify_all();
                if failed {
                    return;
                }
            }
        });
        let config = rx
            .recv()
            .map_err(|_| anyhow!("thread della camera terminato"))??;
        Ok(Self { slot, stop, thread: Some(thread), config })
    }

    pub fn config(&self) -> &CaptureConfig {
        &self.config
    }

    /// Il fotogramma più recente non ancora letto (attende il prossimo).
    pub fn next(&self) -> Result<Preview> {
        let (lock, cv) = &*self.slot;
        let mut g = lock.lock().unwrap();
        loop {
            if let Some(r) = g.take() {
                return r.map_err(|e| anyhow!(e));
            }
            let (ng, to) = cv.wait_timeout(g, std::time::Duration::from_secs(5)).unwrap();
            g = ng;
            if to.timed_out() && g.is_none() {
                bail!("la camera non manda fotogrammi da 5 s");
            }
        }
    }
}

impl Drop for LiveCamera {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        if let Backend::Ffmpeg { child, .. } = &mut self.backend {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Salva il frame corrente su file PNG.
pub fn save_snapshot(cam: &mut Camera, path: &Path) -> Result<()> {
    cam.save_png(path)
}

/// Scrive un'immagine RGB in PNG (usato dai test e dal debug).
pub fn write_png(path: &Path, img: &Rgb) -> Result<()> {
    let buffer = image::RgbImage::from_raw(img.w as u32, img.h as u32, img.data.clone())
        .ok_or_else(|| anyhow!("dimensioni incoerenti"))?;
    let mut f = std::fs::File::create(path).context("creazione file")?;
    let mut cursor = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(buffer)
        .write_to(&mut cursor, image::ImageFormat::Png)
        .context("codifica PNG")?;
    f.write_all(&cursor.into_inner()).context("scrittura PNG")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_have_fixed_size() {
        let cfg = CaptureConfig {
            width: 64,
            height: 48,
            ..Default::default()
        };
        let bytes = cfg.width as usize * cfg.height as usize * 3;
        assert_eq!(bytes, 64 * 48 * 3);
    }

    #[test]
    fn writes_png_roundtrip() {
        let img = Rgb::new(16, 16, 200);
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("test-tmp");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("scannio-capture-test.png");
        write_png(&path, &img).unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        assert!(meta.len() > 50);
        let _ = std::fs::remove_file(&path);
    }
}
