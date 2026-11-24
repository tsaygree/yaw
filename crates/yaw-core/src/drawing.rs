//! The geometry of a drawn picture and the per-display decision of a message (DESIGN.md §5.3).
//!
//! Windows has one fit and one empty-space color for every display. A display whose look differs is
//! drawn: YAW lays the picture out at the display's size here and the platform layer paints it. The
//! decision says, per display, whether its value is set natively, drawn, cleared to Windows' color,
//! re-shown, preserved or deferred, and when Windows' fit and color are set. No I/O; all arithmetic is
//! checked or done in u64, without panics or indexing.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::appearance::{Color, Fit};
use crate::interfaces::Drawn;
use crate::state::DisplayKey;

/// A size in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

/// A rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Copy `source` of the (oriented) picture, scaled to `target`'s size, to `target`; with `tile`, repeat it across
/// the display from (0, 0) with `target`'s size as the step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub source: Rect,
    pub target: Rect,
    pub tile: bool,
}

/// A picture's fit and empty-space color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub fit: Fit,
    pub color: Color,
}

/// `n / d` rounded half up, at least 1, as u32 (saturating).
fn round(n: u64, d: u64) -> u32 {
    let value = n.saturating_add(d / 2).checked_div(d).unwrap_or(0).max(1);
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// `(outer - inner) / 2`, rounded down.
fn offset(outer: u32, inner: u32) -> u32 {
    outer.saturating_sub(inner) / 2
}

/// Where a picture of size `picture` goes on a display of size `display` with `fit`. Span and empty sizes are
/// never drawn (None).
pub fn layout(fit: Fit, picture: Size, display: Size) -> Option<Layout> {
    let (pw, ph, dw, dh) = (picture.width, picture.height, display.width, display.height);
    if pw == 0 || ph == 0 || dw == 0 || dh == 0 || fit == Fit::Span {
        return None;
    }
    let whole_picture = Rect {
        x: 0,
        y: 0,
        width: pw,
        height: ph,
    };
    let whole_display = Rect {
        x: 0,
        y: 0,
        width: dw,
        height: dh,
    };
    let (pw64, ph64, dw64, dh64) = (u64::from(pw), u64::from(ph), u64::from(dw), u64::from(dh));
    let wide = pw64.saturating_mul(dh64);
    let tall = ph64.saturating_mul(dw64);
    let result = match fit {
        Fit::Fill => {
            let source = if wide > tall {
                let cw = round(ph64.saturating_mul(dw64), dh64).min(pw);
                Rect {
                    x: offset(pw, cw),
                    y: 0,
                    width: cw,
                    height: ph,
                }
            } else if wide < tall {
                let ch = round(pw64.saturating_mul(dh64), dw64).min(ph);
                Rect {
                    x: 0,
                    y: offset(ph, ch),
                    width: pw,
                    height: ch,
                }
            } else {
                whole_picture
            };
            Layout {
                source,
                target: whole_display,
                tile: false,
            }
        }
        Fit::Fit => {
            let target = if wide >= tall {
                let th = round(ph64.saturating_mul(dw64), pw64).min(dh);
                Rect {
                    x: 0,
                    y: offset(dh, th),
                    width: dw,
                    height: th,
                }
            } else {
                let tw = round(pw64.saturating_mul(dh64), ph64).min(dw);
                Rect {
                    x: offset(dw, tw),
                    y: 0,
                    width: tw,
                    height: dh,
                }
            };
            Layout {
                source: whole_picture,
                target,
                tile: false,
            }
        }
        Fit::Stretch => Layout {
            source: whole_picture,
            target: whole_display,
            tile: false,
        },
        Fit::Center => {
            // Per axis: (source offset, target offset, length).
            let axis = |p: u32, d: u32| {
                if p > d {
                    (offset(p, d), 0, d)
                } else {
                    (0, offset(d, p), p)
                }
            };
            let (sx, tx, w) = axis(pw, dw);
            let (sy, ty, h) = axis(ph, dh);
            Layout {
                source: Rect {
                    x: sx,
                    y: sy,
                    width: w,
                    height: h,
                },
                target: Rect {
                    x: tx,
                    y: ty,
                    width: w,
                    height: h,
                },
                tile: false,
            }
        }
        Fit::Tile => {
            let rect = Rect {
                x: 0,
                y: 0,
                width: pw.min(dw),
                height: ph.min(dh),
            };
            Layout {
                source: rect,
                target: rect,
                tile: true,
            }
        }
        Fit::Span => return None,
    };
    Some(result)
}

/// The rectangle `source` of a picture as displayed (`shown` is its size after its EXIF `orientation`), in the
/// file's stored pixels. Orientations outside 1..=8 count as 1.
pub fn stored(source: Rect, shown: Size, orientation: u16) -> Rect {
    let swap = matches!(orientation, 5..=8);
    // The stored size.
    let (w, h) = if swap {
        (shown.height, shown.width)
    } else {
        (shown.width, shown.height)
    };
    let last_x = source.x.saturating_add(source.width.saturating_sub(1));
    let last_y = source.y.saturating_add(source.height.saturating_sub(1));
    let flip_w = |v: u32| w.saturating_sub(1).saturating_sub(v);
    let flip_h = |v: u32| h.saturating_sub(1).saturating_sub(v);
    // A shown pixel (x', y') is this stored pixel.
    let map = |x: u32, y: u32| match orientation {
        2 => (flip_w(x), y),
        3 => (flip_w(x), flip_h(y)),
        4 => (x, flip_h(y)),
        5 => (y, x),
        6 => (y, flip_h(x)),
        7 => (flip_w(y), flip_h(x)),
        8 => (flip_w(y), x),
        _ => (x, y),
    };
    let (ax, ay) = map(source.x, source.y);
    let (bx, by) = map(last_x, last_y);
    let (width, height) = if swap {
        (source.height, source.width)
    } else {
        (source.width, source.height)
    };
    Rect {
        x: ax.min(bx),
        y: ay.min(by),
        width,
        height,
    }
}

/// Whether two looks show a picture the same way: the empty-space color matters only for Fit and Center.
pub fn looks_match(a: Look, b: Look) -> bool {
    a.fit == b.fit && (a.color == b.color || !matches!(a.fit, Fit::Fit | Fit::Center))
}

/// What a connected display should show in this message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// A YAW picture with its effective look; `hdr` by extension or by this message's header check.
    Picture { path: PathBuf, look: Look, hdr: bool },
    /// A YAW color.
    Color(Color),
    /// A restored user picture (mixed "Don't change"); always native.
    Restore(PathBuf),
    /// A "Don't change" display that can't show its picture: the snapshot's saved color, drawn.
    Fallback(Color),
    /// "Don't change" with nothing to do (finished, untouched, or pending with its fallback shown).
    Own,
    /// A held display without a finished last-applied value.
    Unknown,
}

