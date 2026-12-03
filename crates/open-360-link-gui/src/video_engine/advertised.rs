#[cfg(any(test, target_os = "linux", target_os = "macos"))]
use crate::formats::CaptureFormat;
#[cfg(target_os = "macos")]
use std::ffi::c_void;

#[cfg(target_os = "macos")]
pub(super) type RangeCallback = extern "C" fn(*mut c_void, u32, u32, f64, f64, f64);

#[cfg(target_os = "macos")]
pub(super) fn collect(query: impl FnOnce(*mut c_void, RangeCallback)) -> Vec<CaptureFormat> {
    extern "C" fn found(ctx: *mut c_void, w: u32, h: u32, low: f64, high: f64, step: f64) {
        // AVFoundation invokes this callback synchronously and never retains the pointer.
        let formats = unsafe { &mut *ctx.cast::<Vec<CaptureFormat>>() };
        push_range(formats, w, h, low, high, step);
    }
    let mut formats = Vec::new();
    query((&mut formats as *mut Vec<CaptureFormat>).cast(), found);
    formats
}

/// Integer labels cover standard fractional video rates such as 30000/1001.
/// A distinct fractional-only rate such as 7.5 has no corresponding UI value.
pub(super) fn nominal_rate(rate: f64) -> Option<u32> {
    let fps = rate.round();
    ((1.0..=120.0).contains(&fps) && (fps - rate).abs() <= fps * 0.0011).then_some(fps as u32)
}

/// A discrete rate has equal endpoints. A continuous range offers its endpoints
/// and conventional camera rates inside it, using nominal integer fps labels.
#[cfg(any(test, target_os = "linux", target_os = "macos"))]
pub(super) fn push_range(
    formats: &mut Vec<CaptureFormat>,
    width: u32,
    height: u32,
    low: f64,
    high: f64,
    interval_step: f64,
) {
    if !(1..=8192).contains(&width)
        || !(1..=8192).contains(&height)
        || !low.is_finite()
        || !high.is_finite()
        || low <= 0.0
        || high < low
        || !interval_step.is_finite()
        || interval_step < 0.
    {
        return;
    }
    let mut add = |rate: f64| {
        if let Some(fps) = nominal_rate(rate) {
            formats.push(CaptureFormat { width, height, fps });
        }
    };
    add(low);
    if high > low {
        for fps in [15., 24., 25., 30., 48., 50., 60., 90., 100., 120.] {
            if low < fps && fps < high {
                // Stepwise V4L2 modes increment frame *duration*, not fps.
                if interval_step > 0. {
                    let intervals = (1. / fps - 1. / high) / interval_step;
                    if (intervals - intervals.round()).abs() > 0.000001 {
                        continue;
                    }
                }
                add(fps);
            }
        }
        add(high);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_discrete_rates_from_continuous_ranges() {
        let mut formats = Vec::<CaptureFormat>::new();
        push_range(&mut formats, 3840, 2160, 24., 24., 0.);
        push_range(
            &mut formats,
            3840,
            2160,
            30_000. / 1_001.,
            30_000. / 1_001.,
            0.,
        );
        push_range(&mut formats, 1080, 1920, 24., 60., 0.);
        push_range(&mut formats, 1080, 1920, 7.5, 7.5, 0.);
        push_range(&mut formats, 1280, 720, 20., 60., 1. / 60.);
        let rates = |w| {
            formats
                .iter()
                .filter(|f| f.width == w)
                .map(|f| f.fps)
                .collect::<Vec<_>>()
        };
        assert_eq!(rates(1280), [20, 30, 60]);
        assert_eq!(rates(3840), [24, 30]);
        assert_eq!(rates(1080), [24, 25, 30, 48, 50, 60]);
    }
}
