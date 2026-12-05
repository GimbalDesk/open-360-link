use super::{Audio, MicrophoneDevice, MicrophoneOutput, MicrophoneSource, State, SAMPLE_RATE};
use std::{
    mem::size_of,
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{Result, GUID, HSTRING, PWSTR},
    Devices::Enumeration::{DeviceAccessInformation, DeviceAccessStatus, DeviceClass},
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                CM_Get_DevNode_PropertyW, CM_Get_Device_Interface_PropertyW, CM_Locate_DevNodeW,
                CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
            },
            FunctionDiscovery::{PKEY_Device_ContainerId, PKEY_Device_FriendlyName},
            Properties::{
                DEVPKEY_Device_ContainerId, DEVPKEY_Device_InstanceId, DEVPROPTYPE,
                DEVPROP_TYPE_GUID, DEVPROP_TYPE_STRING,
            },
        },
        Foundation::{E_ACCESSDENIED, PROPERTYKEY},
        Media::Audio::{
            eCapture, eMultimedia, IAudioCaptureClient, IAudioClient, IDeviceTopology, IMMDevice,
            IMMDeviceCollection, IMMDeviceEnumerator, MMDeviceEnumerator,
            AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR,
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, DEVICE_STATE_ACTIVE, WAVEFORMATEX,
            WAVE_FORMAT_PCM,
        },
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
                StructuredStorage::{
                    PropVariantClear, PropVariantToGUID, PropVariantToStringAlloc, PROPVARIANT,
                },
                CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, STGM_READ,
            },
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
        },
    },
};

const PRIVACY_MESSAGE: &str = "Allow desktop apps to access the microphone in Windows Settings → Privacy & security → Microphone.";

struct Apartment;

impl Apartment {
    fn new() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER) }
}

fn capture_endpoints(enumerator: &IMMDeviceEnumerator) -> Result<IMMDeviceCollection> {
    unsafe { enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) }
}

fn take_string(ptr: PWSTR) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // Audio and property APIs allocate these UTF-16 strings with CoTaskMemAlloc.
    unsafe {
        let value = ptr.to_string().ok();
        CoTaskMemFree(Some(ptr.0.cast()));
        value
    }
}

fn property<T>(
    device: &IMMDevice,
    key: &PROPERTYKEY,
    read: impl FnOnce(&PROPVARIANT) -> Option<T>,
) -> Option<T> {
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let mut value = store.GetValue(key).ok()?;
        let result = read(&value);
        let _ = PropVariantClear(&mut value);
        result
    }
}

fn endpoint_info(device: &IMMDevice) -> Option<MicrophoneDevice> {
    let uid = take_string(unsafe { device.GetId().ok()? })?;
    let name = property(device, &PKEY_Device_FriendlyName, |value| {
        take_string(unsafe { PropVariantToStringAlloc(value).ok()? })
    })
    .filter(|name| !name.trim().is_empty())
    .unwrap_or_else(|| "Microphone".into());
    Some(MicrophoneDevice { uid, name })
}