/// Why a display is in this message's work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Change,
    Reshow,
    Keep,
}

/// What a display shows now, as read in this message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// The display shows no picture (Windows' color).
    Nothing,
    /// One of YAW's drawn files.
    Drawn,
    /// Another picture; `last_applied` when it is the path of this display's last-applied YAW picture.
    Picture { last_applied: bool },
}

/// One connected display in the decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub value: Value,
    pub role: Role,
    /// A target (has a desired value this message); false = held.
    pub target: bool,
    /// Follows the theme's shared settings (lead order).
    pub follower: bool,
    /// A changed picture whose path equals its last-applied path (a look-only change).
    pub same_path: bool,
    pub reading: Reading,
}

/// Every connected display and Windows' look as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub displays: BTreeMap<DisplayKey, Entry>,
    pub actual: Look,
}

/// How a display's operation is carried out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// SetPicture of this file (a YAW picture or a restored one).
    Native(PathBuf),
    /// SetPicture of this file, finished with the actual look (cpu's held path rule).
    NativeActualLook(PathBuf),
    /// Draw this, then SetPicture the drawn file.
    Draw(Drawn),
    /// The native color path: ClearPicture (SetColor follows when `Plan::native_color` is Some).
    Clear,
    /// No call, no mark, no state change.
    Defer,
}

/// Why a display has an operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Change,
    Reshow,
    Preserve,
}

/// One display's operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    pub kind: Kind,
    pub action: Action,
}

/// The decision of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// SetFit first: the lead look's fit, or Fill before drawn outputs while the actual fit is Span.
    pub fit: Option<Fit>,
    /// SetColor after the drawn colors: the lead look's color.
    pub color: Option<Color>,
    /// SetColor after the clears of the native color path.
    pub native_color: Option<Color>,
    pub operations: BTreeMap<DisplayKey, Operation>,
}

fn is_setter(action: &Action) -> bool {
    matches!(action, Action::Native(_) | Action::NativeActualLook(_))
}

fn is_output(action: &Action) -> bool {
    matches!(
        action,
        Action::Native(_) | Action::NativeActualLook(_) | Action::Draw(_)
    )
}

fn drawn_picture(path: &std::path::Path, look: Look) -> Drawn {
    Drawn::Picture {
        path: path.to_path_buf(),
        fit: look.fit,
        fill: look.color,
    }
}

