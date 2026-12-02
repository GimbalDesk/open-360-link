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
        Err("the camera kept its previous setting".into())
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
        ("exposure", exposure),
        ("exposure compensation", compensation),
        ("white balance", white_balance),
        ("focus", focus),
    ]
    .into_iter()
    .filter_map(|(name, result)| result.err().map(|message| format!("{name}: {message}")))
    .collect();
    if errors.is_empty() {
        state.show_toast("Automatic exposure, white balance and focus are on.", false);
    } else {
        state.show_toast(format!("Couldn't confirm {}", errors.join(", ")), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_360_link_protocol::{CameraModel, MockCameraTransport, UvcRequest};

    #[test]
    fn all_auto_changes_only_the_requested_camera_controls() {
        let ctrl = Insta360CameraController::new(MockCameraTransport::new(CameraModel::Link));
        ctrl.set_auto_exposure(false).unwrap();
        ctrl.set_auto_white_balance(false).unwrap();
        ctrl.set_auto_focus(false).unwrap();
        ctrl.set_exposure_compensation(1.5).unwrap();
        ctrl.set_brightness(71).unwrap();
        ctrl.set_zoom(185).unwrap();
        let mut state = CameraAppState::default();
        let writes = || {
            ctrl.transport()
                .command_log()
                .iter()
                .filter(|(req, ..)| *req == UvcRequest::SetCur)
                .count()
        };
        let before = writes();
        apply(&ctrl, &mut state);
        assert!(state.auto_exposure && state.auto_white_balance && state.auto_focus);
        assert_eq!(state.ev_compensation, 0.0);
        assert!(!state.toast_message.as_ref().unwrap().2);
        assert_eq!(writes() - before, 4);
        assert_eq!(ctrl.get_brightness().unwrap(), 71);
        assert_eq!(ctrl.get_zoom().unwrap(), 185);
        apply(&ctrl, &mut state);
        assert_eq!(writes() - before, 4);
    }

    #[test]
    fn an_acknowledged_but_ineffective_write_leaves_the_readback_visible() {
        let mut shown = true;
        assert!(set_and_confirm(&mut shown, true, || Ok(false), |_| Ok(())).is_err());
        assert!(!shown);
    }
}
