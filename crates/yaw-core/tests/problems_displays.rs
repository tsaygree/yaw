#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Invalid values of a display's own settings (DESIGN.md §4.5, §6.7): an invalid value under
//! `/displays/<key>/light` or `/displays/<key>/dark` is shown at that display's own setting of that
//! theme, with the key unescaped as an RFC 6901 segment. Every other `/displays` pointer stays a
//! window notice. All keys are synthetic.

use yaw_core::appearance::Theme;
use yaw_core::contract::{ProblemPlace, ProblemView};
use yaw_core::problems::{BackgroundSetting, Check, Problem, Setting};
use yaw_core::state::DisplayKey;

fn own(theme: Theme, key: &str) -> Setting {
    Setting::Background(BackgroundSetting {
        theme,
        display: Some(DisplayKey(key.to_string())),
    })
}

#[test]
fn invalid_display_values_are_shown_at_that_displays_setting() {
    let cases = [
        ("/displays/abc/light", own(Theme::Light, "abc")),
        ("/displays/abc/light/", own(Theme::Light, "abc")),
        (
            "/displays/abc/light/background/picture/fit",
            own(Theme::Light, "abc"),
        ),
        ("/displays/abc/dark/background", own(Theme::Dark, "abc")),
        ("/displays/a~1b~0c/dark", own(Theme::Dark, "a/b~c")),
        ("/displays/abc/name", Setting::Window),
        ("/displays/abc", Setting::Window),
        ("/displays", Setting::Window),
        ("/displays/", Setting::Window),
        ("/displays//light", Setting::Window),
        ("/displays/abc/lightX", Setting::Window),
        ("/displaysX/abc/light", Setting::Window),
    ];

    for (pointer, setting) in cases {
        let problem = Problem::InvalidValue(pointer.to_owned());
        assert_eq!(problem.setting(), setting, "setting of {pointer:?}");
        assert_eq!(
            problem.check(),
            Check::ConfigValue(pointer.to_owned()),
            "check of {pointer:?}"
        );
    }

    let view = ProblemView::from(&Problem::InvalidValue("/displays/abc/light".to_owned()));
    assert_eq!(
        view.at,
        ProblemPlace::Background {
            theme: Theme::Light,
            display: Some("abc".to_string()),
        }
    );
}
