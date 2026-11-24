#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The per-display decision of a message (DESIGN.md §5.3): which display is set natively, drawn,
//! cleared, re-shown, preserved or deferred, and when Windows' fit and color are set. Every example
//! asserts the whole plan; a property test checks the invariants over random inputs. Pure data;
//! display keys and paths are synthetic.

use std::collections::BTreeMap;
use std::path::PathBuf;

use yaw_core::appearance::{Color, Fit};
use yaw_core::drawing::{
    Action, Entry, Input, Kind, Look, Operation, Plan, Reading, Role, Value, decide, looks_match,
};
use yaw_core::interfaces::Drawn;
use yaw_core::state::DisplayKey;

const GREY: Color = Color::rgb(0x20, 0x21, 0x22);
const RED: Color = Color::rgb(0xFF, 0, 0);
const BLUE: Color = Color::rgb(0, 0, 0xFF);
const WHITE: Color = Color::WHITE;

const SHOWN_OTHER: Reading = Reading::Picture { last_applied: false };
const SHOWN_LAST: Reading = Reading::Picture { last_applied: true };

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_string())
}

fn look(fit: Fit, color: Color) -> Look {
    Look { fit, color }
}

fn pic(path: &str, fit: Fit, color: Color) -> Value {
    Value::Picture {
        path: PathBuf::from(path),
        look: look(fit, color),
        hdr: false,
    }
}

fn hdr(path: &str, fit: Fit, color: Color) -> Value {
    Value::Picture {
        path: PathBuf::from(path),
        look: look(fit, color),
        hdr: true,
    }
}

fn e(value: Value, role: Role, target: bool, follower: bool, reading: Reading) -> Entry {
    Entry {
        value,
        role,
        target,
        follower,
        same_path: false,
        reading,
    }
}

fn same_path(mut entry: Entry) -> Entry {
    entry.same_path = true;
    entry
}

fn input(entries: &[(&str, Entry)], actual: Look) -> Input {
    Input {
        displays: entries
            .iter()
            .map(|(name, entry)| (key(name), entry.clone()))
            .collect(),
        actual,
    }
}

fn op(kind: Kind, action: Action) -> Operation {
    Operation { kind, action }
}

fn plan(
    fit: Option<Fit>,
    color: Option<Color>,
    native_color: Option<Color>,
    operations: &[(&str, Operation)],
) -> Plan {
    Plan {
        fit,
        color,
        native_color,
        operations: operations
            .iter()
            .map(|(name, operation)| (key(name), operation.clone()))
            .collect(),
    }
}

fn native(path: &str) -> Action {
    Action::Native(PathBuf::from(path))
}

fn native_actual(path: &str) -> Action {
    Action::NativeActualLook(PathBuf::from(path))
}

fn draw_pic(path: &str, fit: Fit, fill: Color) -> Action {
    Action::Draw(Drawn::Picture {
        path: PathBuf::from(path),
        fit,
        fill,
    })
}

fn draw_color(value: Color) -> Action {
    Action::Draw(Drawn::Color(value))
}

/// A changed own display (a target that doesn't follow the shared settings).
fn own_change(value: Value, reading: Reading) -> Entry {
    e(value, Role::Change, true, false, reading)
}

/// A changed display that follows the shared settings.
fn follower_change(value: Value, reading: Reading) -> Entry {
    e(value, Role::Change, true, true, reading)
}

/// A held display.
fn held(value: Value, reading: Reading) -> Entry {
    e(value, Role::Keep, false, true, reading)
}

