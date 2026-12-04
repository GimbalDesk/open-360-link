use crate::{
    formats::CaptureFormat,
    video_engine::{
        advertised::{nominal_rate, push_range},
        Format,
    },
};

// Mirrors v4l2_fract in v4l2_formats.c. V4L2 reports seconds per frame.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Interval {
    num: u32,
    den: u32,
}

impl Interval {
    fn fps(self) -> f64 {
        f64::from(self.den) / f64::from(self.num)
    }

    fn ffmpeg_rate(self) -> String {
        let (mut a, mut b) = (self.den, self.num);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let (num, den) = (self.den / a, self.num / a);
        if den == 1 {
            num.to_string()
        } else {
            format!("{num}/{den}")
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NativeRange {
    pixel: u32,
    width: u32,
    height: u32,
    shortest: Interval,
    longest: Interval,
    step: Interval,
}

struct InputMode {
    format: CaptureFormat,
    codec: &'static str,
    interval: Interval,
}

impl NativeRange {
    fn append(self, modes: &mut Vec<InputMode>) {
        // FFmpeg's V4L2 -input_format accepts codec or raw pixel format names.
        // Leave unfamiliar fourccs to automatic negotiation rather than inventing a mapping.
        let codec = match &self.pixel.to_le_bytes() {
            b"MJPG" | b"JPEG" => "mjpeg",
            b"YUYV" => "yuyv422",
            b"UYVY" => "uyvy422",
            b"NV12" => "nv12",
            b"YU12" => "yuv420p",
            b"422P" => "yuv422p",
            b"RGB3" => "rgb24",
            b"BGR3" => "bgr24",
            b"GREY" => "gray",
            b"H264" => "h264",
            _ => return,
        };
        let mut formats = Vec::new();
        let step = if self.step.num == 0 {
            0.
        } else {
            1. / self.step.fps()
        };
        push_range(
            &mut formats,
            self.width,
            self.height,
            self.longest.fps(),
            self.shortest.fps(),
            step,
        );
        for format in formats {
            // Recover an advertised endpoint's exact fraction (e.g. 30000/1001)
            // even though the picker and recording state use a nominal fps label.
            let interval = [self.shortest, self.longest]
                .into_iter()
                .filter(|t| nominal_rate(t.fps()) == Some(format.fps))
                .min_by(|a, b| {
                    let distance = |i: Interval| (i.fps() - f64::from(format.fps)).abs();
                    distance(*a).total_cmp(&distance(*b))
                })
                .unwrap_or(Interval {
                    num: 1,
                    den: format.fps,
                });
            modes.push(InputMode {
                format,
                codec,
                interval,
            });
        }
    }
}

#[cfg(target_os = "linux")]
fn native_modes(file: &std::fs::File, width: u32, height: u32) -> Vec<InputMode> {
    use std::{ffi::c_void, os::fd::AsRawFd};
    extern "C" {
        fn link_v4l2_formats(
            fd: i32,
            width: u32,
            height: u32,
            ctx: *mut c_void,
            callback: extern "C" fn(*mut c_void, *const NativeRange),
        );
    }
    extern "C" fn found(ctx: *mut c_void, range: *const NativeRange) {
        // This synchronous C routine owns range and borrows the Vec for this call.
        unsafe { (*range).append(&mut *ctx.cast::<Vec<InputMode>>()) }
    }
    let mut modes: Vec<InputMode> = Vec::new();
    unsafe {
        link_v4l2_formats(
            file.as_raw_fd(),
            width,
            height,
            (&mut modes as *mut Vec<InputMode>).cast(),
            found,
        )
    };
    modes
}

#[cfg(target_os = "linux")]
pub(super) fn formats(file: &std::fs::File) -> Vec<CaptureFormat> {
    native_modes(file, 0, 0)
        .into_iter()
        .map(|m| m.format)
        .collect()
}

#[cfg(target_os = "linux")]
pub(super) fn input_options(file: &std::fs::File, mode: Format) -> Vec<(String, String)> {
    let modes = native_modes(file, mode.width as u32, mode.height as u32);
    options(&modes, mode)
}

fn options(modes: &[InputMode], mode: Format) -> Vec<(String, String)> {
    let requested = CaptureFormat::new(mode.width as u32, mode.height as u32, mode.fps);
    let mut matches: Vec<_> = modes.iter().filter(|m| m.format == requested).collect();
    matches.sort_by(|a, b| {
        let rank = |input: &InputMode| match input.codec {
            "mjpeg" => 0,
            "h264" => 2,
            _ => 1,
        };
        let distance = |input: &InputMode| (input.interval.fps() - f64::from(mode.fps)).abs();
        rank(a)
            .cmp(&rank(b))
            .then_with(|| distance(a).total_cmp(&distance(b)))
    });
    let mut result = Vec::new();
    for input in matches {
        let pair = (input.codec.to_owned(), input.interval.ffmpeg_rate());
        if !result.contains(&pair) {
            result.push(pair);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advertised_v4l2_modes_supply_exact_ffmpeg_input_options() {
        let mut modes = Vec::new();
        let range = NativeRange {
            pixel: u32::from_le_bytes(*b"MJPG"),
            width: 1920,
            height: 1080,
            shortest: Interval { num: 1, den: 30 },
            longest: Interval { num: 1, den: 30 },
            step: Interval { num: 0, den: 0 },
        };
        range.append(&mut modes);
        let discrete = |pixel: [u8; 4], num, den| NativeRange {
            pixel: u32::from_le_bytes(pixel),
            shortest: Interval { num, den },
            longest: Interval { num, den },
            ..range
        };
        discrete(*b"YUYV", 1001, 60000).append(&mut modes);
        discrete(*b"YUYV", 1001, 30000).append(&mut modes);
        discrete(*b"WXYZ", 1, 50).append(&mut modes);
        let selected = |fps| Format {
            width: 1920,
            height: 1080,
            fps,
        };
        assert_eq!(
            options(&modes, selected(60)),
            [("yuyv422".into(), "60000/1001".into())]
        );
        assert_eq!(
            options(&modes, selected(30)),
            [
                ("mjpeg".into(), "30".into()),
                ("yuyv422".into(), "30000/1001".into())
            ]
        );
        assert!(options(&modes, selected(50)).is_empty());

        // The driver can report ranges with or without a step in frame duration.
        for (step, supports_24_fps) in [(0, true), (1, false)] {
            let mut modes = Vec::new();
            NativeRange {
                shortest: Interval { num: 1, den: 60 },
                longest: Interval { num: 1, den: 20 },
                step: Interval { num: step, den: 60 },
                ..range
            }
            .append(&mut modes);
            assert!(!options(&modes, selected(30)).is_empty());
            assert_eq!(!options(&modes, selected(24)).is_empty(), supports_24_fps);
        }
    }
}
