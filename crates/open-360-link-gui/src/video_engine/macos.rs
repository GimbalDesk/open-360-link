use super::{
    advertised::{collect, RangeCallback},
    CaptureDevice, CaptureFailure, Format, FormatLock, Stream,
};
use crate::formats::CaptureFormat;
use std::ffi::{c_char, c_void, CStr, CString};

extern "C" {
    fn link_av_list(
        ctx: *mut c_void,
        found: extern "C" fn(*mut c_void, *const c_char, u16, u16, u8),
    );
    fn link_av_formats(uid: *const c_char, ctx: *mut c_void, found: RangeCallback);
    fn link_av_capture(
        uid: *const c_char,
        width: i32,
        height: i32,
        fps: i32,
        recording_width: i32,
        recording_height: i32,
        recording_fps: i32,
        ctx: *mut c_void,
        stop: extern "C" fn(*mut c_void) -> bool,
        frame: extern "C" fn(*mut c_void, *const u8, usize, usize, usize, u32),
        requested: extern "C" fn(*mut c_void, bool) -> bool,
        report: extern "C" fn(*mut c_void, bool),
        error: *mut c_char,
        capacity: usize,
    ) -> bool;
}

pub(super) fn devices() -> Vec<CaptureDevice> {
    extern "C" fn found(ctx: *mut c_void, uid: *const c_char, vid: u16, pid: u16, address: u8) {
        // Called synchronously by link_av_list with our list and a live UTF-8 string.
        let devices = unsafe { &mut *ctx.cast::<Vec<CaptureDevice>>() };
        let input = unsafe { CStr::from_ptr(uid) }
            .to_string_lossy()
            .into_owned();
        devices.push(CaptureDevice {
            input,
            vid,
            pid,
            address: Some((0, address)),
        });
    }
    let mut list = Vec::new();
    unsafe { link_av_list((&mut list as *mut Vec<CaptureDevice>).cast(), found) };
    list
}

pub(super) fn formats(device: &CaptureDevice) -> Vec<CaptureFormat> {
    let Ok(uid) = CString::new(device.input.as_str()) else {
        return Vec::new();
    };
    collect(|ctx, found| unsafe { link_av_formats(uid.as_ptr(), ctx, found) })
}

pub(super) fn run(
    device: &CaptureDevice,
    mode: Format,
    stream: &Stream,
) -> Result<(), CaptureFailure> {
    extern "C" fn stop(ctx: *mut c_void) -> bool {
        unsafe { &*ctx.cast::<Stream>() }.stopped()
    }
    extern "C" fn requested(ctx: *mut c_void, changing_format: bool) -> bool {
        let stream = unsafe { &*ctx.cast::<Stream>() };
        let state = stream.state.lock().unwrap();
        !stream.stopped()
            && state.format_lock != FormatLock::Off
            && (!changing_format || state.recording.is_none())
    }
    extern "C" fn report(ctx: *mut c_void, held: bool) {
        unsafe { &*ctx.cast::<Stream>() }.report_format_lock(held);
    }
    extern "C" fn frame(
        ctx: *mut c_void,
        ptr: *const u8,
        w: usize,
        h: usize,
        stride: usize,
        fps: u32,
    ) {
        let stream = unsafe { &*ctx.cast::<Stream>() };
        if stream.stopped()
            || ptr.is_null()
            || w == 0
            || h == 0
            || w > 8192
            || h > 8192
            || stride < w * 4
        {
            return;
        }
        // AVFoundation keeps the BGRA pixel buffer locked for the whole callback.
        let rows = unsafe { std::slice::from_raw_parts(ptr, stride * h) };
        let mut pixels = Vec::with_capacity(w * h * 4);
        for row in rows.chunks_exact(stride) {
            pixels.extend_from_slice(&row[..w * 4]);
        }
        stream.publish(
            Format {
                width: w,
                height: h,
                fps,
            },
            super::Pixels::Bgra(pixels),
        );
    }
    let uid =
        CString::new(device.input.as_str()).map_err(|e| CaptureFailure::Fatal(e.to_string()))?;
    let recording = stream
        .state
        .lock()
        .unwrap()
        .recording
        .as_ref()
        .map(|(mode, _)| *mode);
    let mut error = [0i8; 512];
    // The delegate queue drains before link_av_capture returns. All callbacks
    // borrow the Stream for at most the duration of this call.
    let interrupted = unsafe {
        link_av_capture(
            uid.as_ptr(),
            mode.width as i32,
            mode.height as i32,
            mode.fps as i32,
            recording.map_or(0, |f| f.width as i32),
            recording.map_or(0, |f| f.height as i32),
            recording.map_or(0, |f| f.fps as i32),
            (stream as *const Stream).cast_mut().cast(),
            stop,
            frame,
            requested,
            report,
            error.as_mut_ptr(),
            error.len(),
        )
    };
    let error = unsafe { CStr::from_ptr(error.as_ptr()) };
    if error.to_bytes().is_empty() {
        Ok(())
    } else {
        let message = error.to_string_lossy().into_owned();
        Err(if interrupted {
            CaptureFailure::Interrupted(message)
        } else {
            CaptureFailure::Fatal(message)
        })
    }
}