fn device_container(instance: &HSTRING) -> Option<GUID> {
    let mut node = 0;
    let mut kind = DEVPROPTYPE(0);
    let mut guid = GUID::zeroed();
    let mut size = size_of::<GUID>() as u32;
    unsafe {
        if CM_Locate_DevNodeW(&mut node, instance, CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS
            || CM_Get_DevNode_PropertyW(
                node,
                &DEVPKEY_Device_ContainerId,
                &mut kind,
                Some((&mut guid as *mut GUID).cast()),
                &mut size,
                0,
            ) != CR_SUCCESS
        {
            return None;
        }
    }
    (kind == DEVPROP_TYPE_GUID && size == size_of::<GUID>() as u32).then_some(guid)
}

fn interface_container(path: &str) -> Option<GUID> {
    let mut kind = DEVPROPTYPE(0);
    let mut instance = [0u16; 200];
    let mut size = size_of::<[u16; 200]>() as u32;
    let result = unsafe {
        CM_Get_Device_Interface_PropertyW(
            &HSTRING::from(path),
            &DEVPKEY_Device_InstanceId,
            &mut kind,
            Some(instance.as_mut_ptr().cast()),
            &mut size,
            0,
        )
    };
    let id = if result == CR_SUCCESS && kind == DEVPROP_TYPE_STRING {
        let length = instance.iter().position(|&unit| unit == 0)?;
        HSTRING::from_wide(&instance[..length])
    } else {
        // A DirectShow KS path can include a pin reference suffix. Its first
        // three components still identify the exact PnP instance.
        let mut parts = path.strip_prefix(r"\\?\")?.split('#');
        let (bus, hardware, instance) = (parts.next()?, parts.next()?, parts.next()?);
        if !bus.eq_ignore_ascii_case("usb") || instance.is_empty() || parts.next().is_none() {
            return None;
        }
        HSTRING::from(format!("{bus}\\{hardware}\\{instance}"))
    };
    device_container(&id)
}

fn camera_container(camera_uid: &str) -> Option<GUID> {
    let guid = interface_container(camera_uid.strip_prefix("@device_pnp_")?)?;
    // The computer container is shared by unrelated host devices.
    (guid != GUID::zeroed() && guid != GUID::from_u128(0x00000000_0000_0000_ffff_ffffffffffff))
        .then_some(guid)
}

fn endpoint_matches_camera(device: &IMMDevice, uid: &str, camera: GUID) -> bool {
    if property(device, &PKEY_Device_ContainerId, |value| unsafe {
        PropVariantToGUID(value).ok()
    }) == Some(camera)
        || device_container(&HSTRING::from(format!("SWD\\MMDEVAPI\\{uid}"))) == Some(camera)
    {
        return true;
    }
    // Some endpoint drivers expose the hardware container only on the adapter
    // connected to the software endpoint's first topology connector.
    let adapter = unsafe {
        device
            .Activate::<IDeviceTopology>(CLSCTX_ALL, None)
            .and_then(|topology| topology.GetConnector(0))
            .and_then(|connector| connector.GetDeviceIdConnectedTo())
    }
    .ok()
    .and_then(take_string);
    adapter.as_deref().and_then(interface_container) == Some(camera)
}

fn windows_error(error: windows::core::Error) -> String {
    if error.code() == E_ACCESSDENIED {
        PRIVACY_MESSAGE.into()
    } else {
        format!("Windows could not access the microphone: {error}")
    }
}

pub(in crate::video_engine) fn microphone_permission(
    _request: bool,
) -> std::result::Result<(), String> {
    // WinRT privacy status is optional for classic desktop applications. WASAPI
    // also reports access denied when the audio stream is opened.
    let status = unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).map(|()| {
            let status = DeviceAccessInformation::CreateFromDeviceClass(DeviceClass::AudioCapture)
                .and_then(|access| access.CurrentStatus());
            RoUninitialize();
            status
        })
    };
    if matches!(
        status,
        Ok(Ok(
            DeviceAccessStatus::DeniedByUser | DeviceAccessStatus::DeniedBySystem
        ))
    ) {
        return Err(PRIVACY_MESSAGE.into());
    }
    Ok(())
}

pub(in crate::video_engine) fn microphone_devices() -> Vec<MicrophoneDevice> {
    fn list() -> Result<Vec<MicrophoneDevice>> {
        let _apartment = Apartment::new()?;
        let devices = capture_endpoints(&enumerator()?)?;
        let mut result = Vec::new();
        for index in 0..unsafe { devices.GetCount()? } {
            if let Some(device) = unsafe { devices.Item(index) }
                .ok()
                .as_ref()
                .and_then(endpoint_info)
            {
                result.push(device);
            }
        }
        result.sort_by(|first, second| (&first.name, &first.uid).cmp(&(&second.name, &second.uid)));
        Ok(result)
    }
    list().unwrap_or_default()
}

pub(in crate::video_engine) fn resolve_microphone(
    source: &MicrophoneSource,
    camera_uid: Option<&str>,
) -> std::result::Result<MicrophoneDevice, String> {
    let camera = if *source == MicrophoneSource::Camera {
        Some(camera_uid.and_then(camera_container).ok_or(
            "Could not identify the camera's microphone. Choose another input in App settings.",
        )?)
    } else {
        None
    };
    let _apartment = Apartment::new().map_err(windows_error)?;
    let enumerator = enumerator().map_err(windows_error)?;
    if *source == MicrophoneSource::SystemDefault {
        return unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eMultimedia) }
            .ok()
            .as_ref()
            .and_then(endpoint_info)
            .ok_or_else(|| {
                "No Windows default microphone is available. Check Windows Sound settings.".into()
            });
    }

    let devices = capture_endpoints(&enumerator).map_err(windows_error)?;
    let mut selected = None;
    for index in 0..unsafe { devices.GetCount().map_err(windows_error)? } {
        let Ok(device) = (unsafe { devices.Item(index) }) else {
            continue;
        };
        let Some(info) = endpoint_info(&device) else {
            continue;
        };
        match source {
            MicrophoneSource::Manual(uid) if info.uid == *uid => return Ok(info),
            MicrophoneSource::Camera
                if camera.is_some_and(|id| endpoint_matches_camera(&device, &info.uid, id)) =>
            {
                if selected.is_some() {
                    return Err(
                        "Multiple microphones match this camera. Select one manually.".into(),
                    );
                }
                selected = Some(info);
            }
            _ => {}
        }
    }
    selected.ok_or_else(|| match source {
        MicrophoneSource::Camera => {
            "This camera has no available microphone. Choose another input in App settings.".into()
        }
        _ => {
            "The selected microphone is disconnected. Choose another input in App settings.".into()
        }
    })
}

