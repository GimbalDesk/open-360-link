use crate::locale::tr;
use std::cmp::Reverse;
use std::collections::BTreeSet;

use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub(crate) struct CaptureFormat {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl CaptureFormat {
    pub const fn new(width: u32, height: u32, fps: u32) -> Self {
        Self { width, height, fps }
    }

    pub fn dimensions(self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn fps(self) -> u32 {
        self.fps
    }

    pub fn is_4k(self) -> bool {
        matches!(self.dimensions(), (3840, 2160) | (2160, 3840))
    }

    pub fn supports_original_link_hdr(self) -> bool {
        !self.is_4k() && self.fps <= 30
    }

    pub fn is_vertical(self) -> bool {
        self.height > self.width
    }

    pub fn ratio(self) -> AspectRatio {
        let w = u64::from(self.width);
        let h = u64::from(self.height);
        if w * 9 == h * 16 {
            AspectRatio::Landscape
        } else if w * 16 == h * 9 || self.padded_portrait() {
            AspectRatio::Portrait
        } else if w * 3 == h * 4 {
            AspectRatio::FourThree
        } else {
            AspectRatio::Other
        }
    }

    pub fn resolution_label(self) -> String {
        if self.is_4k() {
            "4K".into()
        } else if self.ratio() == AspectRatio::Other || self.padded_portrait() {
            format!("{}×{}", self.width, self.height)
        } else {
            format!("{}p", self.width.min(self.height))
        }
    }

    // The original Link pads its portrait output. Group these with 9:16,
    // retaining the native dimensions for selection, capture and recording.
    fn padded_portrait(self) -> bool {
        matches!(self.dimensions(), (736, 1280) | (1088, 1920))
    }

    fn supported_by_engine(self) -> bool {
        (1..=8192).contains(&self.width)
            && (1..=8192).contains(&self.height)
            && (1..=120).contains(&self.fps)
    }
}

impl Default for CaptureFormat {
    fn default() -> Self {
        Self::new(1920, 1080, 30)
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum AspectRatio {
    Landscape,
    Portrait,
    FourThree,
    Other,
}

impl AspectRatio {
    pub fn label(self) -> &'static str {
        match self {
            Self::Landscape => "16:9",
            Self::Portrait => "9:16",
            Self::FourThree => "4:3",
            Self::Other => tr("Other"),
        }
    }
}

// Older settings persisted the enum name. The last preset's label promised
// 1080×1920 even though the old capture path requested 1088×1920.
const LEGACY_FORMATS: [(&str, CaptureFormat); 7] = [
    ("Uhd4k30", CaptureFormat::new(3840, 2160, 30)),
    ("Fhd1080p60", CaptureFormat::new(1920, 1080, 60)),
    ("Fhd1080p30", CaptureFormat::new(1920, 1080, 30)),
    ("Hd720p60", CaptureFormat::new(1280, 720, 60)),
    ("Hd720p30", CaptureFormat::new(1280, 720, 30)),
    ("Sd360p30", CaptureFormat::new(640, 360, 30)),
    ("Vertical1080x1920p30", CaptureFormat::new(1080, 1920, 30)),
];

pub(crate) fn load_preference<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<CaptureFormat, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Native(CaptureFormat),
        Legacy(String),
        Unrecognized(serde::de::IgnoredAny),
    }
    let format = match Stored::deserialize(deserializer)? {
        Stored::Native(format) if format.supported_by_engine() => format,
        Stored::Legacy(name) => LEGACY_FORMATS
            .iter()
            .find_map(|&(legacy, format)| (legacy == name).then_some(format))
            .unwrap_or_default(),
        _ => CaptureFormat::default(),
    };
    Ok(format)
}

#[derive(Clone, Debug)]
pub(crate) struct FormatCatalog(Vec<CaptureFormat>);

impl FormatCatalog {
    pub fn new(mut formats: Vec<CaptureFormat>) -> Self {
        formats.retain(|f| f.supported_by_engine());
        formats.sort_unstable();
        formats.dedup();
        Self(formats)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn for_original_link_hdr(&self) -> Self {
        Self(
            self.0
                .iter()
                .copied()
                .filter(|f| f.supports_original_link_hdr())
                .collect(),
        )
    }

    pub fn fallback(requested: CaptureFormat) -> Self {
        let mut formats = LEGACY_FORMATS.map(|(_, format)| format).to_vec();
        formats.push(requested);
        Self::new(formats)
    }

    pub fn ratios(&self) -> Vec<AspectRatio> {
        self.0
            .iter()
            .map(|f| f.ratio())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub fn resolutions(&self, ratio: AspectRatio) -> Vec<(u32, u32)> {
        let mut sizes: Vec<_> = self
            .0
            .iter()
            .filter(|f| f.ratio() == ratio)
            .map(|f| f.dimensions())
            .collect();
        // Catalog order already groups all frame rates for the same dimensions.
        sizes.dedup();
        sizes.sort_unstable_by_key(|&(w, h)| Reverse((u64::from(w) * u64::from(h), w, h)));
        sizes
    }

    pub fn rates(&self, dimensions: (u32, u32)) -> Vec<u32> {
        self.0
            .iter()
            .rev()
            .filter(|f| f.dimensions() == dimensions)
            .map(|f| f.fps)
            .collect()
    }

    pub fn select_resolution(
        &self,
        previous: CaptureFormat,
        dimensions: (u32, u32),
    ) -> Option<CaptureFormat> {
        self.0
            .iter()
            .copied()
            .filter(|f| f.dimensions() == dimensions)
            .min_by_key(|f| f.fps.abs_diff(previous.fps))
    }

    pub fn select_ratio(
        &self,
        previous: CaptureFormat,
        ratio: AspectRatio,
    ) -> Option<CaptureFormat> {
        self.closest_where(previous, |f| f.ratio() == ratio)
    }

    pub fn nearest(&self, previous: CaptureFormat) -> Option<CaptureFormat> {
        // Padded and exact modes can have the same effective dimensions.
        // Prefer the actual selection, including its own list of frame rates.
        if self.0.binary_search(&previous).is_ok() {
            return Some(previous);
        }
        self.closest_where(previous, |_| true)
    }

    fn closest_where(
        &self,
        previous: CaptureFormat,
        accepts: impl Fn(CaptureFormat) -> bool,
    ) -> Option<CaptureFormat> {
        // Compare long and short edges so 1080p stays 1080p when rotating.
        let short = previous.width.min(previous.height);
        let long = previous.width.max(previous.height);
        self.0
            .iter()
            .copied()
            .filter(|&f| accepts(f))
            .min_by_key(|f| {
                (
                    f.ratio() != previous.ratio(),
                    f.is_vertical() != previous.is_vertical(),
                    short.abs_diff(if f.padded_portrait() {
                        f.height * 9 / 16
                    } else {
                        f.width.min(f.height)
                    }),
                    long.abs_diff(f.width.max(f.height)),
                    f.fps.abs_diff(previous.fps),
                    f.padded_portrait() && f.dimensions() != previous.dimensions(),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use crate::state::{CameraAppState, PersistedAppSettings};
    use serde_json::json;

    #[test]
    fn loads_saved_preview_formats_without_losing_camera_preferences() {
        let mut state = CameraAppState::default();
        state.wb_kelvin = 3200;
        let mut saved = serde_json::to_value(state.to_persisted()).unwrap();
        let native = json!({"width": 736, "height": 1280, "fps": 50});
        let fallback = json!({"width": 1920, "height": 1080, "fps": 30});
        for (stored, expected) in [
            (
                json!("Vertical1080x1920p30"),
                json!({"width": 1080, "height": 1920, "fps": 30}),
            ),
            (native.clone(), native),
            (json!("UnknownPreset"), fallback.clone()),
            (json!({"width": 0, "height": 0, "fps": 0}), fallback),
        ] {
            saved["format_preset"] = stored;
            let settings: PersistedAppSettings = serde_json::from_value(saved.clone()).unwrap();
            let mut reopened = CameraAppState::default();
            reopened.apply_persisted(&settings);
            let encoded = serde_json::to_value(reopened.to_persisted()).unwrap();
            assert_eq!(encoded["format_preset"], expected);
            assert_eq!(reopened.wb_kelvin, 3200);
        }
    }
}