#[test]
fn one_value_everywhere_keeps_v1() {
    let actual = look(Fit::Center, BLUE);
    let p = pic("p", Fit::Fit, GREY);
    assert_eq!(
        decide(&input(
            &[
                ("A", follower_change(p.clone(), SHOWN_OTHER)),
                ("B", follower_change(p, SHOWN_OTHER)),
            ],
            actual,
        )),
        plan(
            Some(Fit::Fit),
            Some(GREY),
            None,
            &[
                ("A", op(Kind::Change, native("p"))),
                ("B", op(Kind::Change, native("p"))),
            ],
        )
    );
    assert_eq!(
        decide(&input(
            &[
                ("A", follower_change(Value::Color(RED), SHOWN_OTHER)),
                ("B", follower_change(Value::Color(RED), SHOWN_OTHER)),
            ],
            actual,
        )),
        plan(
            None,
            None,
            Some(RED),
            &[
                ("A", op(Kind::Change, Action::Clear)),
                ("B", op(Kind::Change, Action::Clear)),
            ],
        )
    );
}

#[test]
fn lead_comes_from_followers_then_hdr_then_others() {
    let actual = look(Fit::Center, BLUE);
    // (a) A follower leads even after an own display.
    assert_eq!(
        decide(&input(
            &[
                ("A", own_change(pic("x", Fit::Tile, RED), SHOWN_OTHER)),
                ("B", follower_change(pic("y", Fit::Fit, GREY), SHOWN_OTHER)),
            ],
            actual,
        )),
        plan(
            Some(Fit::Fit),
            Some(GREY),
            None,
            &[
                ("A", op(Kind::Change, draw_pic("x", Fit::Tile, RED))),
                ("B", op(Kind::Change, native("y"))),
            ],
        ),
        "(a)"
    );
    // (b) Without followers, an HDR picture leads.
    assert_eq!(
        decide(&input(
            &[
                ("A", own_change(pic("x", Fit::Fit, GREY), SHOWN_OTHER)),
                ("B", own_change(hdr("h", Fit::Fill, WHITE), SHOWN_OTHER)),
            ],
            actual,
        )),
        plan(
            Some(Fit::Fill),
            Some(WHITE),
            None,
            &[
                ("A", op(Kind::Change, draw_pic("x", Fit::Fit, GREY))),
                ("B", op(Kind::Change, native("h"))),
            ],
        ),
        "(b)"
    );
    // (c) Otherwise the first picture leads.
    assert_eq!(
        decide(&input(
            &[
                ("A", own_change(pic("x", Fit::Fit, GREY), SHOWN_OTHER)),
                ("B", own_change(pic("y", Fit::Tile, RED), SHOWN_OTHER)),
            ],
            actual,
        )),
        plan(
            Some(Fit::Fit),
            Some(GREY),
            None,
            &[
                ("A", op(Kind::Change, native("x"))),
                ("B", op(Kind::Change, draw_pic("y", Fit::Tile, RED))),
            ],
        ),
        "(c)"
    );
    // (d) An unchanged lead sets no look; the change is drawn.
    assert_eq!(
        decide(&input(
            &[
                ("A", own_change(pic("x", Fit::Tile, RED), SHOWN_OTHER)),
                (
                    "B",
                    e(pic("y", Fit::Fit, GREY), Role::Keep, true, true, SHOWN_LAST),
                ),
            ],
            look(Fit::Fit, GREY),
        )),
        plan(
            None,
            None,
            None,
            &[("A", op(Kind::Change, draw_pic("x", Fit::Tile, RED)))],
        ),
        "(d)"
    );
}

#[test]
fn fill_ignores_the_empty_space_color() {
    let actual = look(Fit::Center, BLUE);
    assert_eq!(
        decide(&input(
            &[
                ("A", follower_change(pic("p", Fit::Fill, GREY), SHOWN_OTHER)),
                ("B", own_change(pic("q", Fit::Fill, RED), SHOWN_OTHER)),
            ],
            actual,
        )),
        plan(
            Some(Fit::Fill),
            Some(GREY),
            None,
            &[
                ("A", op(Kind::Change, native("p"))),
                ("B", op(Kind::Change, native("q"))),
            ],
        )
    );
    assert_eq!(
        decide(&input(
            &[
                ("A", follower_change(pic("p", Fit::Center, GREY), SHOWN_OTHER)),
                ("B", own_change(pic("q", Fit::Center, RED), SHOWN_OTHER)),
            ],
            actual,
        )),
        plan(
            Some(Fit::Center),
            Some(GREY),
            None,
            &[
                ("A", op(Kind::Change, native("p"))),
                ("B", op(Kind::Change, draw_pic("q", Fit::Center, RED))),
            ],
        )
    );
}

