use super::*;
use crate::text::{Language, use_language_on_this_thread};

#[test]
fn a_right_to_left_language_mirrors_the_direction_icons_and_not_the_rest() {
    use_language_on_this_thread(Some(Language::PseudoRightToLeft));
    assert!(is_right_to_left());
    assert_eq!(mirrored_icon_name("chevron-left"), "chevron-right");
    assert_eq!(mirrored_icon_name("panel-left"), "panel-right");
    assert_eq!(mirrored_icon_name("puzzle"), "puzzle");
    use_language_on_this_thread(Some(Language::English));
    assert!(!is_right_to_left());
    assert_eq!(mirrored_icon_name("chevron-left"), "chevron-left");
    use_language_on_this_thread(None);
}
