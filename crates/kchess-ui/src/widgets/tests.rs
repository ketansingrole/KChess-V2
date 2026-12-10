#[test]
fn a_clock_is_spoken_in_minutes_and_seconds() {
    use super::spoken_time;
    assert_eq!(spoken_time("4:12"), "4 minutes 12 seconds");
    assert_eq!(spoken_time("1:00"), "1 minute");
    assert_eq!(spoken_time("0:09.4"), "9.4 seconds");
    assert_eq!(spoken_time("0:00.0"), "0 seconds");
    assert_eq!(spoken_time("1:00:05"), "1 hour 5 seconds");
    assert_eq!(spoken_time("2d 4h"), "2d 4h");
}

#[test]
fn a_dialogs_buttons_follow_the_platforms_order() {
    let order = super::platform_order(["Cancel", "Save"]);
    if cfg!(target_os = "windows") {
        assert_eq!(order, ["Save", "Cancel"]);
    } else {
        assert_eq!(order, ["Cancel", "Save"]);
    }
}

#[test]
fn return_cancels_a_danger_alert() {
    use gpui_kit::component::button::ButtonVariant;
    assert!(!super::return_confirms(ButtonVariant::Danger));
    assert!(super::return_confirms(ButtonVariant::Primary));
}

/// The motion the widgets draw themselves, stepped on GPUI's test clock.
mod motion {}

#[test]
fn a_long_list_holds_its_rows_between_a_head_and_a_foot() {
    use super::{fit_long_list, long_list_state};
    let state = long_list_state();
    fit_long_list(&state, 200);
    assert_eq!(state.item_count(), 202);
    fit_long_list(&state, 20);
    assert_eq!(state.item_count(), 22);
    fit_long_list(&state, 0);
    assert_eq!(state.item_count(), 2);
    fit_long_list(&state, 0);
    assert_eq!(state.item_count(), 2);
}
