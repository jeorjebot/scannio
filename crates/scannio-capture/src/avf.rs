//! In-process capture through AVFoundation (macOS).
//!
//! On macOS a UVC camera never hands over its MJPEG: AVFoundation always
//! decodes it (the CZUR ET24A, for one, only offers `420v`). Frames are
//! therefore requested as BGRA, converted by the system with the right colour
//! matrix, and **only the latest** is kept (like the `LiveCamera` thread): the
//! buffer stays with AVFoundation and the full-resolution RGB conversion only
//! happens when a shot is taken.
//!
//! The camera permission belongs to the process that opens the camera: from
//! Terminal it is Terminal's; an `.app` must declare `NSCameraUsageDescription`.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, ProtocolObject};
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceDiscoverySession,
    AVCaptureDeviceFormat, AVCaptureDeviceInput, AVCaptureDevicePosition,
    AVCaptureDeviceTypeBuiltInWideAngleCamera, AVCaptureDeviceTypeExternal, AVCaptureOutput,
    AVCaptureSession, AVCaptureVideoDataOutput, AVCaptureVideoDataOutputSampleBufferDelegate,
    AVFrameRateRange, AVMediaTypeVideo,
};
use objc2_core_foundation::{CFRetained, CFString};
use objc2_core_media::{CMSampleBuffer, CMVideoFormatDescriptionGetDimensions};
use objc2_core_video::{
    kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA, kCVReturnSuccess, CVPixelBuffer,
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSObject, NSObjectProtocol, NSString};
use rayon::prelude::*;
use scannio_core::image::Rgb;

use crate::VideoFormat;

// ---------------------------------------------------------------------------
// Frame
// ---------------------------------------------------------------------------

/// A BGRA frame still in AVFoundation's buffer.
pub struct Frame(CFRetained<CVPixelBuffer>);

// A CVPixelBuffer can be retained and released from any thread; its pixels are
// only read inside `lock`, read-only.
unsafe impl Send for Frame {}

impl Frame {
    pub fn width(&self) -> usize {
        CVPixelBufferGetWidth(&self.0)
    }

    pub fn height(&self) -> usize {
        CVPixelBufferGetHeight(&self.0)
    }

    /// Hands `f` the BGRA pixels (rows of `stride` bytes) while the buffer is locked.
    fn lock<R>(&self, f: impl FnOnce(&[u8], usize, usize, usize) -> R) -> Result<R> {
        let pb = &*self.0;
        if CVPixelBufferGetPixelFormatType(pb) != kCVPixelFormatType_32BGRA {
            bail!("frame is not BGRA");
        }
        let ro = CVPixelBufferLockFlags::ReadOnly;
        if unsafe { CVPixelBufferLockBaseAddress(pb, ro) } != kCVReturnSuccess {
            bail!("CVPixelBufferLockBaseAddress");
        }
        let (w, h) = (CVPixelBufferGetWidth(pb), CVPixelBufferGetHeight(pb));
        let stride = CVPixelBufferGetBytesPerRow(pb);
        let base = CVPixelBufferGetBaseAddress(pb) as *const u8;
        let r = if base.is_null() || stride < w * 4 {
            Err(anyhow!("invalid frame buffer"))
        } else {
            let data = unsafe { std::slice::from_raw_parts(base, stride * h) };
            Ok(f(data, stride, w, h))
        };
        unsafe { CVPixelBufferUnlockBaseAddress(pb, ro) };
        r
    }

