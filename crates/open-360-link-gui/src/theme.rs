use egui::{
    Align, Color32, Context, CornerRadius, FontData, FontDefinitions, FontId, FontTweak, Layout,
    RichText, Stroke, Style, Ui, Vec2, Visuals,
};

/// Workspace surfaces, text and camera-control accents for both appearances.
#[derive(Debug, Clone, Copy)]
pub struct InsTheme {
    pub brand_green: Color32,
    pub brand_green_lighter: Color32,
    pub brand_light: Color32,
    pub brand_text: Color32,
    pub bg01: Color32,
    pub bg02: Color32,
    pub bg03: Color32,
    pub bg04: Color32,
    pub bg05: Color32,
    pub border01: Color32,
    pub border02: Color32,

    pub text01: Color32,
    pub text02: Color32,
    pub text03: Color32,
    pub text04: Color32,

    pub error: Color32,
}

impl InsTheme {
    pub fn new(is_light_mode: bool) -> Self {
        if is_light_mode {
            Self {
                brand_green: Color32::from_rgb(24, 166, 126),
                brand_green_lighter: Color32::from_rgb(58, 184, 145),
                brand_light: Color32::from_rgb(218, 243, 234),
                brand_text: Color32::from_rgb(6, 105, 78),
                bg01: Color32::from_rgb(241, 244, 245),
                bg02: Color32::from_rgb(255, 255, 255),
                bg03: Color32::from_rgb(233, 239, 238),
                bg04: Color32::from_rgb(255, 255, 255),
                bg05: Color32::from_rgb(220, 229, 227),
                border01: Color32::from_rgba_unmultiplied(0, 0, 0, 26),
                border02: Color32::from_rgba_unmultiplied(0, 0, 0, 46),

                text01: Color32::from_rgb(29, 42, 43),
                text02: Color32::from_rgb(67, 83, 85),
                text03: Color32::from_rgb(87, 105, 107),
                text04: Color32::from_rgb(133, 146, 148),

                error: Color32::from_rgb(255, 64, 77),
            }
        } else {
            Self {
                brand_green: Color32::from_rgb(76, 213, 168),
                brand_green_lighter: Color32::from_rgb(127, 231, 193),
                brand_light: Color32::from_rgb(29, 61, 52),
                brand_text: Color32::from_rgb(125, 231, 193),
                bg01: Color32::from_rgb(20, 27, 30),
                bg02: Color32::from_rgb(28, 37, 40),
                bg03: Color32::from_rgb(40, 50, 54),
                bg04: Color32::from_rgb(46, 57, 61),
                bg05: Color32::from_rgb(57, 69, 73),
                border01: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                border02: Color32::from_rgba_unmultiplied(255, 255, 255, 36),

                text01: Color32::from_rgb(239, 246, 245),
                text02: Color32::from_rgb(190, 204, 204),
                text03: Color32::from_rgb(155, 176, 176),
                text04: Color32::from_rgb(117, 135, 136),

                error: Color32::from_rgb(255, 84, 96),
            }
        }
    }
}

impl Default for InsTheme {
    fn default() -> Self {
        Self::new(false)
    }
}

/// Install the offline typeface and both palettes once, before creating the first window.
pub fn configure(ctx: &Context) {
    let mut fonts = FontDefinitions::empty();
    // Keep egui's proportional fallbacks for names, paths, and platform symbols.
    let faces = [
        (
            "Inter",
            FontData::from_static(include_bytes!("../../../assets/fonts/Inter.ttf")),
        ),
        (
            "Ubuntu-Light",
            FontData::from_static(epaint_default_fonts::UBUNTU_LIGHT),
        ),
        (
            "egui-icons",
            FontData::from_static(epaint_default_fonts::EGUI_ICONS).tweak(FontTweak {
                scale: 0.9,
                ..Default::default()
            }),
        ),
    ];
    for (name, face) in faces {
        fonts.font_data.insert(name.into(), face.into());
        for family in fonts.families.values_mut() {
            family.push(name.into());
        }
    }
    ctx.set_fonts(fonts);
    apply_ins_theme(ctx, true);
    apply_ins_theme(ctx, false);
}

pub fn apply_ins_theme(ctx: &Context, is_light_mode: bool) -> InsTheme {
    let theme = InsTheme::new(is_light_mode);
    let mode = egui::Theme::from_dark_mode(!is_light_mode);
    let mut style: Style = (*ctx.style_of(mode)).clone();
    // egui fades popup areas using the theme's animation time, even with an opaque fill.
    // Open controls immediately so live video never shows through their text.
    style.animation_time = 0.0;
    let mut visuals = if is_light_mode {
        Visuals::light()
    } else {
        Visuals::dark()
    };

    visuals.panel_fill = theme.bg01;
    visuals.window_fill = theme.bg02;
    visuals.extreme_bg_color = theme.bg01;
    visuals.faint_bg_color = theme.bg03;

    visuals.selection.bg_fill = theme.brand_light;
    visuals.selection.stroke = Stroke::new(1.0_f32, theme.brand_text);
    visuals.hyperlink_color = theme.brand_text;
    visuals.window_stroke = Stroke::new(1.0_f32, theme.border01);

    let r6 = CornerRadius::same(6);
    let r8 = CornerRadius::same(8);

    visuals.widgets.noninteractive.bg_fill = theme.bg02;
    visuals.widgets.noninteractive.weak_bg_fill = theme.bg02;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, theme.border01);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, theme.text01);
    visuals.widgets.noninteractive.corner_radius = r8;

    visuals.widgets.inactive.bg_fill = theme.bg03;
    visuals.widgets.inactive.weak_bg_fill = theme.bg03;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, theme.border01);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, theme.text02);
    visuals.widgets.inactive.corner_radius = r6;

    visuals.widgets.hovered.bg_fill = theme.bg05;
    visuals.widgets.hovered.weak_bg_fill = theme.bg05;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, theme.brand_green);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, theme.text01);
    visuals.widgets.hovered.corner_radius = r6;

    visuals.widgets.active.bg_fill = theme.brand_light;
    visuals.widgets.active.weak_bg_fill = theme.brand_light;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, theme.brand_green_lighter);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, theme.brand_text);
    visuals.widgets.active.corner_radius = r6;

    visuals.widgets.open.bg_fill = theme.bg04;
    visuals.widgets.open.weak_bg_fill = theme.bg04;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, theme.brand_green);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, theme.text01);
    visuals.widgets.open.corner_radius = r6;

    style.spacing.item_spacing = Vec2::new(8.0_f32, 6.0_f32);
    style.spacing.button_padding = Vec2::new(8.0_f32, 5.0_f32);
    style.visuals = visuals;
    for (text, size) in [
        (egui::TextStyle::Small, 12.0),
        (egui::TextStyle::Body, 14.0),
        (egui::TextStyle::Button, 14.0),
        (egui::TextStyle::Heading, 24.0),
    ] {
        style.text_styles.insert(text, FontId::proportional(size));
    }
    ctx.set_style_of(mode, style);

    theme
}

pub fn ins_section_header(ui: &mut Ui, title: &str, theme: &InsTheme) {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 32.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.label(RichText::new(title).size(15.0).strong().color(theme.text01));
        },
    );
}
