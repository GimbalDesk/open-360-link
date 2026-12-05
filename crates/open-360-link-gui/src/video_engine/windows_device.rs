use std::{ffi::OsString, mem::size_of, os::windows::ffi::OsStringExt};
use windows::{
    core::HSTRING,
    Win32::Devices::{
        DeviceAndDriverInstallation::{
            CM_Get_Device_IDW, CM_Get_Device_Interface_PropertyW, CM_Get_Parent,
            CM_Locate_DevNodeW, CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS, MAX_DEVICE_ID_LEN,
        },
        Properties::{DEVPKEY_Device_InstanceId, DEVPROPTYPE, DEVPROP_TYPE_STRING},
    },
};

pub(super) fn locate_node(instance: &HSTRING) -> Option<u32> {
    let mut node = 0;
    let status = unsafe { CM_Locate_DevNodeW(&mut node, instance, CM_LOCATE_DEVNODE_NORMAL) };
    (status == CR_SUCCESS).then_some(node)
}

pub(super) fn interface_node(path: &str) -> Option<u32> {
    let mut kind = DEVPROPTYPE(0);
    let mut instance = [0u16; MAX_DEVICE_ID_LEN as usize];
    let mut size = size_of::<[u16; MAX_DEVICE_ID_LEN as usize]>() as u32;
    let status = unsafe {
        CM_Get_Device_Interface_PropertyW(
            &HSTRING::from(path),
            &DEVPKEY_Device_InstanceId,
            &mut kind,
            Some(instance.as_mut_ptr().cast()),
            &mut size,
            0,
        )
    };
    if status == CR_SUCCESS && kind == DEVPROP_TYPE_STRING {
        let length = instance.iter().position(|&unit| unit == 0)?;
        return locate_node(&HSTRING::from_wide(&instance[..length]));
    }

    // A DirectShow KS path can include a pin reference suffix. Its first
    // three components still identify the exact PnP instance.
    let mut parts = path.strip_prefix(r"\\?\")?.split('#');
    let (bus, hardware, instance) = (parts.next()?, parts.next()?, parts.next()?);
    if !bus.eq_ignore_ascii_case("usb") || instance.is_empty() || parts.next().is_none() {
        return None;
    }
    locate_node(&HSTRING::from(format!(r"{bus}\{hardware}\{instance}")))
}

pub(super) fn camera_address(moniker: &str, cameras: &[(OsString, (u8, u8))]) -> Option<(u8, u8)> {
    let mut node = interface_node(moniker.strip_prefix("@device_pnp_")?)?;
    let mut instance = [0u16; MAX_DEVICE_ID_LEN as usize];
    loop {
        if unsafe { CM_Get_Device_IDW(node, &mut instance, 0) } != CR_SUCCESS {
            return None;
        }
        let length = instance.iter().position(|&unit| unit == 0)?;
        let id = OsString::from_wide(&instance[..length]);
        if let Some((_, address)) = cameras
            .iter()
            .find(|(camera, _)| camera.eq_ignore_ascii_case(&id))
        {
            return Some(*address);
        }

        // A composite USB camera exposes a child video interface devnode.
        // nusb enumerates the physical parent device.
        let mut parent = 0;
        if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
            return None;
        }
        node = parent;
    }
}