    /// The whole frame as RGB.
    pub fn to_rgb(&self) -> Result<Rgb> {
        self.lock(|src, stride, w, h| {
            let mut out = vec![0u8; w * h * 3];
            out.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
                let s = &src[y * stride..y * stride + w * 4];
                for (d, p) in row.chunks_exact_mut(3).zip(s.chunks_exact(4)) {
                    d[0] = p[2];
                    d[1] = p[1];
                    d[2] = p[0];
                }
            });
            Rgb::from_vec(w, h, out)
        })
    }

    /// RGB preview reduced by averaging whole blocks, long side ≤ `max_side`.
    pub fn preview(&self, max_side: usize) -> Result<Rgb> {
        self.lock(|src, stride, sw, sh| {
            let k = sw.max(sh).div_ceil(max_side.max(1)).max(1);
            let (w, h) = (sw / k, sh / k);
            let n = (k * k) as u32;
            let mut out = vec![0u8; w * h * 3];
            out.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
                for x in 0..w {
                    let mut acc = [0u32; 3];
                    for yy in y * k..y * k + k {
                        let s = &src[yy * stride + x * k * 4..yy * stride + (x * k + k) * 4];
                        for p in s.chunks_exact(4) {
                            acc[0] += p[2] as u32;
                            acc[1] += p[1] as u32;
                            acc[2] += p[0] as u32;
                        }
                    }
                    for c in 0..3 {
                        row[x * 3 + c] = (acc[c] / n) as u8;
                    }
                }
            });
            Rgb::from_vec(w, h, out)
        })
    }
}

// ---------------------------------------------------------------------------
// Delegate: receives frames on AVFoundation's queue
// ---------------------------------------------------------------------------

type Slot = (Mutex<Option<Frame>>, Condvar);

struct SinkIvars {
    slot: Arc<Slot>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "ScannioFrameSink"]
    #[ivars = SinkIvars]
    struct Sink;

    unsafe impl NSObjectProtocol for Sink {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Sink {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn did_output(
            &self,
            _out: &AVCaptureOutput,
            sample: &CMSampleBuffer,
            _conn: &AVCaptureConnection,
        ) {
            let Some(buf) = (unsafe { sample.image_buffer() }) else {
                return;
            };
            let (lock, cv) = &*self.ivars().slot;
            if let Ok(mut g) = lock.lock() {
                // The previous frame, if nobody read it, goes straight back to AVFoundation.
                *g = Some(Frame(buf));
                cv.notify_all();
            }
        }
    }
);

impl Sink {
    fn new(slot: Arc<Slot>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(SinkIvars { slot });
        unsafe { msg_send![super(this), init] }
    }
}

// ---------------------------------------------------------------------------
// Devices and formats
// ---------------------------------------------------------------------------

fn devices() -> Vec<Retained<AVCaptureDevice>> {
    let list = unsafe {
        let types = NSArray::from_slice(&[
            AVCaptureDeviceTypeExternal,
            AVCaptureDeviceTypeBuiltInWideAngleCamera,
        ]);
        AVCaptureDeviceDiscoverySession::discoverySessionWithDeviceTypes_mediaType_position(
            &types,
            AVMediaTypeVideo,
            AVCaptureDevicePosition::Unspecified,
        )
        .devices()
        .to_vec()
    };
    // macOS does not guarantee the order: external USB cameras go first, so the
    // interface (which opens the first one) picks the scanner, not FaceTime.
    let external = unsafe { AVCaptureDeviceTypeExternal };
    let mut list = list;
    list.sort_by_key(|d| !unsafe { d.deviceType() }.isEqualToString(external));
    list
}

fn name(dev: &AVCaptureDevice) -> String {
    unsafe { dev.localizedName() }.to_string()
}

/// Cameras AVFoundation can see, external (USB) ones first.
pub fn list_devices() -> Result<Vec<String>> {
    Ok(devices().iter().map(|d| name(d)).collect())
}

fn dims(f: &AVCaptureDeviceFormat) -> (u32, u32) {
    let d = unsafe { CMVideoFormatDescriptionGetDimensions(&f.formatDescription()) };
    (d.width.max(0) as u32, d.height.max(0) as u32)
}

/// The range with the highest frame rate.
fn fastest(f: &AVCaptureDeviceFormat) -> Option<Retained<AVFrameRateRange>> {
    unsafe { f.videoSupportedFrameRateRanges() }
        .to_vec()
        .into_iter()
        .max_by(|a, b| unsafe { a.maxFrameRate().total_cmp(&b.maxFrameRate()) })
}