fn record(
    state: &State,
    device: &MicrophoneDevice,
    audio: &mut Audio,
) -> std::result::Result<(), String> {
    let _apartment = Apartment::new().map_err(windows_error)?;
    let enumerator = enumerator().map_err(windows_error)?;
    let endpoint = unsafe { enumerator.GetDevice(&HSTRING::from(device.uid.as_str())) }
        .map_err(windows_error)?;
    let client: IAudioClient =
        unsafe { endpoint.Activate(CLSCTX_ALL, None) }.map_err(windows_error)?;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: SAMPLE_RATE,
        nAvgBytesPerSec: SAMPLE_RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    // The shared audio engine converts the hardware's native rate and channels.
    unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            0,
            0,
            &format,
            None,
        )
    }
    .map_err(windows_error)?;
    let capture: IAudioCaptureClient = unsafe { client.GetService() }.map_err(windows_error)?;
    let max_frames = unsafe { client.GetBufferSize() }.map_err(windows_error)?;
    if state.stopped.load(Ordering::Acquire) {
        return Ok(());
    }
    unsafe { client.Start() }.map_err(windows_error)?;
    let result = read_packets(state, audio, &capture, max_frames);
    let _ = unsafe { client.Stop() };
    result
}

fn packet_time(qpc: u64, frequency: i64, valid: bool, frames: u32) -> (i64, Instant) {
    let now = Instant::now();
    let fallback_age =
        Duration::from_nanos(u64::from(frames) * 1_000_000_000 / u64::from(SAMPLE_RATE));
    let mut counter = 0;
    if valid && frequency > 0 && unsafe { QueryPerformanceCounter(&mut counter) }.is_ok() {
        // WASAPI supplies the first frame's QPC position in 100 ns units.
        if let Some(stamp) = qpc
            .checked_mul(100)
            .and_then(|nanos| i64::try_from(nanos).ok())
        {
            let now_ns = i128::from(counter) * 1_000_000_000 / i128::from(frequency);
            if let Ok(age_ns) = u64::try_from(now_ns - i128::from(stamp)) {
                let age = Duration::from_nanos(age_ns);
                if age <= Duration::from_secs(2) {
                    return (stamp, now.checked_sub(age).unwrap_or(now));
                }
            }
        }
    }
    (i64::MIN, now.checked_sub(fallback_age).unwrap_or(now))
}

fn read_packets(
    state: &State,
    audio: &mut Audio,
    capture: &IAudioCaptureClient,
    max_frames: u32,
) -> std::result::Result<(), String> {
    let mut last_packet = Instant::now();
    let mut frequency = 0;
    let _ = unsafe { QueryPerformanceFrequency(&mut frequency) };
    let mut silence = Vec::new();
    while !state.stopped.load(Ordering::Acquire) {
        if last_packet.elapsed() >= Duration::from_secs(2) {
            return Err("The microphone stopped sending audio.".into());
        }
        if unsafe { capture.GetNextPacketSize() }.map_err(windows_error)? == 0 {
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        let (mut data, mut frames, mut flags, mut qpc) = (std::ptr::null_mut(), 0, 0, 0);
        unsafe { capture.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut qpc)) }
            .map_err(windows_error)?;
        if frames == 0 {
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
        if frames > max_frames || (!silent && data.is_null()) {
            let _ = unsafe { capture.ReleaseBuffer(frames) };
            return Err("The microphone returned an invalid audio packet.".into());
        }
        let bytes = frames as usize * 2;
        let pcm = if silent {
            silence.resize(bytes, 0);
            &silence[..bytes]
        } else {
            // WASAPI owns this packet until ReleaseBuffer.
            unsafe { std::slice::from_raw_parts(data, bytes) }
        };
        let (timestamp, start) = packet_time(
            qpc,
            frequency,
            flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 == 0,
            frames,
        );
        let written = state.write_audio(audio, pcm, timestamp, start);
        unsafe { capture.ReleaseBuffer(frames) }.map_err(windows_error)?;
        written.map_err(|error| format!("Could not save microphone audio: {error}"))?;
        last_packet = Instant::now();
    }
    Ok(())
}

pub(in crate::video_engine) fn capture(
    state: &State,
    device: &MicrophoneDevice,
) -> MicrophoneOutput {
    let mut audio = match Audio::new() {
        Ok(audio) => audio,
        Err(error) => {
            return MicrophoneOutput {
                warning: Some(format!("Could not prepare microphone audio: {error}")),
                ..Default::default()
            }
        }
    };
    let warning = record(state, device, &mut audio).err();
    audio.finish(warning)
}
