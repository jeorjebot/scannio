//! In-process capture through Video4Linux2 (Linux).
//!
//! As with Media Foundation on Windows, the camera's own MJPEG is requested
//! and handed over untouched: a frame arrives compressed (about 1 MB instead
//! of 48 MB of RGB at 16 MP) and is decoded here, at full size only when a
//! shot is taken.
//!
//! Only standard V4L2 requests are sent: querying capabilities and modes,
//! setting the format and frame interval, and streaming.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use v4l::buffer::Type;
use v4l::capability::Flags;
use v4l::frameinterval::FrameIntervalEnum;
use v4l::framesize::FrameSizeEnum;
use v4l::io::mmap::Stream;
use v4l::io::traits::CaptureStream;
use v4l::video::capture::Parameters;
use v4l::video::Capture;
use v4l::{Device, Format, FourCC};

use crate::modes::{self, Mode};
use crate::VideoFormat;

const MJPG: &[u8; 4] = b"MJPG";

/// Buffers queued with the driver. Two keep latency low: with more, a slow
/// reader gets frames that were taken a while ago.
const BUFFERS: u32 = 2;

/// A node that can capture video, as `/dev/videoN` and the camera's name.
struct Node {
    path: PathBuf,
    name: String,
}

/// Capture nodes, in node order. A UVC camera also creates a metadata node,
/// which cannot capture video and is left out.
fn nodes() -> Vec<Node> {
    let mut out: Vec<(usize, Node)> = v4l::context::enum_devices()
        .into_iter()
        .filter_map(|n| {
            let caps = Device::with_path(n.path()).ok()?.query_caps().ok()?;
            let flags = caps.capabilities;
            (flags.contains(Flags::VIDEO_CAPTURE) && flags.contains(Flags::STREAMING))
                .then(|| (n.index(), Node { path: n.path().to_path_buf(), name: caps.card }))
        })
        .collect();
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, n)| n).collect()
}

/// Cameras as `(name, path)`.
pub fn list_devices() -> Result<Vec<(String, String)>> {
    Ok(nodes()
        .into_iter()
        .map(|n| (n.name, n.path.display().to_string()))
        .collect())
}

/// The camera called `device` (by name or by path), or the first one.
fn find(device: Option<&str>) -> Result<Node> {
    nodes()
        .into_iter()
        .find(|n| match device {
            None => true,
            Some(d) => n.name == d || n.path == Path::new(d),
        })
        .ok_or_else(|| match device {
            Some(d) => anyhow!("V4L2 cannot find the camera \"{d}\""),
            None => anyhow!("V4L2 finds no camera"),
        })
}

/// The path ffmpeg needs for a camera named `device`.
pub fn device_path(device: &str) -> Result<String> {
    Ok(find(Some(device))?.path.display().to_string())
}

/// Every mode the device declares. Stepwise sizes count only at their largest.
fn modes(dev: &Device) -> Result<Vec<Mode>> {
    let mut out = Vec::new();
    for desc in dev.enum_formats().context("listing the camera's formats")? {
        let fourcc = desc.fourcc;
        let mjpeg = fourcc == FourCC::new(MJPG);
        for size in dev.enum_framesizes(fourcc).unwrap_or_default() {
            let (width, height) = match size.size {
                FrameSizeEnum::Discrete(d) => (d.width, d.height),
                FrameSizeEnum::Stepwise(s) => (s.max_width, s.max_height),
            };
            let fps = dev
                .enum_frameintervals(fourcc, width, height)
                .unwrap_or_default()
                .into_iter()
                .map(|i| match i.interval {
                    FrameIntervalEnum::Discrete(f) => modes::fps_of_interval(f.numerator, f.denominator),
                    FrameIntervalEnum::Stepwise(s) => modes::fps_of_interval(s.min.numerator, s.min.denominator),
                })
                .max()
                .unwrap_or(0);
            out.push(Mode { mjpeg, width, height, fps });
        }
    }
    Ok(out)
}

/// The sizes the camera declares, largest first.
pub fn list_formats(device: &str) -> Result<Vec<VideoFormat>> {
    let node = find(Some(device))?;
    let dev = Device::with_path(&node.path).with_context(|| format!("opening {}", node.path.display()))?;
    Ok(modes::formats(&modes(&dev)?))
}

pub struct Reader {
    // Declared before the device so it is dropped first.
    stream: Stream<'static>,
    _dev: Device,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl Reader {
    /// Opens the camera's MJPEG at the requested size, or the largest MJPEG
    /// size if that one is missing (or 0×0). Returns the reader and the
    /// device's actual name.
    pub fn open(device: Option<&str>, width: u32, height: u32) -> Result<(Self, String)> {
        let node = find(device)?;
        let path = node.path.display().to_string();
        let dev = Device::with_path(&node.path).with_context(|| format!("opening {path}"))?;
        let (mode, exact) = modes::pick_mjpeg(&modes(&dev)?, width, height)
            .ok_or_else(|| anyhow!("{} offers no MJPEG", node.name))?;
        if !exact {
            log::warn!(
                "{}: no MJPEG {width}x{height}, using the largest {}x{}",
                node.name,
                mode.width,
                mode.height
            );
        }
        let set = dev
            .set_format(&Format::new(mode.width, mode.height, FourCC::new(MJPG)))
            .context("setting the format")?;
        if set.fourcc != FourCC::new(MJPG) || (set.width, set.height) != (mode.width, mode.height) {
            bail!(
                "{} refused MJPEG {}x{} (got {} {}x{})",
                node.name,
                mode.width,
                mode.height,
                set.fourcc,
                set.width,
                set.height
            );
        }
        if mode.fps > 0 {
            if let Err(e) = dev.set_params(&Parameters::with_fps(mode.fps)) {
                log::warn!("{}: cannot set {} fps: {e}", node.name, mode.fps);
            }
        }
        let mut stream =
            Stream::with_buffers(&dev, Type::VideoCapture, BUFFERS).context("starting the stream")?;
        stream.set_timeout(Duration::from_secs(10));
        log::info!("V4L2: {} MJPEG {}x{}@{} ({path})", node.name, mode.width, mode.height, mode.fps);
        Ok((
            Reader { stream, _dev: dev, width: mode.width, height: mode.height, fps: mode.fps },
            node.name,
        ))
    }

    /// Hands `f` the JPEG of the next frame, straight from the driver's buffer.
    pub fn with_frame<R>(&mut self, f: impl FnOnce(&[u8]) -> Result<R>) -> Result<R> {
        // An empty buffer (a dropped or incomplete frame) is skipped.
        for _ in 0..10 {
            let (buf, meta) = self.stream.next().context("reading a frame")?;
            let n = (meta.bytesused as usize).min(buf.len());
            if n > 0 {
                return f(&buf[..n]);
            }
        }
        bail!("the camera keeps sending empty frames")
    }
}
