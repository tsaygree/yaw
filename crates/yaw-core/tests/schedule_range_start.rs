#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Schedule behavior at the first supported civil day (DESIGN.md section 6.1).

use jiff::Timestamp;
use jiff::tz::{Offset, TimeZone};
use yaw_core::appearance::Theme;
use yaw_core::config::{Schedule, TimeOfDay};

#[test]
fn theme_at_range_start_uses_wall_clock() {
    let s = Schedule {
        light_start: TimeOfDay::new(8, 0).unwrap(),
        dark_start: TimeOfDay::new(17, 0).unwrap(),
    };
    let now = Timestamp::MIN.to_zoned_datetime(TimeZone::fixed(Offset::MIN));
    assert_eq!(now.datetime().to_string(), "-009999-01-01T00:00:00");
    assert_eq!(yaw_core::schedule::theme_at(&s, &now), Theme::Dark);
    let next = yaw_core::schedule::next_switch(&s, &now).unwrap();
    assert_eq!(next.theme, Theme::Light);
    assert_eq!(next.at, "-009999-01-02T09:59:59Z".parse::<Timestamp>().unwrap());
}

#[test]
fn dark_first_theme_at_range_start_uses_wall_clock() {
    let s = Schedule {
        light_start: TimeOfDay::new(17, 0).unwrap(),
        dark_start: TimeOfDay::new(8, 0).unwrap(),
    };
    let now = Timestamp::MIN.to_zoned_datetime(TimeZone::fixed(Offset::MIN));
    assert_eq!(now.datetime().to_string(), "-009999-01-01T00:00:00");
    assert_eq!(yaw_core::schedule::theme_at(&s, &now), Theme::Light);
    let next = yaw_core::schedule::next_switch(&s, &now).unwrap();
    assert_eq!(next.theme, Theme::Dark);
    assert_eq!(next.at, "-009999-01-02T09:59:59Z".parse::<Timestamp>().unwrap());
}
