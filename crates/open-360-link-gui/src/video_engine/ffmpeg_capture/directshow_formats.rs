use super::{
    directshow_rate::{rate_argument, TICKS_PER_SECOND},
    CaptureDevice, Format,
};
use crate::{formats::CaptureFormat, video_engine::advertised::nominal_rate};
use std::{
    mem::{size_of, ManuallyDrop},
    ptr::{null_mut, NonNull},
};
use windows::{
    core::{Interface, Result, HSTRING},
    Win32::{
        Foundation::SIZE,
        Media::{
            DirectShow::{
                IAMStreamConfig, IAMVideoControl, IBaseFilter, ICaptureGraphBuilder2,
                PINDIR_OUTPUT, VIDEO_STREAM_CONFIG_CAPS,
            },
            MediaFoundation::{
                CLSID_CaptureGraphBuilder2, FORMAT_VideoInfo, FORMAT_VideoInfo2, MEDIATYPE_Video,
                AM_MEDIA_TYPE, PIN_CATEGORY_CAPTURE, VIDEOINFOHEADER, VIDEOINFOHEADER2,
            },
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CreateBindCtx,
            MkParseDisplayName, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
        },
    },
};

/// GetStreamCaps allocates the media type, its format block, and optionally an IUnknown.
struct MediaType(NonNull<AM_MEDIA_TYPE>);

impl Drop for MediaType {
    fn drop(&mut self) {
        unsafe {
            let media = self.0.as_mut();
            CoTaskMemFree(Some(media.pbFormat.cast()));
            ManuallyDrop::drop(&mut media.pUnk);
            CoTaskMemFree(Some(self.0.as_ptr().cast()));
        }
    }
}

impl MediaType {
    fn geometry(&self) -> Option<(SIZE, i64)> {
        let media = unsafe { self.0.as_ref() };
        if media.majortype != MEDIATYPE_Video || media.pbFormat.is_null() {
            return None;
        }
        let len = media.cbFormat as usize;
        let (bitmap, interval) = if media.formattype == FORMAT_VideoInfo
            && len >= size_of::<VIDEOINFOHEADER>()
        {
            let info = unsafe { media.pbFormat.cast::<VIDEOINFOHEADER>().read_unaligned() };
            (info.bmiHeader, info.AvgTimePerFrame)
        } else if media.formattype == FORMAT_VideoInfo2 && len >= size_of::<VIDEOINFOHEADER2>() {
            let info = unsafe { media.pbFormat.cast::<VIDEOINFOHEADER2>().read_unaligned() };
            (info.bmiHeader, info.AvgTimePerFrame)
        } else {
            return None;
        };
        // DirectShow input in FFmpeg identifies video from the bitmap header,
        // not the GUID alone. Only advertise Link/UVC media types it decodes.
        let decodable = match bitmap.biCompression {
            0 | 3 => matches!(bitmap.biBitCount, 1 | 4 | 8 | 16 | 24 | 32), // BI_RGB, BI_BITFIELDS
            tag => matches!(
                &tag.to_le_bytes(),
                b"MJPG"
                    | b"JPEG"
                    | b"YUY2"
                    | b"YUYV"
                    | b"UYVY"
                    | b"YVYU"
                    | b"HDYC"
                    | b"NV12"
                    | b"NV21"
                    | b"I420"
                    | b"IYUV"
                    | b"YV12"
                    | b"P010"
                    | b"P016"
                    | b"H264"
                    | b"HEVC"
            ),
        };
        if !decodable {
            return None;
        }
        let size = SIZE {
            cx: bitmap.biWidth,
            cy: bitmap.biHeight.checked_abs()?,
        };
        (size.cx > 0 && size.cy > 0).then_some((size, interval))
    }
}

struct NativeMode {
    format: CaptureFormat,
    interval: i64,
}

pub(super) fn formats(device: &CaptureDevice) -> Vec<CaptureFormat> {
    native_modes(device).into_iter().map(|m| m.format).collect()
}

