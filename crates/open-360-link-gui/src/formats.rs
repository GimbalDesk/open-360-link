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
        } else if w * 16 == h * 9 {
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
        } else if self.ratio() == AspectRatio::Other {
            format!("{}×{}", self.width, self.height)
        } else {
            format!("{}p", self.width.min(self.height))
        }
    }

    pub fn label(self) -> String {
        if self.ratio() == AspectRatio::Portrait {
            format!("{}×{} {}fps", self.width, self.height, self.fps)
        } else {
            format!("{} {}fps", self.resolution_label(), self.fps)
        }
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
            Self::Other => "Other",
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
                    short.abs_diff(f.width.min(f.height)),
                    long.abs_diff(f.width.max(f.height)),
                    f.fps.abs_diff(previous.fps),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{CameraAppState, PersistedAppSettings};

    #[test]
    fn catalog_exposes_only_native_combinations_and_preserves_compatible_choices() {
        let fhd = (1920, 1080);
        let four_k = (3840, 2160);
        let portrait = CaptureFormat::new(1080, 1920, 50);
        let other = CaptureFormat::new(1088, 1920, 50);
        let ordinary_rates = [24, 25, 30, 50, 60];
        let mut formats = vec![other, portrait, CaptureFormat::new(0, 0, 60)];
        formats.extend(ordinary_rates.map(|fps| CaptureFormat::new(fhd.0, fhd.1, fps)));
        formats.extend([24, 25, 30, 30].map(|fps| CaptureFormat::new(four_k.0, four_k.1, fps)));
        formats.push(CaptureFormat::new(1280, 960, 30));
        let catalog = FormatCatalog::new(formats);

        assert_eq!(
            catalog.ratios(),
            [
                AspectRatio::Landscape,
                AspectRatio::Portrait,
                AspectRatio::FourThree,
                AspectRatio::Other
            ]
        );
        assert_eq!(catalog.resolutions(AspectRatio::Landscape), [four_k, fhd]);
        assert_eq!(
            catalog.resolutions(AspectRatio::Other),
            [other.dimensions()]
        );
        assert_eq!(other.resolution_label(), "1088×1920");
        assert_eq!(catalog.rates(fhd), [60, 50, 30, 25, 24]);
        assert_eq!(catalog.rates(four_k), [30, 25, 24]);
        for (requested, expected) in [(25, 25), (60, 30)] {
            let previous = CaptureFormat::new(fhd.0, fhd.1, requested);
            assert_eq!(
                catalog.select_resolution(previous, four_k),
                Some(CaptureFormat::new(four_k.0, four_k.1, expected))
            );
        }
        let landscape_50 = CaptureFormat::new(fhd.0, fhd.1, 50);
        assert_eq!(
            catalog.select_ratio(landscape_50, AspectRatio::Portrait),
            Some(portrait)
        );
        assert_eq!(catalog.nearest(other), Some(other));
        assert_eq!(catalog.select_resolution(portrait, (720, 1280)), None);

        let hdr = catalog.for_original_link_hdr();
        assert!(hdr.rates(four_k).is_empty());
        assert_eq!(hdr.rates(fhd), [30, 25, 24]);
    }

    #[test]
    fn preferences_preserve_legacy_formats_new_native_formats_and_unrelated_settings() {
        let mut state = CameraAppState::default();
        state.wb_kelvin = 3200;
        state.vertical_resolution_mode = false;
        let mut saved = serde_json::to_value(state.to_persisted()).unwrap();
        for (name, expected) in LEGACY_FORMATS {
            saved["format_preset"] = name.into();
            let decoded: PersistedAppSettings = serde_json::from_value(saved.clone()).unwrap();
            state.apply_persisted(&decoded);
            assert_eq!(state.format_preset, expected, "{name}");
            assert_eq!(state.wb_kelvin, 3200);
            assert!(!state.vertical_resolution_mode);
        }
        let format = CaptureFormat::new(736, 1280, 50);
        state.format_preset = format;
        let saved = serde_json::to_value(state.to_persisted()).unwrap();
        assert_eq!(
            saved["format_preset"],
            serde_json::json!({"width":736,"height":1280,"fps":50})
        );
        let decoded: PersistedAppSettings = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(decoded.format_preset, format);

        for invalid in [
            serde_json::json!("UnknownPreset"),
            serde_json::json!({"width":0,"height":0,"fps":0}),
        ] {
            let mut input = saved.clone();
            input["format_preset"] = invalid;
            let decoded: PersistedAppSettings = serde_json::from_value(input).unwrap();
            assert_eq!(decoded.format_preset, CaptureFormat::default());
            assert_eq!(decoded.wb_kelvin, 3200);
        }
    }
}
