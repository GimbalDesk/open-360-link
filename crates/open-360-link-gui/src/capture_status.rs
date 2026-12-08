#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureStatus {
    Idle,
    Starting,
    Live {
        width: usize,
        height: usize,
        fps: u32,
    },
    Failed(String),
}