pub(super) fn input_rates(device: &CaptureDevice, mode: Format) -> Vec<String> {
    let requested = CaptureFormat::new(mode.width as u32, mode.height as u32, mode.fps);
    let mut intervals: Vec<_> = native_modes(device)
        .into_iter()
        .filter(|m| m.format == requested)
        .map(|m| m.interval)
        .collect();
    let preferred = TICKS_PER_SECOND / i64::from(mode.fps.max(1));
    intervals.sort_unstable_by_key(|&period| (period.abs_diff(preferred), period));
    intervals.dedup();
    intervals
        .into_iter()
        .filter_map(|period| rate_argument(period, mode.fps))
        .collect()
}

fn native_modes(device: &CaptureDevice) -> Vec<NativeMode> {
    // FFmpeg escapes colons in its alternative PnP name. Bind that physical USB
    // moniker directly, even when two attached Links share a friendly name.
    let Some(path) = device.input.strip_prefix("@device_pnp_") else {
        return Vec::new();
    };
    let name = HSTRING::from(format!("@device:pnp:{path}"));
    unsafe {
        // This runs on the short-lived discovery worker. Release all interfaces
        // inside query before uninitializing its COM apartment.
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return Vec::new();
        }
        let result = query(&name).unwrap_or_default();
        CoUninitialize();
        result
    }
}

unsafe fn query(name: &HSTRING) -> Result<Vec<NativeMode>> {
    let context = CreateBindCtx(0)?;
    let mut moniker = None;
    let mut consumed = 0;
    MkParseDisplayName(&context, name, &mut consumed, &mut moniker)?;
    if consumed as usize != name.len() {
        return Ok(Vec::new());
    }
    let Some(moniker) = moniker else {
        return Ok(Vec::new());
    };
    let filter: IBaseFilter = moniker.BindToObject(&context, None)?;
    let builder: ICaptureGraphBuilder2 =
        CoCreateInstance(&CLSID_CaptureGraphBuilder2, None, CLSCTX_INPROC_SERVER)?;
    // Find the capture output pin without connecting any filters or running a graph.
    let pin = builder.FindPin(
        &filter,
        PINDIR_OUTPUT,
        Some(&PIN_CATEGORY_CAPTURE),
        Some(&MEDIATYPE_Video),
        false,
        0,
    )?;
    let config: IAMStreamConfig = pin.cast()?;
    let control = filter
        .cast::<IAMVideoControl>()
        .or_else(|_| pin.cast())
        .ok();
    let (mut count, mut cap_size) = (0, 0);
    config.GetNumberOfCapabilities(&mut count, &mut cap_size)?;
    let mut formats = Vec::new();
    if cap_size != size_of::<VIDEO_STREAM_CONFIG_CAPS>() as i32 {
        return Ok(formats);
    }
    for i in 0..count {
        let mut caps = VIDEO_STREAM_CONFIG_CAPS::default();
        let mut media = null_mut();
        if config
            .GetStreamCaps(
                i,
                &mut media,
                (&mut caps as *mut VIDEO_STREAM_CONFIG_CAPS).cast(),
            )
            .is_err()
        {
            continue;
        }
        let Some(media) = NonNull::new(media).map(MediaType) else {
            continue;
        };
        let Some((size, nominal)) = media.geometry() else {
            continue;
        };
        let mut add_interval = |duration| {
            let rate = TICKS_PER_SECOND as f64 / duration as f64;
            if let Some(fps) = nominal_rate(rate) {
                formats.push(NativeMode {
                    format: CaptureFormat::new(size.cx as u32, size.cy as u32, fps),
                    interval: duration,
                });
            }
        };
        add_interval(nominal);
        if let Some(control) = &control {
            let (mut length, mut list) = (0, null_mut());
            if control
                .GetFrameRateList(&pin, i, size, &mut length, &mut list)
                .is_ok()
                && !list.is_null()
            {
                if length > 0 {
                    for &interval in std::slice::from_raw_parts(list, length as usize) {
                        add_interval(interval);
                    }
                }
                CoTaskMemFree(Some(list.cast()));
            }
        }
        // Some drivers expose only stream caps. The interval extremes apply to
        // this exact size for a fixed-size capability, but don't imply all rates between them.
        if caps.MinOutputSize == size && caps.MaxOutputSize == size {
            add_interval(caps.MinFrameInterval);
            add_interval(caps.MaxFrameInterval);
        }
    }
    Ok(formats)
}