#[test]
fn hdr_is_native_in_any_look() {
    assert_eq!(
        decide(&input(
            &[
                ("A", follower_change(pic("p", Fit::Fill, GREY), SHOWN_OTHER)),
                ("B", own_change(hdr("h", Fit::Tile, RED), SHOWN_OTHER)),
            ],
            look(Fit::Center, BLUE),
        )),
        plan(
            Some(Fit::Fill),
            Some(GREY),
            None,
            &[
                ("A", op(Kind::Change, native("p"))),
                ("B", op(Kind::Change, native("h"))),
            ],
        )
    );
}

#[test]
fn colors_are_drawn_beside_other_values() {
    let actual = look(Fit::Fit, GREY);
    // (a) Different colors.
    assert_eq!(
        decide(&input(
            &[
                ("A", own_change(Value::Color(RED), SHOWN_OTHER)),
                ("B", follower_change(Value::Color(BLUE), SHOWN_OTHER)),
            ],
            actual,
        )),
        plan(
            None,
            None,
            None,
            &[
                ("A", op(Kind::Change, draw_color(RED))),
                ("B", op(Kind::Change, draw_color(BLUE))),
            ],
        ),
        "(a)"
    );
    // (b) A color beside an unchanged picture.
    assert_eq!(
        decide(&input(
            &[
                ("A", own_change(Value::Color(RED), SHOWN_OTHER)),
                (
                    "B",
                    e(pic("p", Fit::Fit, GREY), Role::Keep, true, true, SHOWN_LAST),
                ),
            ],
            actual,
        )),
        plan(None, None, None, &[("A", op(Kind::Change, draw_color(RED)))]),
        "(b)"
    );
    // (c) A color beside a held display without a value.
    assert_eq!(
        decide(&input(
            &[
                ("A", own_change(Value::Color(RED), SHOWN_OTHER)),
                ("B", held(Value::Unknown, SHOWN_OTHER)),
            ],
            actual,
        )),
        plan(None, None, None, &[("A", op(Kind::Change, draw_color(RED)))]),
        "(c)"
    );
    // (d) A color beside "Don't change".
    assert_eq!(
        decide(&input(
            &[
                ("A", own_change(Value::Color(RED), SHOWN_OTHER)),
                ("B", e(Value::Own, Role::Keep, true, true, SHOWN_OTHER)),
            ],
            actual,
        )),
        plan(None, None, None, &[("A", op(Kind::Change, draw_color(RED)))]),
        "(d)"
    );
}

#[test]
fn precedence_then_preservation() {
    let actual = look(Fit::Center, RED);
    assert_eq!(
        decide(&input(
            &[
                ("A", own_change(Value::Color(BLUE), Reading::Nothing)),
                ("B", own_change(pic("p", Fit::Center, RED), Reading::Nothing)),
                (
                    "C",
                    e(Value::Color(RED), Role::Keep, true, true, Reading::Nothing),
                ),
                ("D", held(Value::Color(RED), Reading::Nothing)),
            ],
            actual,
        )),
        plan(
            None,
            None,
            None,
            &[
                ("A", op(Kind::Change, draw_color(BLUE))),
                ("B", op(Kind::Change, native("p"))),
                ("C", op(Kind::Preserve, draw_color(RED))),
                ("D", op(Kind::Preserve, draw_color(RED))),
            ],
        )
    );
    // One color already shown by Windows beside a held display: cleared, Windows' color stays.
    assert_eq!(
        decide(&input(
            &[
                ("A", own_change(Value::Color(RED), Reading::Nothing)),
                ("B", own_change(Value::Color(RED), Reading::Nothing)),
                ("C", held(Value::Color(RED), Reading::Nothing)),
            ],
            actual,
        )),
        plan(
            None,
            None,
            None,
            &[
                ("A", op(Kind::Change, Action::Clear)),
                ("B", op(Kind::Change, Action::Clear)),
            ],
        )
    );
}