/// Decide every display's operation and Windows' look for one message (DESIGN.md §5.3).
pub fn decide(input: &Input) -> Plan {
    let actual = input.actual;
    let held = input.displays.values().any(|e| !e.target);
    let barrier = held && actual.fit == Fit::Span;

    // The lead look: followers first, then HDR pictures, then any picture.
    let pictures = || {
        input
            .displays
            .values()
            .filter(|e| e.target)
            .filter_map(|e| match &e.value {
                Value::Picture { look, hdr, .. } => Some((e.follower, *hdr, *look)),
                _ => None,
            })
    };
    let lead = if held {
        None
    } else {
        pictures()
            .find(|(follower, _, _)| *follower)
            .or_else(|| pictures().find(|(_, hdr, _)| *hdr))
            .or_else(|| pictures().next())
            .map(|(_, _, look)| look)
    };
    let effect = lead.unwrap_or(actual);

    let mut colors = input.displays.values().map(|e| match e.value {
        Value::Color(c) => Some(c),
        _ => None,
    });
    let first = colors.next().flatten();
    let common = first.filter(|c| colors.all(|v| v == Some(*c)));
    let native_colors = common.is_some_and(|c| !held || actual.color == c);

    let mut operations = BTreeMap::new();
    for (d, e) in &input.displays {
        let kind = match e.role {
            Role::Change => Kind::Change,
            Role::Reshow => Kind::Reshow,
            Role::Keep => continue,
        };
        let action = match &e.value {
            Value::Picture { path, look, hdr } => {
                if barrier || (held && *hdr) {
                    if e.same_path {
                        Action::Defer
                    } else if looks_match(*look, actual) {
                        Action::Native(path.clone())
                    } else {
                        Action::NativeActualLook(path.clone())
                    }
                } else if held {
                    if looks_match(*look, actual) {
                        Action::Native(path.clone())
                    } else {
                        Action::Draw(drawn_picture(path, *look))
                    }
                } else if *hdr || looks_match(*look, effect) {
                    Action::Native(path.clone())
                } else {
                    Action::Draw(drawn_picture(path, *look))
                }
            }
            Value::Color(c) => {
                if native_colors {
                    Action::Clear
                } else if barrier {
                    Action::Defer
                } else {
                    Action::Draw(Drawn::Color(*c))
                }
            }
            Value::Restore(p) => Action::Native(p.clone()),
            Value::Fallback(c) => {
                if barrier {
                    Action::Defer
                } else {
                    Action::Draw(Drawn::Color(*c))
                }
            }
            Value::Own | Value::Unknown => continue,
        };
        let action = if barrier && kind == Kind::Reshow {
            Action::Defer
        } else {
            action
        };
        operations.insert(d.clone(), Operation { kind, action });
    }

    // Windows' look follows the lead when a picture is set natively.
    let mut fit = None;
    let mut color = None;
    if !held
        && let Some(lead) = lead
        && operations.values().any(|o| matches!(o.action, Action::Native(_)))
    {
        fit = Some(lead.fit);
        color = Some(lead.color);
    }

    // Rule d: a look change redraws native pictures shown with the old look.
    if let (Some(f), Some(c)) = (fit, color) {
        let set = Look { fit: f, color: c };
        if set != actual {
            for (d, e) in &input.displays {
                if e.role != Role::Keep || !e.target || e.reading != (Reading::Picture { last_applied: true })
                {
                    continue;
                }
                if let Value::Picture {
                    path,
                    look,
                    hdr: false,
                } = &e.value
                    && !looks_match(*look, set)
                {
                    operations.insert(
                        d.clone(),
                        Operation {
                            kind: Kind::Reshow,
                            action: Action::Draw(drawn_picture(path, *look)),
                        },
                    );
                }
            }
        }
    }

    // A Span look draws nothing.
    if fit == Some(Fit::Span) {
        for o in operations.values_mut() {
            if matches!(o.action, Action::Draw(_)) {
                o.action = Action::Defer;
            }
        }
    }

    // Preservation: a display showing Windows' color keeps that color, drawn, when anything is set.
    if !barrier && fit != Some(Fit::Span) && operations.values().any(|o| is_output(&o.action)) {
        for (d, e) in &input.displays {
            if e.reading != Reading::Nothing {
                continue;
            }
            let free = operations.get(d).is_none_or(|o| o.action == Action::Defer);
            if free {
                operations.insert(
                    d.clone(),
                    Operation {
                        kind: Kind::Preserve,
                        action: Action::Draw(Drawn::Color(actual.color)),
                    },
                );
            }
        }
    }

    // Under the barrier a picture is set only while no display shows Windows' color without its own setter.
    if barrier && operations.values().any(|o| is_setter(&o.action)) {
        let uncovered = input.displays.iter().any(|(d, e)| {
            e.reading == Reading::Nothing && !operations.get(d).is_some_and(|o| is_setter(&o.action))
        });
        if uncovered {
            for o in operations.values_mut() {
                if is_setter(&o.action) {
                    o.action = Action::Defer;
                }
            }
        }
    }

    // Span is left before drawn outputs.
    if fit.is_none()
        && !held
        && actual.fit == Fit::Span
        && operations.values().any(|o| matches!(o.action, Action::Draw(_)))
    {
        fit = Some(Fit::Fill);
    }

    let native_color = if native_colors && !held && operations.values().any(|o| o.action == Action::Clear) {
        common
    } else {
        None
    };

    Plan {
        fit,
        color,
        native_color,
        operations,
    }
}
