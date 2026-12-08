use open_360_link_protocol::{
    CameraModel, DiscoveredCamera, MockCameraTransport, TransportError,
    UvcControlTransport, UvcRequest,
};

#[cfg(not(target_arch = "wasm32"))]
use open_360_link_protocol::NusbTransport;

/// Unified GUI transport wrapper allowing runtime switching between physical USB cameras
/// (`NusbTransport`) and stateful in-memory camera simulators (`MockCameraTransport`).
pub enum GuiTransport {
    #[cfg(not(target_arch = "wasm32"))]
    Usb(NusbTransport),
    Mock(MockCameraTransport),
}

impl GuiTransport {
    pub fn is_mock(&self) -> bool {
        matches!(self, Self::Mock(_))
    }
}

impl UvcControlTransport for GuiTransport {
    fn usb_serial_number(&self) -> Option<&str> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Usb(usb) => usb.usb_serial_number(),
            Self::Mock(_) => None,
        }
    }

    fn camera_info(&self) -> &DiscoveredCamera {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Usb(usb) => usb.camera_info(),
            Self::Mock(mock) => mock.camera_info(),
        }
    }

    fn set_cur(&self, unit_id: u8, selector: u8, data: &[u8]) -> Result<(), TransportError> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Usb(usb) => usb.set_cur(unit_id, selector, data),
            Self::Mock(mock) => mock.set_cur(unit_id, selector, data),
        }
    }

    fn get_req(
        &self,
        req: UvcRequest,
        unit_id: u8,
        selector: u8,
        len: usize,
    ) -> Result<Vec<u8>, TransportError> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Usb(usb) => usb.get_req(req, unit_id, selector, len),
            Self::Mock(mock) => mock.get_req(req, unit_id, selector, len),
        }
    }
}

/// Target device selection in the GUI header dropdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceSelection {
    Usb(DiscoveredCamera),
    Simulate(CameraModel),
}
