//! Versioned configuration and its pure, per-setting recovery reader (DESIGN.md §7).

use std::{collections::BTreeMap, fmt, path::PathBuf, str::FromStr};

use jiff::civil::Time;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};
use ts_rs::TS;

use crate::appearance::{Color, Fit, Theme};
use crate::state::DisplayKey;

pub const CONFIG_VERSION: u64 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub start_with_windows: bool,
    pub schedule: Schedule,
    pub light: ThemeSettings,
    pub dark: ThemeSettings,
    pub displays: BTreeMap<DisplayKey, DisplaySettings>,
    pub recent_colors: Vec<Color>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub light_start: TimeOfDay,
    pub dark_start: TimeOfDay,
}

/// A civil time at minute precision; construction enforces the valid clock range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, TS)]
#[ts(type = "string")]
pub struct TimeOfDay(Time);

impl TimeOfDay {
    pub fn new(hour: u8, minute: u8) -> Option<Self> {
        let hour = i8::try_from(hour).ok()?;
        let minute = i8::try_from(minute).ok()?;
        Time::new(hour, minute, 0, 0).ok().map(Self)
    }

    pub fn hour(self) -> u8 {
        self.0.hour().unsigned_abs()
    }

    pub fn minute(self) -> u8 {
        self.0.minute().unsigned_abs()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseTimeOfDayError;

impl fmt::Display for ParseTimeOfDayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected a time of the form HH:MM")
    }
}

impl std::error::Error for ParseTimeOfDayError {}

impl FromStr for TimeOfDay {
    type Err = ParseTimeOfDayError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let [h1, h2, b':', m1, m2] = text.as_bytes() else {
            return Err(ParseTimeOfDayError);
        };
        if ![h1, h2, m1, m2].iter().all(|b| b.is_ascii_digit()) {
            return Err(ParseTimeOfDayError);
        }
        Self::new((h1 - b'0') * 10 + h2 - b'0', (m1 - b'0') * 10 + m2 - b'0').ok_or(ParseTimeOfDayError)
    }
}

impl fmt::Display for TimeOfDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour(), self.minute())
    }
}

