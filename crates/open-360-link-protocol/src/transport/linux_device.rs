use std::fs;
use std::path::{Path, PathBuf};

/// Identity captured when the user selected a USB device, before looking up its video nodes.
pub(super) struct LinuxUsbDevice {
    port: PathBuf,
    vendor_id: u16,
    product_id: u16,
    bus: u8,
    address: u8,
    serial: Option<String>,
}

#[cfg(target_os = "linux")]
impl From<&nusb::DeviceInfo> for LinuxUsbDevice {
    fn from(device: &nusb::DeviceInfo) -> Self {
        Self {
            port: device.sysfs_path().to_owned(),
            vendor_id: device.vendor_id(),
            product_id: device.product_id(),
            bus: device.bus_number(),
            address: device.device_address(),
            serial: device
                .serial_number()
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        }
    }
}

impl LinuxUsbDevice {
    /// Returns the node's USB parent only if it still represents the selected camera.
    pub(super) fn usb_parent(&self, video_node: &Path) -> Option<PathBuf> {
        let interface = video_node.join("device").canonicalize().ok()?;
        let port = interface.parent()?;
        if port != self.port.canonicalize().ok()? {
            return None;
        }
        let attr = |name| fs::read_to_string(port.join(name)).ok();
        if u16::from_str_radix(attr("idVendor")?.trim(), 16).ok()? != self.vendor_id
            || u16::from_str_radix(attr("idProduct")?.trim(), 16).ok()? != self.product_id
            || attr("busnum")?.trim().parse::<u8>().ok()? != self.bus
        {
            return None;
        }
        // Changing video mode may re-enumerate the camera at the same port with a new
        // USB address. Only a matching serial can bind that new device instance.
        let is_selected = match &self.serial {
            Some(serial) => attr("serial")?.trim() == serial,
            None => attr("devnum")?.trim().parse::<u8>().ok()? == self.address,
        };
        is_selected.then(|| port.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn binds_video_nodes_to_the_selected_camera_across_reenumeration() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let sys =
            std::env::temp_dir().join(format!("open-360-usb-{}-{unique}", std::process::id()));
        fs::create_dir(&sys).unwrap();
        let make_node = |port: &str, node: &str, address: &str| {
            let device = sys.join(port);
            let interface = device.join(format!("{port}:1.0"));
            fs::create_dir_all(&interface).unwrap();
            for (name, value) in [
                ("idVendor", "2e1a\n"),
                ("idProduct", "4c01\n"),
                ("busnum", "1\n"),
                ("devnum", address),
                ("serial", "serial-b\n"),
            ] {
                fs::write(device.join(name), value).unwrap();
            }
            let video = sys.join(node);
            fs::create_dir(&video).unwrap();
            symlink(interface, video.join("device")).unwrap();
            video
        };

        // Same model on two ports, even reporting the same serial.
        let a = make_node("1-1", "video0", "7\n");
        let b = make_node("1-2", "video2", "8\n");
        let port = sys.join("1-2");
        let selected_link = sys.join("selected-usb-device");
        symlink(&port, &selected_link).unwrap();
        let selected = LinuxUsbDevice {
            port: selected_link,
            vendor_id: 0x2e1a,
            product_id: 0x4c01,
            bus: 1,
            address: 8,
            serial: Some("serial-b".into()),
        };
        let expected = port.canonicalize().unwrap();
        assert_eq!(selected.usb_parent(&a), None);
        assert_eq!(selected.usb_parent(&b).as_ref(), Some(&expected));

        fs::write(port.join("devnum"), "19\n").unwrap();
        assert_eq!(selected.usb_parent(&b).as_ref(), Some(&expected));
        fs::write(port.join("serial"), "replacement\n").unwrap();
        assert_eq!(selected.usb_parent(&b), None);
        fs::remove_file(port.join("serial")).unwrap();
        assert_eq!(selected.usb_parent(&b), None);

        let anonymous = LinuxUsbDevice {
            serial: None,
            ..selected
        };
        assert_eq!(anonymous.usb_parent(&b), None);
        fs::write(port.join("devnum"), "8\n").unwrap();
        assert_eq!(anonymous.usb_parent(&b).as_ref(), Some(&expected));
        fs::write(port.join("busnum"), "2\n").unwrap();
        assert_eq!(anonymous.usb_parent(&b), None);
        fs::remove_dir_all(sys).unwrap();
    }
}