#[test]
fn look_change_reshows_native_pictures() {
    let actual = look(Fit::Fit, GREY);
    let b = follower_change(pic("q", Fit::Fill, GREY), SHOWN_LAST);
    let a_keep = |value: Value, reading: Reading| e(value, Role::Keep, true, false, reading);
    assert_eq!(
        decide(&input(
            &[
                ("A", a_keep(pic("p", Fit::Fit, GREY), SHOWN_LAST)),
                ("B", b.clone()),
            ],
            actual,
        )),
        plan(
            Some(Fit::Fill),
            Some(GREY),
            None,
            &[
                ("A", op(Kind::Reshow, draw_pic("p", Fit::Fit, GREY))),
                ("B", op(Kind::Change, native("q"))),
            ],
        )
    );
    let unchanged = plan(
        Some(Fit::Fill),
        Some(GREY),
        None,
        &[("B", op(Kind::Change, native("q")))],
    );
    for (label, a) in [
        ("hdr", a_keep(hdr("p", Fit::Fit, GREY), SHOWN_LAST)),
        ("drawn", a_keep(pic("p", Fit::Fit, GREY), Reading::Drawn)),
        ("another picture", a_keep(pic("p", Fit::Fit, GREY), SHOWN_OTHER)),
        ("same look", a_keep(pic("p", Fit::Fill, RED), SHOWN_LAST)),
    ] {
        assert_eq!(
            decide(&input(&[("A", a), ("B", b.clone())], actual)),
            unchanged,
            "{label}"
        );
    }
}

#[test]
fn held_displays_keep_the_actual_look() {
    let actual = look(Fit::Center, BLUE);
    let b = held(pic("u", Fit::Fit, GREY), SHOWN_LAST);
    let cases = [
        (
            "differing look",
            own_change(pic("x", Fit::Fit, GREY), SHOWN_OTHER),
            draw_pic("x", Fit::Fit, GREY),
        ),
        (
            "differing look, same path",
            same_path(own_change(pic("x", Fit::Fit, GREY), SHOWN_OTHER)),
            draw_pic("x", Fit::Fit, GREY),
        ),
        (
            "the actual look",
            own_change(pic("x", Fit::Center, BLUE), SHOWN_OTHER),
            native("x"),
        ),
        (
            "hdr",
            own_change(hdr("h", Fit::Fit, GREY), SHOWN_OTHER),
            native_actual("h"),
        ),
        (
            "hdr, same path",
            same_path(own_change(hdr("h", Fit::Fit, GREY), SHOWN_OTHER)),
            Action::Defer,
        ),
    ];
    for (label, a, action) in cases {
        assert_eq!(
            decide(&input(&[("A", a), ("B", b.clone())], actual)),
            plan(None, None, None, &[("A", op(Kind::Change, action))]),
            "{label}"
        );
    }
    // A deferred display without a picture is preserved beside another display's setter.
    assert_eq!(
        decide(&input(
            &[
                (
                    "A",
                    same_path(own_change(hdr("h", Fit::Fit, GREY), Reading::Nothing)),
                ),
                ("B", b),
                ("C", own_change(pic("y", Fit::Center, BLUE), SHOWN_OTHER)),
            ],
            actual,
        )),
        plan(
            None,
            None,
            None,
            &[
                ("A", op(Kind::Preserve, draw_color(BLUE))),
                ("C", op(Kind::Change, native("y"))),
            ],
        )
    );
}

