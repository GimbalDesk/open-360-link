use crate::locale::{tr, tr_format};
use crate::state::CameraAppState;
use open_360_link_protocol::{Insta360CameraController, TransportError, UvcControlTransport};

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

pub(super) fn apply<T: UvcControlTransport>(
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
    let errors: Vec<_> = [
        (tr("exposure"), exposure),
        (tr("exposure compensation"), compensation),
        (tr("white balance"), white_balance),
        (tr("focus"), focus),
    ]
    .into_iter()
    .filter_map(|(name, result)| result.err().map(|message| format!("{name}: {message}")))
    .collect();
    if errors.is_empty() {
        state.show_toast(
            tr("Automatic exposure, white balance and focus are on."),
            false,
        );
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
