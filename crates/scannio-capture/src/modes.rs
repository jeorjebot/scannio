//! Choosing what to ask a camera for. Pure functions, tested on every system,
//! that the platform backends share.

/// A mode a camera offers: whether it is MJPEG, its size and best frame rate.
#[cfg_attr(windows, allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    pub mjpeg: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

/// The operating system, for the parts of the ffmpeg command that differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    Mac,
    Linux,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
}

/// The MJPEG mode to open: the requested size at its best frame rate, or the
/// largest MJPEG mode when the size is 0×0 or not offered. The flag says
/// whether that is what was asked for.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn pick_mjpeg(modes: &[Mode], width: u32, height: u32) -> Option<(Mode, bool)> {
    let mjpeg = || modes.iter().filter(|m| m.mjpeg);
    let any_size = width == 0 || height == 0;
    if !any_size {
        if let Some(m) = mjpeg().filter(|m| (m.width, m.height) == (width, height)).max_by_key(|m| m.fps) {
            return Some((*m, true));
        }
    }
    mjpeg()
        .max_by_key(|m| (m.width as u64 * m.height as u64, m.fps))
        .map(|m| (*m, any_size))
}

/// Frames per second from a frame interval of `num/den` seconds, rounded.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn fps_of_interval(num: u32, den: u32) -> u32 {
    if num == 0 {
        return 0;
    }
    ((den as u64 + num as u64 / 2) / num as u64) as u32
}

/// The sizes a camera offers, each once at its best frame rate, largest first.
#[cfg_attr(windows, allow(dead_code))]
pub fn formats(modes: &[Mode]) -> Vec<crate::VideoFormat> {
    let mut out: Vec<crate::VideoFormat> = Vec::new();
    for m in modes {
        match out.iter_mut().find(|v| (v.width, v.height) == (m.width, m.height)) {
            Some(v) => v.fps = v.fps.max(m.fps),
            None => out.push(crate::VideoFormat { width: m.width, height: m.height, fps: m.fps }),
        }
    }
    out.sort_by_key(|v| std::cmp::Reverse(v.width as u64 * v.height as u64));
    out
}

/// ffmpeg's input for a camera: the `-f` format, the `-i` input and any
/// options that go between them. On Linux `device` is the node's path.
pub fn ffmpeg_input(os: Os, device: &str) -> (String, String, Vec<String>) {
    match os {
        Os::Windows => ("dshow".into(), format!("video={device}"), vec!["-rtbufsize".into(), "512M".into()]),
        Os::Mac => ("avfoundation".into(), format!("{device}:none"), vec![]),
        Os::Linux => ("v4l2".into(), device.into(), vec!["-input_format".into(), "mjpeg".into()]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(mjpeg: bool, width: u32, height: u32, fps: u32) -> Mode {
        Mode { mjpeg, width, height, fps }
    }

    #[test]
    fn picks_the_requested_mjpeg_size_at_its_best_rate() {
        let modes = [
            mode(true, 4608, 3456, 5),
            mode(true, 4608, 3456, 7),
            mode(false, 4608, 3456, 2),
            mode(true, 1920, 1080, 30),
        ];
        assert_eq!(pick_mjpeg(&modes, 4608, 3456), Some((mode(true, 4608, 3456, 7), true)));
    }

    #[test]
    fn picks_the_largest_mjpeg_when_size_is_zero_or_missing() {
        let modes = [mode(true, 1920, 1080, 30), mode(true, 4608, 3456, 7), mode(false, 8000, 6000, 1)];
        assert_eq!(pick_mjpeg(&modes, 0, 0), Some((mode(true, 4608, 3456, 7), true)));
        assert_eq!(pick_mjpeg(&modes, 3264, 2448), Some((mode(true, 4608, 3456, 7), false)));
    }

    #[test]
    fn no_mjpeg_means_no_pick() {
        assert_eq!(pick_mjpeg(&[mode(false, 640, 480, 30)], 0, 0), None);
        assert_eq!(pick_mjpeg(&[], 0, 0), None);
    }

    #[test]
    fn frame_rate_from_a_frame_interval() {
        assert_eq!(fps_of_interval(1, 30), 30);
        assert_eq!(fps_of_interval(1001, 30000), 30);
        assert_eq!(fps_of_interval(2, 15), 8);
        assert_eq!(fps_of_interval(0, 30), 0);
    }

    #[test]
    fn formats_keep_each_size_once_at_its_best_rate_largest_first() {
        let modes = [
            mode(false, 640, 480, 30),
            mode(true, 4608, 3456, 7),
            mode(false, 4608, 3456, 2),
            mode(true, 640, 480, 15),
        ];
        let f = formats(&modes);
        assert_eq!(f.iter().map(|v| v.label()).collect::<Vec<_>>(), ["4608x3456@7", "640x480@30"]);
    }

    #[test]
    fn ffmpeg_input_per_system() {
        assert_eq!(
            ffmpeg_input(Os::Windows, "IRIScan Desk"),
            ("dshow".into(), "video=IRIScan Desk".into(), vec!["-rtbufsize".into(), "512M".into()])
        );
        assert_eq!(ffmpeg_input(Os::Mac, "ET24A"), ("avfoundation".into(), "ET24A:none".into(), vec![]));
        assert_eq!(
            ffmpeg_input(Os::Linux, "/dev/video0"),
            ("v4l2".into(), "/dev/video0".into(), vec!["-input_format".into(), "mjpeg".into()])
        );
    }
}