#[test]
fn span_barrier_rows() {
    let actual = look(Fit::Span, BLUE);
    let b = held(pic("u", Fit::Fit, GREY), SHOWN_LAST);
    let cases: Vec<(&str, Entry, Entry, Operation)> = vec![
        (
            "new picture",
            own_change(pic("x", Fit::Fit, GREY), SHOWN_OTHER),
            b.clone(),
            op(Kind::Change, native_actual("x")),
        ),
        (
            "Span picture",
            own_change(pic("x", Fit::Span, RED), SHOWN_OTHER),
            b.clone(),
            op(Kind::Change, native("x")),
        ),
        (
            "hdr",
            own_change(hdr("h", Fit::Fit, GREY), SHOWN_OTHER),
            b.clone(),
            op(Kind::Change, native_actual("h")),
        ),
        (
            "same path",
            same_path(own_change(pic("x", Fit::Fit, GREY), SHOWN_OTHER)),
            b.clone(),
            op(Kind::Change, Action::Defer),
        ),
        (
            "Windows' color everywhere",
            own_change(Value::Color(BLUE), SHOWN_OTHER),
            held(Value::Color(BLUE), SHOWN_LAST),
            op(Kind::Change, Action::Clear),
        ),
        (
            "one color, not Windows'",
            own_change(Value::Color(RED), SHOWN_OTHER),
            held(Value::Color(RED), SHOWN_LAST),
            op(Kind::Change, Action::Defer),
        ),
        (
            "a color beside a picture",
            own_change(Value::Color(RED), SHOWN_OTHER),
            b.clone(),
            op(Kind::Change, Action::Defer),
        ),
        (
            "restore",
            own_change(Value::Restore(PathBuf::from("u0")), SHOWN_OTHER),
            b.clone(),
            op(Kind::Change, native("u0")),
        ),
        (
            "fallback",
            own_change(Value::Fallback(BLUE), SHOWN_OTHER),
            b.clone(),
            op(Kind::Change, Action::Defer),
        ),
        (
            "re-show",
            e(pic("x", Fit::Fit, GREY), Role::Reshow, true, false, SHOWN_OTHER),
            b.clone(),
            op(Kind::Reshow, Action::Defer),
        ),
        (
            "a display without a picture",
            own_change(pic("x", Fit::Fit, GREY), SHOWN_OTHER),
            held(pic("u", Fit::Fit, GREY), Reading::Nothing),
            op(Kind::Change, Action::Defer),
        ),
    ];
    for (label, a, b, operation) in cases {
        assert_eq!(
            decide(&input(&[("A", a), ("B", b)], actual)),
            plan(None, None, None, &[("A", operation)]),
            "{label}"
        );
    }
}

#[test]
fn span_is_left_before_drawn_outputs() {
    let actual = look(Fit::Span, BLUE);
    assert_eq!(
        decide(&input(
            &[
                ("A", own_change(Value::Color(RED), SHOWN_OTHER)),
                ("B", follower_change(Value::Color(GREY), SHOWN_OTHER)),
            ],
            actual,
        )),
        plan(
            Some(Fit::Fill),
            None,
            None,
            &[
                ("A", op(Kind::Change, draw_color(RED))),
                ("B", op(Kind::Change, draw_color(GREY))),
            ],
        )
    );
    assert_eq!(
        decide(&input(
            &[
                ("A", follower_change(pic("p", Fit::Fit, GREY), SHOWN_OTHER)),
                ("B", own_change(Value::Color(RED), SHOWN_OTHER)),
            ],
            actual,
        )),
        plan(
            Some(Fit::Fit),
            Some(GREY),
            None,
            &[
                ("A", op(Kind::Change, native("p"))),
                ("B", op(Kind::Change, draw_color(RED))),
            ],
        )
    );
}