fn find(device: Option<&str>) -> Result<Retained<AVCaptureDevice>> {
    devices()
        .into_iter()
        .find(|d| device.map_or(true, |n| name(d) == n))
        .ok_or_else(|| match device {
            Some(n) => anyhow!("AVFoundation cannot find the camera \"{n}\""),
            None => anyhow!("AVFoundation finds no camera"),
        })
}

/// The device's formats, largest first; for each size, the highest frame rate.
pub fn list_formats(device: &str) -> Result<Vec<VideoFormat>> {
    let dev = find(Some(device))?;
    let mut out: Vec<VideoFormat> = Vec::new();
    for f in unsafe { dev.formats() }.to_vec() {
        let (width, height) = dims(&f);
        let fps = fastest(&f)
            .map_or(0.0, |r| unsafe { r.maxFrameRate() })
            .round() as u32;
        match out
            .iter_mut()
            .find(|v| (v.width, v.height) == (width, height))
        {
            Some(v) => v.fps = v.fps.max(fps),
            None => out.push(VideoFormat { width, height, fps }),
        }
    }
    out.sort_by(|a, b| (b.width * b.height).cmp(&(a.width * a.height)));
    Ok(out)
}

/// Camera permission: asks for it if it has not been decided yet.
fn ensure_access() -> Result<()> {
    let media =
        unsafe { AVMediaTypeVideo }.ok_or_else(|| anyhow!("AVMediaTypeVideo is not available"))?;
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) } {
        AVAuthorizationStatus::Authorized => Ok(()),
        AVAuthorizationStatus::NotDetermined => {
            let (tx, rx) = std::sync::mpsc::channel();
            let block = RcBlock::new(move |ok: Bool| {
                let _ = tx.send(ok.as_bool());
            });
            unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &block) };
            // An executable without a bundle can get `false` even when the
            // permission belongs to the app launching it (Terminal): try anyway;
            // if it is really missing, the camera sends black frames.
            if rx.recv_timeout(Duration::from_secs(120)) != Ok(true) {
                log::warn!("camera permission not confirmed: trying anyway");
            }
            Ok(())
        }
        _ => bail!(
            "camera access denied: allow it in System Settings → Privacy & Security → Camera \
             for the app scannio is launched from (Terminal, for example)"
        ),
    }
}

// ---------------------------------------------------------------------------
// Reader
// ---------------------------------------------------------------------------

