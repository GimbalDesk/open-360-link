use std::{sync::Arc, time::Duration};

pub use crate::capture_status::CaptureStatus;
use egui::{Color32, ColorImage, Context, Pos2, Rect, TextureHandle, TextureOptions, Vec2};

use crate::{
    formats::{CaptureFormat, FormatCatalog},
    presets::THUMBNAIL_SIZE,
    state::CameraAppState,
};

type ColorKey = (i16, u16, u16, u16, u32);

fn color_key(state: &CameraAppState) -> ColorKey {
    (
        state.brightness,
        state.contrast,
        state.saturation,
        state.wb_kelvin,
        state.ev_compensation.to_bits(),
    )
}

struct SceneTexture {
    key: ColorKey,
    image: Arc<ColorImage>,
    texture: TextureHandle,
}

pub(crate) struct DemoScene {
    source: ColorImage,
    prepared: Option<SceneTexture>,
    displayed: Option<Arc<ColorImage>>,
    crop: Rect,
}

impl DemoScene {
    pub(crate) fn new(width: usize, height: usize, rgba: &[u8]) -> Self {
        let source = if width > 0
            && height > 0
            && width
                .checked_mul(height)
                .and_then(|pixels| pixels.checked_mul(4))
                == Some(rgba.len())
        {
            ColorImage::from_rgba_unmultiplied([width, height], rgba)
        } else {
            let size = [320_usize, 180_usize];
            let pixels = (0..size[1])
                .flat_map(|y| {
                    (0..size[0]).map(move |x| {
                        let distance = x.abs_diff(160) + y.abs_diff(90);
                        let value = 110 - distance.min(220) as u8 / 2;
                        Color32::from_rgb(value / 2, value, value * 2 / 3)
                    })
                })
                .collect();
            ColorImage::new(size, pixels)
        };
        Self {
            source,
            displayed: None,
            prepared: None,
            crop: Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        }
    }

    fn render(&mut self, ctx: &Context, state: &CameraAppState, key: ColorKey) -> TextureHandle {
        let format = state.format_preset;
        let [width, height] = self.source.resolution();
        let image_aspect = width as f32 / height as f32;
        let aspect_ratio = (format.width as f32 / format.height as f32) / image_aspect;
        let scale = 0.73 / state.zoom_x.clamp(1.0, 4.0);
        let half_size =
            Vec2::new(aspect_ratio.min(1.0), aspect_ratio.recip().min(1.0)) * (scale / 2.0);
        let pan = state.pan_deg / 125.0 + (state.host_ptz_x - 0.5) * 2.0;
        let tilt = -state.tilt_deg / 90.0 + (state.host_ptz_y - 0.5) * 2.0;
        let center = Pos2::new(
            0.5 + pan.clamp(-1.0, 1.0) * (0.5 - half_size.x),
            0.5 + tilt.clamp(-1.0, 1.0) * (0.5 - half_size.y),
        );
        self.crop = Rect::from_center_size(center, half_size * 2.0);
        if state.horizontal_mirror {
            std::mem::swap(&mut self.crop.min.x, &mut self.crop.max.x);
        }
        if state.vertical_mirror {
            std::mem::swap(&mut self.crop.min.y, &mut self.crop.max.y);
        }
        let prepared = self.prepare(ctx, key);
        let image = Arc::clone(&prepared.image);
        let texture = prepared.texture.clone();
        self.displayed = Some(image);
        texture
    }

    fn has_colors(&self, key: ColorKey) -> bool {
        self.prepared
            .as_ref()
            .is_some_and(|prepared| prepared.key == key)
    }

    fn prepare(&mut self, ctx: &Context, key: ColorKey) -> &SceneTexture {
        if !self.has_colors(key) {
            let (brightness, contrast, saturation, kelvin, exposure) = key;
            let gain = 2.0_f32.powf(f32::from_bits(exposure));
            let brightness = (f32::from(brightness) - 50.0) * 2.5;
            let contrast = f32::from(contrast) / 50.0;
            let saturation = f32::from(saturation) / 50.0;
            let warmth = (f32::from(kelvin) - 5000.0) / 85.0;
            let shifts = [warmth, 0.0, -warmth];
            let pixels = self
                .source
                .pixels()
                .iter()
                .map(|pixel| {
                    let rgb = [pixel.r(), pixel.g(), pixel.b()].map(f32::from);
                    let luma = rgb[0] * 0.21 + rgb[1] * 0.72 + rgb[2] * 0.07;
                    let [r, g, b] = std::array::from_fn(|i| {
                        let channel = (luma + (rgb[i] - luma) * saturation) * gain;
                        ((channel - 127.5) * contrast + 127.5 + brightness + shifts[i])
                            .clamp(0.0, 255.0) as u8
                    });
                    Color32::from_rgb(r, g, b)
                })
                .collect();
            let image = Arc::new(ColorImage::new(self.source.resolution(), pixels));
            if let Some(prepared) = self.prepared.as_mut() {
                prepared
                    .texture
                    .set(Arc::clone(&image), TextureOptions::LINEAR);
                prepared.key = key;
                prepared.image = image;
            } else {
                let texture =
                    ctx.load_texture("demo_scene", Arc::clone(&image), TextureOptions::LINEAR);
                self.prepared = Some(SceneTexture {
                    key,
                    image,
                    texture,
                });
            }
        }
        self.prepared.as_ref().unwrap()
    }