#[test]
fn span_look_draws_nothing() {
    assert_eq!(
        decide(&input(
            &[
                ("A", follower_change(pic("p", Fit::Span, GREY), SHOWN_OTHER)),
                ("B", own_change(pic("q", Fit::Fit, GREY), SHOWN_OTHER)),
                (
                    "C",
                    e(
                        pic("p", Fit::Span, GREY),
                        Role::Keep,
                        true,
                        true,
                        Reading::Nothing
                    ),
                ),
            ],
            look(Fit::Center, BLUE),
        )),
        plan(
            Some(Fit::Span),
            Some(GREY),
            None,
            &[
                ("A", op(Kind::Change, native("p"))),
                ("B", op(Kind::Change, Action::Defer)),
            ],
        )
    );
}

// ---------------------------------------------------------------------------------------------
// Invariants over random inputs
// ---------------------------------------------------------------------------------------------

const FITS: [Fit; 6] = [
    Fit::Fill,
    Fit::Fit,
    Fit::Stretch,
    Fit::Tile,
    Fit::Center,
    Fit::Span,
];
const COLORS: [Color; 3] = [GREY, RED, BLUE];
const PATHS: [&str; 3] = ["p", "q", "r"];
const KEYS: [&str; 4] = ["A", "B", "C", "D"];

/// Raw choices of one display: held, value kind, path, fit, color, hdr, role, same path, follower,
/// reading.
type Seed = (bool, u8, usize, usize, usize, bool, u8, bool, bool, u8);

fn entry_of(seed: Seed) -> Entry {
    let (is_held, kind, path, fit, color, is_hdr, role, same, follower, reading) = seed;
    let picture = Value::Picture {
        path: PathBuf::from(PATHS[path]),
        look: look(FITS[fit], COLORS[color]),
        hdr: is_hdr,
    };
    let reading = match reading {
        0 => Reading::Nothing,
        1 => Reading::Drawn,
        2 => SHOWN_OTHER,
        _ => SHOWN_LAST,
    };
    if is_held {
        let value = match kind % 4 {
            0 => picture,
            1 => Value::Color(COLORS[color]),
            2 => Value::Own,
            _ => Value::Unknown,
        };
        return Entry {
            value,
            role: Role::Keep,
            target: false,
            follower,
            same_path: false,
            reading,
        };
    }
    let value = match kind % 5 {
        0 => picture,
        1 => Value::Color(COLORS[color]),
        2 => Value::Restore(PathBuf::from(PATHS[path])),
        3 => Value::Fallback(COLORS[color]),
        _ => Value::Own,
    };
    let role = match role {
        0 => Role::Change,
        1 => Role::Reshow,
        _ => Role::Keep,
    };
    let same_path = same && role == Role::Change && matches!(value, Value::Picture { .. });
    Entry {
        value,
        role,
        target: true,
        follower,
        same_path,
        reading,
    }
}

fn is_setter(action: &Action) -> bool {
    matches!(
        action,
        Action::Native(_) | Action::NativeActualLook(_) | Action::Draw(_)
    )
}