pub struct Reader {
    session: Retained<AVCaptureSession>,
    output: Retained<AVCaptureVideoDataOutput>,
    _sink: Retained<Sink>,
    _queue: DispatchRetained<DispatchQueue>,
    slot: Arc<Slot>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

/// Sets format and frame rate on the device. Must be repeated after
/// `startRunning`: on start the session applies its preset over the format.
fn configure(
    dev: &AVCaptureDevice,
    fmt: &AVCaptureDeviceFormat,
    range: Option<&AVFrameRateRange>,
) -> Result<()> {
    unsafe {
        dev.lockForConfiguration()
            .map_err(|e| anyhow!("configuring the camera: {}", e.localizedDescription()))?;
        dev.setActiveFormat(fmt);
        if let Some(r) = range {
            // The declared duration (e.g. 1/15.000015 s), not a computed 1/fps.
            dev.setActiveVideoMinFrameDuration(r.minFrameDuration());
            dev.setActiveVideoMaxFrameDuration(r.minFrameDuration());
        }
        dev.unlockForConfiguration();
    }
    Ok(())
}

impl Reader {
    /// Opens the camera at the requested size, or the largest one if that size
    /// is missing (or 0×0). Returns the reader and the device's actual name.
    pub fn open(device: Option<&str>, width: u32, height: u32) -> Result<(Self, String)> {
        ensure_access()?;
        let dev = find(device)?;
        let dev_name = name(&dev);
        let formats = unsafe { dev.formats() }.to_vec();
        let by_fps = |f: &&Retained<AVCaptureDeviceFormat>| {
            fastest(f).map_or(0.0, |r| unsafe { r.maxFrameRate() })
        };
        let exact = formats
            .iter()
            .filter(|f| dims(f) == (width, height))
            .max_by(|a, b| by_fps(a).total_cmp(&by_fps(b)));
        let fmt = match exact {
            Some(f) => f.clone(),
            None => {
                let f = formats
                    .iter()
                    .max_by(|a, b| {
                        let (aw, ah) = dims(a);
                        let (bw, bh) = dims(b);
                        (aw as u64 * ah as u64)
                            .cmp(&(bw as u64 * bh as u64))
                            .then(by_fps(a).total_cmp(&by_fps(b)))
                    })
                    .ok_or_else(|| anyhow!("the camera declares no formats"))?
                    .clone();
                if width > 0 && height > 0 {
                    let (w, h) = dims(&f);
                    log::warn!(
                        "{dev_name}: no {width}x{height}, using the largest format {w}x{h}"
                    );
                }
                f
            }
        };
        let range = fastest(&fmt);
        let (w, h) = dims(&fmt);
        let fps = range
            .as_ref()
            .map_or(0.0, |r| unsafe { r.maxFrameRate() })
            .round() as u32;

        let slot: Arc<Slot> = Arc::new((Mutex::new(None), Condvar::new()));
        unsafe {
            let session = AVCaptureSession::new();
            let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&dev)
                .map_err(|e| anyhow!("opening \"{dev_name}\": {}", e.localizedDescription()))?;
            if !session.canAddInput(&input) {
                bail!("\"{dev_name}\" cannot be used (another app may be using it)");
            }
            session.addInput(&input);

            let output = AVCaptureVideoDataOutput::new();
            // kCVPixelBufferPixelFormatTypeKey is a CFString, toll-free bridged with NSString.
            let key: &NSString =
                &*(kCVPixelBufferPixelFormatTypeKey as *const CFString as *const NSString);
            let value = NSNumber::numberWithUnsignedInt(kCVPixelFormatType_32BGRA);
            let settings =
                NSDictionary::<NSString, AnyObject>::from_slices(&[key], &[&**value as &AnyObject]);
            output.setVideoSettings(Some(&settings));
            output.setAlwaysDiscardsLateVideoFrames(true);
            let queue = DispatchQueue::new("scannio.capture", None);
            let sink = Sink::new(slot.clone());
            output.setSampleBufferDelegate_queue(
                Some(ProtocolObject::from_ref(&*sink)),
                Some(&queue),
            );
            if !session.canAddOutput(&output) {
                bail!("the session does not accept the video output");
            }
            session.addOutput(&output);

            configure(&dev, &fmt, range.as_deref())?;
            session.startRunning();
            configure(&dev, &fmt, range.as_deref())?;
            log::info!("AVFoundation: {dev_name} {w}x{h}@{fps} (BGRA)");
            Ok((
                Reader {
                    session,
                    output,
                    _sink: sink,
                    _queue: queue,
                    slot,
                    width: w,
                    height: h,
                    fps,
                },
                dev_name,
            ))
        }
    }

    /// The most recent unread frame at the opened size (frames that arrived
    /// before the format change are dropped).
    pub fn next(&mut self) -> Result<Frame> {
        let (lock, cv) = &*self.slot;
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut g = lock.lock().unwrap();
        loop {
            if let Some(f) = g.take() {
                if (f.width(), f.height()) == (self.width as usize, self.height as usize) {
                    return Ok(f);
                }
                log::debug!(
                    "dropped a {}x{} frame (expected {}x{})",
                    f.width(),
                    f.height(),
                    self.width,
                    self.height
                );
                continue;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                bail!("the camera has sent no frames for 10 s");
            }
            g = cv.wait_timeout(g, left).unwrap().0;
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // Without stopRunning the camera stays on (and busy).
        unsafe {
            self.session.stopRunning();
            self.output.setSampleBufferDelegate_queue(None, None);
        }
    }
}
