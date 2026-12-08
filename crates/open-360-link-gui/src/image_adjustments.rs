use crate::locale::{tr, tr_format};
use crate::state::CameraAppState;
use open_360_link_protocol::{
    ControlRange, Insta360CameraController, TransportError, UvcControlTransport,
};

/// Keep the GUI at the last value confirmed by the camera, including on partial failure.
fn set_and_confirm<V: Copy + PartialEq>(
    current: &mut V,
    target: V,
    read: impl Fn() -> Result<V, TransportError>,
    write: impl FnOnce(V) -> Result<(), TransportError>,
) -> Result<(), String> {
    if let Ok(value) = read() {
        *current = value;
        if value == target {
            return Ok(());
        }
    }
    write(target).map_err(|error| error.to_string())?;
    *current = read().map_err(|error| error.to_string())?;
    if *current == target {
        Ok(())
    } else {
        Err(tr("the camera kept its previous setting").into())
    }
}

pub(super) fn all_auto<T: UvcControlTransport>(
    ctrl: &Insta360CameraController<T>,
    state: &mut CameraAppState,
) {
    let exposure = set_and_confirm(
        &mut state.auto_exposure,
        true,
        || ctrl.get_auto_exposure(),
        |v| ctrl.set_auto_exposure(v),
    );
    let compensation = if exposure.is_ok() {
        set_and_confirm(
            &mut state.ev_compensation,
            0.0,
            || ctrl.get_exposure_compensation(),
            |v| ctrl.set_exposure_compensation(v),
        )
    } else {
        // Compensation only applies once automatic exposure is active.
        Ok(())
    };
    let white_balance = set_and_confirm(
        &mut state.auto_white_balance,
        true,
        || ctrl.get_auto_white_balance(),
        |v| ctrl.set_auto_white_balance(v),
    );
    let focus = set_and_confirm(
        &mut state.auto_focus,
        true,
        || ctrl.get_auto_focus(),
        |v| ctrl.set_auto_focus(v),
    );
    report_changes(
        state,
        tr("Automatic exposure, white balance and focus are on."),
        [
            (tr("exposure"), exposure),
            (tr("exposure compensation"), compensation),
            (tr("white balance"), white_balance),
            (tr("focus"), focus),
        ],
    );
}

pub(super) fn reset_color_sliders<T: UvcControlTransport>(
    ctrl: &Insta360CameraController<T>,
    state: &mut CameraAppState,
) {
    let brightness = reset_slider(
        &mut state.brightness,
        ctrl.get_brightness_range(),
        || ctrl.get_brightness(),
        |value| ctrl.set_brightness(value),
    );
    let contrast = reset_slider(
        &mut state.contrast,
        ctrl.get_contrast_range(),
        || ctrl.get_contrast(),
        |value| ctrl.set_contrast(value),
    );
    let saturation = reset_slider(
        &mut state.saturation,
        ctrl.get_saturation_range(),
        || ctrl.get_saturation(),
        |value| ctrl.set_saturation(value),
    );
    let sharpness = reset_slider(
        &mut state.sharpness,
        ctrl.get_sharpness_range(),
        || ctrl.get_sharpness(),
        |value| ctrl.set_sharpness(value),
    );
    report_changes(
        state,
        tr("Image sliders reset."),
        [
            (tr("brightness"), brightness),
            (tr("contrast"), contrast),
            (tr("saturation"), saturation),
            (tr("sharpness"), sharpness),
        ],
    );
}

fn reset_slider<V: Copy + PartialEq + From<u8>>(
    current: &mut V,
    range: Result<ControlRange, TransportError>,
    read: impl Fn() -> Result<V, TransportError>,
    write: impl FnOnce(V) -> Result<(), TransportError>,
) -> Result<(), String> {
    let range = range.map_err(|error| error.to_string())?;
    if !(0..=100).contains(&range.default) || !(range.min..=range.max).contains(&range.default) {
        return Err(tr("the camera reported an invalid slider default").into());
    }
    set_and_confirm(current, V::from(range.default as u8), read, write)
}

fn report_changes(
    state: &mut CameraAppState,
    success: &str,
    results: impl IntoIterator<Item = (&'static str, Result<(), String>)>,
) {
    let errors: Vec<_> = results
        .into_iter()
        .filter_map(|(name, result)| result.err().map(|message| format!("{name}: {message}")))
        .collect();
    if errors.is_empty() {
        state.show_toast(success, false);
    } else {
        state.show_toast(
            tr_format!(
                "Couldn't confirm {}",
                "Не удалось подтвердить: {}",
                errors.join(", ")
            ),
            true,
        );
    }
}