    fn thumbnail(&self) -> Option<ColorImage> {
        let [width, height] = THUMBNAIL_SIZE;
        let image = self.displayed.as_ref()?;
        let [source_width, source_height] = image.resolution();
        let pixels = (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| {
                    let u = egui::lerp(self.crop.min.x..=self.crop.max.x, x as f32 / width as f32);
                    let v = egui::lerp(self.crop.min.y..=self.crop.max.y, y as f32 / height as f32);
                    let x = ((u * source_width as f32) as usize).min(source_width - 1);
                    let y = ((v * source_height as f32) as usize).min(source_height - 1);
                    image.pixels()[y * source_width + x]
                })
            })
            .collect();
        Some(ColorImage::new(THUMBNAIL_SIZE, pixels))
    }
}

pub struct VideoPreviewEngine {
    scenes: Option<[DemoScene; 2]>,
    requested: CaptureFormat,
    last_colors: Option<ColorKey>,
    warm_alternate_at: f64,
}

impl VideoPreviewEngine {
    pub(crate) fn idle() -> Self {
        Self {
            scenes: None,
            requested: CaptureFormat::default(),
            last_colors: None,
            warm_alternate_at: 0.0,
        }
    }

    pub(crate) fn set_scenes(
        &mut self,
        ctx: &Context,
        state: &CameraAppState,
        mut day: DemoScene,
        mut night: DemoScene,
    ) {
        let key = color_key(state);
        day.prepare(ctx, key);
        night.prepare(ctx, key);
        self.last_colors = Some(key);
        self.scenes = Some([night, day]);
    }

    fn scene_index() -> usize {
        usize::from(super::site_is_light())
    }

    pub fn set_capture_format(&mut self, width: usize, height: usize, fps: u32) {
        self.requested = CaptureFormat {
            width: width as u32,
            height: height as u32,
            fps,
        };
    }

    pub fn capture_status(&self) -> CaptureStatus {
        CaptureStatus::Live {
            width: self.requested.width as usize,
            height: self.requested.height as usize,
            fps: self.requested.fps,
        }
    }

    pub(crate) fn capture_discovery_error(&self) -> Option<&str> {
        None
    }

    pub(crate) fn format_catalog(&self) -> Option<&FormatCatalog> {
        None
    }

    pub(crate) fn format_catalog_pending(&self) -> bool {
        false
    }

    pub(crate) fn format_catalog_generation(&self) -> u64 {
        0
    }

    pub fn render_frame(&mut self, ctx: &Context, state: &CameraAppState) -> Option<TextureHandle> {
        let [night, day] = self.scenes.as_mut()?;
        let (active, alternate) = if super::site_is_light() {
            (day, night)
        } else {
            (night, day)
        };
        let key = color_key(state);
        let now = ctx.input(|input| input.time);
        if self.last_colors != Some(key) {
            self.last_colors = Some(key);
            self.warm_alternate_at = now + 0.1;
        }
        let texture = active.render(ctx, state, key);
        // Keep both textures ready for a theme change without recoloring both
        // photographs on each frame of a slider drag.
        if !alternate.has_colors(key) {
            let wait = self.warm_alternate_at - now;
            if wait > 0.0 {
                ctx.request_repaint_after(Duration::from_secs_f64(wait));
            } else {
                alternate.prepare(ctx, key);
            }
        }
        Some(texture)
    }

    pub fn uv(&self) -> Rect {
        self.scenes.as_ref().unwrap()[Self::scene_index()].crop
    }

    pub fn latest_thumbnail(&self) -> Option<ColorImage> {
        self.scenes.as_ref()?[Self::scene_index()].thumbnail()
    }
}