fn check_invariants(input: &Input, plan: &Plan) -> Result<(), String> {
    let actual = input.actual;
    let entry = |display: &DisplayKey| {
        input
            .displays
            .get(display)
            .ok_or(format!("an operation for an unknown display {display:?}"))
    };
    for (display, operation) in &plan.operations {
        let entry = entry(display)?;
        // a. HDR pictures are never drawn.
        if let (Value::Picture { hdr: true, .. }, Action::Draw(Drawn::Picture { .. })) =
            (&entry.value, &operation.action)
        {
            return Err(format!("a: HDR drawn on {display:?}"));
        }
        match operation.kind {
            // b. Preservations cover displays without a picture with Windows' color.
            Kind::Preserve => {
                if entry.reading != Reading::Nothing
                    || operation.action != Action::Draw(Drawn::Color(actual.color))
                {
                    return Err(format!("b: preservation {operation:?} on {display:?}"));
                }
            }
            // c. Changes and re-shows show the display's own value.
            Kind::Change | Kind::Reshow => {
                let fits = match (&operation.action, &entry.value) {
                    (Action::Native(p), Value::Picture { path, .. }) => p == path,
                    (Action::Native(p), Value::Restore(path)) => p == path,
                    (Action::NativeActualLook(p), Value::Picture { path, .. }) => p == path,
                    (
                        Action::Draw(Drawn::Picture { path, fit, fill }),
                        Value::Picture { path: p, look: l, .. },
                    ) => path == p && *fit == l.fit && *fill == l.color,
                    (Action::Draw(Drawn::Color(c)), Value::Color(v) | Value::Fallback(v)) => c == v,
                    (Action::Clear, Value::Color(_)) => true,
                    (Action::Defer, _) => true,
                    _ => false,
                };
                if !fits {
                    return Err(format!("c: {operation:?} for {:?} on {display:?}", entry.value));
                }
            }
        }
    }
    // d. A native non-HDR picture matches the look Windows ends with.
    let effect = look(plan.fit.unwrap_or(actual.fit), plan.color.unwrap_or(actual.color));
    for (display, operation) in &plan.operations {
        let entry = entry(display)?;
        if let (
            Action::Native(_),
            Value::Picture {
                look: l, hdr: false, ..
            },
        ) = (&operation.action, &entry.value)
            && !looks_match(*l, effect)
        {
            return Err(format!(
                "d: {display:?} native in {l:?}, Windows ends with {effect:?}"
            ));
        }
    }
    // e. Once anything is set, every display without a picture gets a picture of its own.
    let any_setter = plan
        .operations
        .values()
        .any(|operation| is_setter(&operation.action));
    if any_setter && plan.fit != Some(Fit::Span) {
        for (display, entry) in &input.displays {
            if entry.reading == Reading::Nothing {
                let covered = plan
                    .operations
                    .get(display)
                    .is_some_and(|operation| is_setter(&operation.action));
                if !covered {
                    return Err(format!("e: {display:?} without a picture is left bare"));
                }
            }
        }
    }
    // f. A held display keeps Windows' look.
    if input.displays.values().any(|entry| !entry.target)
        && (plan.fit.is_some() || plan.color.is_some() || plan.native_color.is_some())
    {
        return Err("f: a look set while a display is held".to_string());
    }
    // g. Nothing is drawn under a Span look.
    if plan.fit.unwrap_or(actual.fit) == Fit::Span
        && plan
            .operations
            .values()
            .any(|operation| matches!(operation.action, Action::Draw(_)))
    {
        return Err("g: a drawing under a Span look".to_string());
    }
    // h. Every change and re-show with a value has an operation.
    for (display, entry) in &input.displays {
        if matches!(entry.role, Role::Change | Role::Reshow)
            && !matches!(entry.value, Value::Own | Value::Unknown)
            && !plan.operations.contains_key(display)
        {
            return Err(format!("h: no operation for {display:?}"));
        }
    }
    Ok(())
}

#[test]
fn decisions_hold_their_invariants() {
    use proptest::prelude::*;
    use proptest::test_runner::{Config, TestRunner};
    let seed = (
        any::<bool>(),
        0..5u8,
        0..PATHS.len(),
        0..FITS.len(),
        0..COLORS.len(),
        any::<bool>(),
        0..3u8,
        any::<bool>(),
        any::<bool>(),
        0..4u8,
    );
    let strategy = (
        proptest::collection::vec(seed, 1..=4),
        0..FITS.len(),
        0..COLORS.len(),
    );
    let mut runner = TestRunner::new(Config {
        cases: 256,
        failure_persistence: None,
        ..Config::default()
    });
    runner
        .run(&strategy, |(seeds, fit, color)| {
            let displays: BTreeMap<DisplayKey, Entry> = seeds
                .into_iter()
                .zip(KEYS)
                .map(|(seed, name)| (key(name), entry_of(seed)))
                .collect();
            let input = Input {
                displays,
                actual: look(FITS[fit], COLORS[color]),
            };
            let plan = decide(&input);
            check_invariants(&input, &plan)
                .map_err(|e| TestCaseError::fail(format!("{e}\ninput {input:?}\nplan {plan:?}")))
        })
        .unwrap();
}