impl Serialize for TimeOfDay {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSettings {
    pub background: Background,
    pub spread: SlideshowSpread,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SlideshowSpread {
    pub picture_slideshow: Spread,
    pub color_slideshow: Spread,
}

impl Default for SlideshowSpread {
    fn default() -> Self {
        Self {
            picture_slideshow: Spread::Different,
            color_slideshow: Spread::Same,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Spread {
    Same,
    Different,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DisplaySettings {
    pub name: Option<String>,
    pub light: Option<DisplayTheme>,
    pub dark: Option<DisplayTheme>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DisplayTheme {
    pub background: Background,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Background {
    pub source: Source,
    pub mode: Mode,
    pub picture: Picture,
    pub picture_slideshow: PictureSlideshow,
    pub color: SingleColor,
    pub color_slideshow: ColorSlideshow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    None,
    Picture,
    Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Single,
    Slideshow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Picture {
    pub path: Option<PathBuf>,
    pub fit: Fit,
    pub fill: Color,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PictureSlideshow {
    pub folder: Option<PathBuf>,
    pub include_subfolders: bool,
    pub interval_minutes: Interval,
    pub shuffle: bool,
    pub fit: Fit,
    pub fill: Color,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SingleColor {
    pub value: Color,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorSlideshow {
    pub colors: Vec<Color>,
    pub interval_minutes: Interval,
    pub shuffle: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(transparent)]
#[ts(type = "number")]
pub struct Interval(u16);

impl Interval {
    pub fn new(minutes: u32) -> Option<Self> {
        if (1..=1440).contains(&minutes) {
            u16::try_from(minutes).ok().map(Self)
        } else {
            None
        }
    }

    pub fn minutes(self) -> u16 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedConfig {
    pub config: Config,
    pub outcome: LoadOutcome,
    pub problems: Vec<ConfigProblem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadOutcome {
    Loaded,
    FirstRun,
    SetAside(SetAsideReason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetAsideReason {
    Unreadable,
    Newer { version: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigProblem {
    pub pointer: String,
    pub kind: ConfigProblemKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigProblemKind {
    Invalid,
    SameStartTimes,
    DarkBeforeLight,
}

impl Schedule {
    /// Whether Light starts earlier in the day than Dark (§6.1). Loading and `setSchedule` accept no
    /// other schedule.
    pub fn light_first(&self) -> bool {
        self.light_start < self.dark_start
    }
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            light_start: TimeOfDay(Time::constant(7, 0, 0, 0)),
            dark_start: TimeOfDay(Time::constant(19, 0, 0, 0)),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            start_with_windows: true,
            schedule: Schedule::default(),
            light: ThemeSettings::defaults(Theme::Light),
            dark: ThemeSettings::defaults(Theme::Dark),
            displays: BTreeMap::new(),
            recent_colors: Vec::new(),
        }
    }
}

impl ThemeSettings {
    pub fn defaults(theme: Theme) -> Self {
        Self {
            background: Background::defaults(theme),
            spread: SlideshowSpread::default(),
        }
    }
}

impl Background {
    pub fn defaults(theme: Theme) -> Self {
        let fill = match theme {
            Theme::Light => Color::WHITE,
            Theme::Dark => Color::BLACK,
        };
        Self {
            source: Source::None,
            mode: Mode::Single,
            picture: Picture {
                path: None,
                fit: Fit::Fill,
                fill,
            },
            picture_slideshow: PictureSlideshow {
                folder: None,
                include_subfolders: false,
                interval_minutes: Interval(5),
                shuffle: false,
                fit: Fit::Fill,
                fill,
            },
            color: SingleColor { value: fill },
            color_slideshow: ColorSlideshow {
                colors: Vec::new(),
                interval_minutes: Interval(5),
                shuffle: false,
            },
        }
    }
}

impl Config {
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        #[derive(Serialize)]
        struct Versioned<'a> {
            version: u64,
            #[serde(flatten)]
            config: &'a Config,
        }
        let mut text = serde_json::to_string_pretty(&Versioned {
            version: CONFIG_VERSION,
            config: self,
        })?;
        text.push('\n');
        Ok(text)
    }

    pub fn load(file: Option<&[u8]>) -> LoadedConfig {
        let Some(bytes) = file else {
            return LoadedConfig::defaults(LoadOutcome::FirstRun);
        };
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let root = serde_json::from_slice::<Value>(bytes);
        let Ok(Value::Object(mut object)) = root else {
            return LoadedConfig::defaults(LoadOutcome::SetAside(SetAsideReason::Unreadable));
        };
        match dispatch_version(&mut object) {
            Ok(()) => read_v2(&object),
            Err(reason) => LoadedConfig::defaults(LoadOutcome::SetAside(reason)),
        }
    }
}

impl LoadedConfig {
    fn defaults(outcome: LoadOutcome) -> Self {
        Self {
            config: Config::default(),
            outcome,
            problems: Vec::new(),
        }
    }
}

/// The single version/migration boundary, before any per-setting validation.
fn dispatch_version(object: &mut Map<String, Value>) -> Result<(), SetAsideReason> {
    match object.get("version").and_then(Value::as_u64) {
        Some(CONFIG_VERSION) => Ok(()),
        Some(1) => {
            migrate_v1(object);
            Ok(())
        }
        Some(version) if version > CONFIG_VERSION => Err(SetAsideReason::Newer { version }),
        _ => Err(SetAsideReason::Unreadable),
    }
}

/// Discard only fields that were unknown in v1, before applying v2 defaults.
fn migrate_v1(object: &mut Map<String, Value>) {
    object.remove("displays");
    for key in ["light", "dark"] {
        if let Some(theme) = object.get_mut(key).and_then(Value::as_object_mut) {
            theme.remove("spread");
        }
    }
}

/// A schema-positioned reader: missing values quietly preserve the supplied default.
/// Invalid containers stop traversal, so only the parent receives a problem.
struct Reader<'a> {
    object: &'a Map<String, Value>,
    pointer: String,
    problems: &'a mut Vec<ConfigProblem>,
}

impl Reader<'_> {
    fn field<T>(&mut self, key: &str, default: T, parse: impl FnOnce(&Value) -> Option<T>) -> T {
        let Some(value) = self.object.get(key) else {
            return default;
        };
        match parse(value) {
            Some(value) => value,
            None => {
                self.invalid(key);
                default
            }
        }
    }

    fn leaf<T: serde::de::DeserializeOwned>(&mut self, key: &str, default: T) -> T {
        self.field(key, default, |v| serde_json::from_value(v.clone()).ok())
    }

    fn container<T>(&mut self, key: &str, default: T, read: impl FnOnce(&mut Reader<'_>, T) -> T) -> T {
        let Some(value) = self.object.get(key) else {
            return default;
        };
        let Some(object) = value.as_object() else {
            self.invalid(key);
            return default;
        };
        read(
            &mut Reader {
                object,
                pointer: format!("{}/{key}", self.pointer),
                problems: self.problems,
            },
            default,
        )
    }

    fn invalid(&mut self, key: &str) {
        self.problems.push(ConfigProblem {
            pointer: format!("{}/{key}", self.pointer),
            kind: ConfigProblemKind::Invalid,
        });
    }

    fn colors(&mut self, key: &str) -> Vec<Color> {
        let Some(value) = self.object.get(key) else {
            return Vec::new();
        };
        let Some(items) = value.as_array() else {
            self.invalid(key);
            return Vec::new();
        };
        let mut colors = Vec::new();
        for (index, value) in items.iter().enumerate() {
            match value.as_str().and_then(|text| text.parse().ok()) {
                Some(color) => colors.push(color),
                None => self.invalid(&format!("{key}/{index}")),
            }
        }
        colors
    }

    fn path(&mut self, key: &str, default: Option<PathBuf>) -> Option<PathBuf> {
        self.field(key, default, |value| match value {
            Value::Null => Some(None),
            Value::String(text) if !text.is_empty() => Some(Some(PathBuf::from(text))),
            _ => None,
        })
    }

    fn interval(&mut self, default: Interval) -> Interval {
        self.field("intervalMinutes", default, |value| {
            value
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .and_then(Interval::new)
        })
    }
}

fn read_v2(object: &Map<String, Value>) -> LoadedConfig {
    let defaults = Config::default();
    let mut problems = Vec::new();
    let mut reader = Reader {
        object,
        pointer: String::new(),
        problems: &mut problems,
    };
    let config = Config {
        start_with_windows: reader.leaf("startWithWindows", defaults.start_with_windows),
        schedule: reader.container("schedule", defaults.schedule, read_schedule),
        light: reader.container("light", defaults.light, read_theme),
        dark: reader.container("dark", defaults.dark, read_theme),
        displays: reader.container("displays", defaults.displays, read_displays),
        recent_colors: reader.colors("recentColors"),
    };
    LoadedConfig {
        config,
        outcome: LoadOutcome::Loaded,
        problems,
    }
}

fn read_schedule(reader: &mut Reader<'_>, defaults: Schedule) -> Schedule {
    let mut schedule = Schedule {
        light_start: reader.field("lightStart", defaults.light_start, parse_time),
        dark_start: reader.field("darkStart", defaults.dark_start, parse_time),
    };
    let kind = if schedule.light_start == schedule.dark_start {
        Some(ConfigProblemKind::SameStartTimes)
    } else if !schedule.light_first() {
        Some(ConfigProblemKind::DarkBeforeLight)
    } else {
        None
    };
    if let Some(kind) = kind {
        schedule = defaults;
        reader.problems.push(ConfigProblem {
            pointer: reader.pointer.clone(),
            kind,
        });
    }
    schedule
}

fn parse_time(value: &Value) -> Option<TimeOfDay> {
    value.as_str()?.parse().ok()
}

fn read_theme(reader: &mut Reader<'_>, defaults: ThemeSettings) -> ThemeSettings {
    ThemeSettings {
        background: reader.container("background", defaults.background, read_background),
        spread: reader.container("spread", defaults.spread, |r, d| SlideshowSpread {
            picture_slideshow: r.leaf("pictureSlideshow", d.picture_slideshow),
            color_slideshow: r.leaf("colorSlideshow", d.color_slideshow),
        }),
    }
}

fn read_displays(
    reader: &mut Reader<'_>,
    mut displays: BTreeMap<DisplayKey, DisplaySettings>,
) -> BTreeMap<DisplayKey, DisplaySettings> {
    for (key, value) in reader.object {
        let escaped = key.replace('~', "~0").replace('/', "~1");
        let Some(object) = value.as_object().filter(|_| !key.is_empty()) else {
            reader.invalid(&escaped);
            continue;
        };
        let mut entry = Reader {
            object,
            pointer: format!("{}/{escaped}", reader.pointer),
            problems: reader.problems,
        };
        let settings = DisplaySettings {
            name: entry.field("name", None, |value| match value {
                Value::Null => Some(None),
                Value::String(text) if !text.is_empty() => Some(Some(text.clone())),
                _ => None,
            }),
            light: read_display_theme(&mut entry, "light", Theme::Light),
            dark: read_display_theme(&mut entry, "dark", Theme::Dark),
        };
        displays.insert(DisplayKey(key.clone()), settings);
    }
    displays
}

fn read_display_theme(reader: &mut Reader<'_>, key: &str, theme: Theme) -> Option<DisplayTheme> {
    if reader.object.get(key).is_none_or(Value::is_null) {
        return None;
    }
    reader.container(key, None, |r, _| {
        Some(DisplayTheme {
            background: r.container("background", Background::defaults(theme), read_background),
        })
    })
}

fn read_background(reader: &mut Reader<'_>, defaults: Background) -> Background {
    Background {
        source: reader.leaf("source", defaults.source),
        mode: reader.leaf("mode", defaults.mode),
        picture: reader.container("picture", defaults.picture, read_picture),
        picture_slideshow: reader.container(
            "pictureSlideshow",
            defaults.picture_slideshow,
            read_picture_slideshow,
        ),
        color: reader.container("color", defaults.color, |r, d| SingleColor {
            value: r.leaf("value", d.value),
        }),
        color_slideshow: reader.container("colorSlideshow", defaults.color_slideshow, read_color_slideshow),
    }
}

fn read_picture(reader: &mut Reader<'_>, defaults: Picture) -> Picture {
    Picture {
        path: reader.path("path", defaults.path),
        fit: reader.leaf("fit", defaults.fit),
        fill: reader.leaf("fill", defaults.fill),
    }
}

fn read_picture_slideshow(reader: &mut Reader<'_>, defaults: PictureSlideshow) -> PictureSlideshow {
    PictureSlideshow {
        folder: reader.path("folder", defaults.folder),
        include_subfolders: reader.leaf("includeSubfolders", defaults.include_subfolders),
        interval_minutes: reader.interval(defaults.interval_minutes),
        shuffle: reader.leaf("shuffle", defaults.shuffle),
        fit: reader.leaf("fit", defaults.fit),
        fill: reader.leaf("fill", defaults.fill),
    }
}

fn read_color_slideshow(reader: &mut Reader<'_>, defaults: ColorSlideshow) -> ColorSlideshow {
    ColorSlideshow {
        colors: reader.colors("colors"),
        interval_minutes: reader.interval(defaults.interval_minutes),
        shuffle: reader.leaf("shuffle", defaults.shuffle),
    }
}

impl<'de> Deserialize<'de> for TimeOfDay {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

impl<'de> Deserialize<'de> for Interval {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let minutes = u32::deserialize(deserializer)?;
        Self::new(minutes)
            .ok_or_else(|| serde::de::Error::custom("expected an interval from 1 to 1440 minutes"))
    }
}
