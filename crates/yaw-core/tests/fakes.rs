#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The interfaces the platform layer implements and their fakes (DESIGN.md §4.1, §4.5): the failure
//! labels, one shared call log for every fake, scripted one-shot failures per operation, and the
//! in-memory models of the theme, the wallpaper, the picture folders and the store.
//!
//! The new API is imported inside each test, and named by its full path in helpers, so that this
//! file stands alone. All data is synthetic: display keys are made up, paths are placeholders that
//! are never touched on disk, and file contents are short byte strings.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::state::{DisplayKey, OwnBackground, WindowsRotation};

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_string())
}

fn path(text: &str) -> PathBuf {
    PathBuf::from(text)
}

/// The fake store's stamps: the Unix epoch plus `seconds`.
fn stamp(seconds: i64) -> Timestamp {
    Timestamp::from_second(seconds).unwrap()
}

fn slideshow() -> WindowsRotation {
    WindowsRotation::Slideshow {
        folder: path("C:/pictures/rotation"),
        interval_ms: 60_000,
        shuffle: true,
    }
}

/// Two connected displays with pictures, and Windows' own slideshow running.
fn two_displays() -> OwnBackground {
    let mut pictures = BTreeMap::new();
    pictures.insert(key("display-a"), Some(path("C:/pictures/a.png")));
    pictures.insert(key("display-b"), Some(path("C:/pictures/b.png")));
    OwnBackground {
        pictures,
        fit: Fit::Fill,
        color: Color::rgb(0x10, 0x20, 0x30),
        rotation: Some(slideshow()),
    }
}

/// Every failure cause.
fn all_causes() -> Vec<yaw_core::interfaces::FailureCause> {
    use yaw_core::interfaces::FailureCause;
    vec![
        FailureCause::NotFound,
        FailureCause::AccessDenied,
        FailureCause::Unsupported,
        FailureCause::NotReady,
        FailureCause::Other,
    ]
}

#[test]
fn failure_constructors_preserve_kind_and_cause() {
    use yaw_core::interfaces::{Failure, FailureKind};

    let causes = all_causes();
    for &cause in &causes {
        let short = Failure::short_lived(cause);
        let lasting = Failure::lasting(cause);
        assert_eq!(
            short,
            Failure {
                kind: FailureKind::ShortLived,
                cause
            }
        );
        assert_eq!(
            lasting,
            Failure {
                kind: FailureKind::Lasting,
                cause
            }
        );
        assert_eq!(short.kind, FailureKind::ShortLived);
        assert_eq!(short.cause, cause);
        assert_eq!(lasting.kind, FailureKind::Lasting);
        assert_eq!(lasting.cause, cause);
        assert_ne!(short, lasting, "equality must not discard the kind");
    }
    for (i, &a) in causes.iter().enumerate() {
        for (j, &b) in causes.iter().enumerate() {
            if i != j {
                assert_ne!(Failure::short_lived(a), Failure::short_lived(b));
                assert_ne!(Failure::lasting(a), Failure::lasting(b));
            }
        }
    }
}

#[test]
fn trait_objects_record_all_methods_in_shared_order() {
    use yaw_core::fakes::{Call, CallLog, FakePictureFolder, FakeStore, FakeSystemTheme, FakeWallpaper, Op};
    use yaw_core::interfaces::{PictureFolder, Store, StoreFile, SystemTheme, Wallpaper};

    let log = CallLog::new();
    let mut theme = FakeSystemTheme::new(&log);
    let mut wallpaper = FakeWallpaper::new(&log, two_displays());
    let mut folder = FakePictureFolder::new(&log);
    let files = vec![
        path("C:/pictures/sample.png"),
        path("C:/pictures/nested/deep.png"),
    ];
    folder.put(Path::new("C:/pictures"), files.clone());
    let mut store = FakeStore::new(&log);
    store.put(StoreFile::Config, b"config").unwrap();
    assert!(log.calls().is_empty(), "helpers are not logged");

    let theme: &mut dyn SystemTheme = &mut theme;
    let wallpaper: &mut dyn Wallpaper = &mut wallpaper;
    let folder: &mut dyn PictureFolder = &mut folder;
    let store: &mut dyn Store = &mut store;

    assert_eq!(theme.apply(Theme::Dark), Ok(()));
    assert_eq!(wallpaper.displays(), Ok(vec![key("display-a"), key("display-b")]));
    assert_eq!(folder.scan(Path::new("C:/pictures"), true), Ok(files));
    assert_eq!(store.read(StoreFile::Config), Ok(Some(b"config".to_vec())));
    assert_eq!(wallpaper.current(), Ok(two_displays()));
    assert_eq!(wallpaper.set_fit(Fit::Center), Ok(()));
    assert_eq!(folder.exists(Path::new("C:/pictures/sample.png")), Ok(true));
    assert_eq!(wallpaper.set_color(Color::BLACK), Ok(()));
    assert_eq!(store.write(StoreFile::State, b"state"), Ok(()));
    assert_eq!(
        wallpaper.set_picture(&key("display-a"), Path::new("C:/pictures/sample.png")),
        Ok(())
    );
    assert_eq!(store.modified(StoreFile::State), Ok(Some(stamp(2))));
    assert_eq!(wallpaper.clear_picture(&key("display-b")), Ok(()));
    assert_eq!(wallpaper.start_rotation(&WindowsRotation::Spotlight), Ok(()));
    assert_eq!(store.set_aside_config(), Ok(()));

    let calls = log.calls();
    assert_eq!(
        calls,
        vec![
            Call::ApplyTheme(Theme::Dark),
            Call::Displays,
            Call::Scan {
                folder: path("C:/pictures"),
                subfolders: true
            },
            Call::Read(StoreFile::Config),
            Call::Current,
            Call::SetFit(Fit::Center),
            Call::Exists(path("C:/pictures/sample.png")),
            Call::SetColor(Color::BLACK),
            Call::Write(StoreFile::State),
            Call::SetPicture {
                display: key("display-a"),
                picture: path("C:/pictures/sample.png")
            },
            Call::Modified(StoreFile::State),
            Call::ClearPicture {
                display: key("display-b")
            },
            Call::StartRotation(WindowsRotation::Spotlight),
            Call::SetAsideConfig,
        ]
    );
    assert_eq!(
        calls.iter().map(Call::op).collect::<Vec<_>>(),
        vec![
            Op::ApplyTheme,
            Op::Displays,
            Op::Scan,
            Op::Read,
            Op::Current,
            Op::SetFit,
            Op::Exists,
            Op::SetColor,
            Op::Write,
            Op::SetPicture,
            Op::Modified,
            Op::ClearPicture,
            Op::StartRotation,
            Op::SetAsideConfig,
        ]
    );
}

#[test]
fn call_log_take_clears_calls_but_keeps_scripts() {
    use yaw_core::fakes::{Call, CallLog, FakeStore, FakeSystemTheme, Op};
    use yaw_core::interfaces::{Failure, FailureCause, Store, StoreFile, SystemTheme};

    let log = CallLog::default();
    let other = log.clone();
    let failure = Failure::short_lived(FailureCause::NotReady);
    log.fail_next(Op::Read, failure);
    let mut theme = FakeSystemTheme::new(&log);
    let mut store = FakeStore::new(&log);

    assert_eq!(theme.apply(Theme::Light), Ok(()));
    assert_eq!(other.take(), vec![Call::ApplyTheme(Theme::Light)]);
    assert!(log.calls().is_empty());
    assert!(other.take().is_empty());

    assert_eq!(store.read(StoreFile::Config), Err(failure));
    assert_eq!(log.calls(), vec![Call::Read(StoreFile::Config)]);
    assert_eq!(other.calls(), vec![Call::Read(StoreFile::Config)]);

    let mut snapshot = log.calls();
    snapshot.clear();
    snapshot.push(Call::Displays);
    assert_eq!(log.calls(), vec![Call::Read(StoreFile::Config)]);
    let mut cleared = other.calls();
    cleared.clear();
    assert_eq!(other.calls(), vec![Call::Read(StoreFile::Config)]);
}

#[test]
fn scripted_failures_are_fifo_per_operation() {
    use yaw_core::fakes::{Call, CallLog, FakeStore, FakeSystemTheme, FakeWallpaper, Op};
    use yaw_core::interfaces::{Failure, FailureCause, Store, StoreFile, SystemTheme, Wallpaper};

    let log = CallLog::new();
    let mut theme = FakeSystemTheme::new(&log);
    let mut wallpaper = FakeWallpaper::new(&log, two_displays());
    let mut store = FakeStore::new(&log);
    let first = Failure::short_lived(FailureCause::NotReady);
    let second = Failure::lasting(FailureCause::AccessDenied);
    let fit_failure = Failure::lasting(FailureCause::Unsupported);
    log.fail_next(Op::ApplyTheme, first);
    log.fail_next(Op::ApplyTheme, second);
    log.fail_next(Op::SetFit, fit_failure);

    assert_eq!(store.read(StoreFile::State), Ok(None));

    assert_eq!(theme.apply(Theme::Dark), Err(first));
    assert_eq!(theme.theme(), None);

    assert_eq!(wallpaper.set_fit(Fit::Tile), Err(fit_failure));
    assert_eq!(wallpaper.desktop(), two_displays());

    assert_eq!(theme.apply(Theme::Light), Err(second));
    assert_eq!(theme.theme(), None);

    assert_eq!(theme.apply(Theme::Dark), Ok(()));
    assert_eq!(theme.theme(), Some(Theme::Dark));

    assert_eq!(wallpaper.set_fit(Fit::Tile), Ok(()));
    let expected = OwnBackground {
        fit: Fit::Tile,
        ..two_displays()
    };
    assert_eq!(wallpaper.desktop(), expected);

    assert_eq!(
        log.calls(),
        vec![
            Call::Read(StoreFile::State),
            Call::ApplyTheme(Theme::Dark),
            Call::SetFit(Fit::Tile),
            Call::ApplyTheme(Theme::Light),
            Call::ApplyTheme(Theme::Dark),
            Call::SetFit(Fit::Tile),
        ]
    );
}

/// One set of fakes sharing one log, seeded for the per-operation failure test.
struct Fakes {
    log: yaw_core::fakes::CallLog,
    theme: yaw_core::fakes::FakeSystemTheme,
    wallpaper: yaw_core::fakes::FakeWallpaper,
    folder: yaw_core::fakes::FakePictureFolder,
    store: yaw_core::fakes::FakeStore,
}

/// Everything the fakes expose about their models.
#[derive(Debug, PartialEq)]
struct Model {
    theme: Option<Theme>,
    desktop: OwnBackground,
    all_files: Result<Vec<PathBuf>, yaw_core::interfaces::Failure>,
    direct_files: Result<Vec<PathBuf>, yaw_core::interfaces::Failure>,
    sample_exists: Result<bool, yaw_core::interfaces::Failure>,
    config: Option<Vec<u8>>,
    state: Option<Vec<u8>>,
    config_stamp: Result<Option<Timestamp>, yaw_core::interfaces::Failure>,
    state_stamp: Result<Option<Timestamp>, yaw_core::interfaces::Failure>,
    broken: Option<Vec<u8>>,
}

/// Fresh fakes: theme Light, a two-display desktop with rotation, a known folder, Config and
/// State present (stamps 1 and 2), and an empty log.
fn seeded() -> Fakes {
    use yaw_core::interfaces::{StoreFile, SystemTheme};

    let log = yaw_core::fakes::CallLog::new();
    let mut theme = yaw_core::fakes::FakeSystemTheme::new(&log);
    theme.apply(Theme::Light).unwrap();
    let wallpaper = yaw_core::fakes::FakeWallpaper::new(&log, two_displays());
    let folder = yaw_core::fakes::FakePictureFolder::new(&log);
    folder.put(
        Path::new("C:/pictures"),
        vec![
            path("C:/pictures/sample.png"),
            path("C:/pictures/nested/deep.png"),
        ],
    );
    let store = yaw_core::fakes::FakeStore::new(&log);
    store.put(StoreFile::Config, b"config").unwrap();
    store.put(StoreFile::State, b"state").unwrap();
    log.take();
    Fakes {
        log,
        theme,
        wallpaper,
        folder,
        store,
    }
}

/// Reads the complete model; the read calls it logs are removed again.
fn model(fakes: &mut Fakes) -> Model {
    use yaw_core::interfaces::{PictureFolder, Store, StoreFile};

    let before = fakes.log.take();
    let model = Model {
        theme: fakes.theme.theme(),
        desktop: fakes.wallpaper.desktop(),
        all_files: fakes.folder.scan(Path::new("C:/pictures"), true),
        direct_files: fakes.folder.scan(Path::new("C:/pictures"), false),
        sample_exists: fakes.folder.exists(Path::new("C:/pictures/sample.png")),
        config: fakes.store.content(StoreFile::Config),
        state: fakes.store.content(StoreFile::State),
        config_stamp: fakes.store.modified(StoreFile::Config),
        state_stamp: fakes.store.modified(StoreFile::State),
        broken: fakes.store.broken(),
    };
    fakes.log.take();
    assert!(before.is_empty(), "model() expects an empty log");
    model
}

/// The operations this file covers. The helpers below match this private list instead of `fakes::Op`,
/// so operations added to `Op` later (tested in their own files) don't break this file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MainOp {
    ApplyTheme,
    Displays,
    Current,
    SetPicture,
    ClearPicture,
    SetFit,
    SetColor,
    StartRotation,
    Scan,
    Exists,
    Read,
    Write,
    Modified,
    SetAsideConfig,
}

impl MainOp {
    /// The production operation that selects this operation's script.
    fn op(self) -> yaw_core::fakes::Op {
        use yaw_core::fakes::Op;

        match self {
            Self::ApplyTheme => Op::ApplyTheme,
            Self::Displays => Op::Displays,
            Self::Current => Op::Current,
            Self::SetPicture => Op::SetPicture,
            Self::ClearPicture => Op::ClearPicture,
            Self::SetFit => Op::SetFit,
            Self::SetColor => Op::SetColor,
            Self::StartRotation => Op::StartRotation,
            Self::Scan => Op::Scan,
            Self::Exists => Op::Exists,
            Self::Read => Op::Read,
            Self::Write => Op::Write,
            Self::Modified => Op::Modified,
            Self::SetAsideConfig => Op::SetAsideConfig,
        }
    }
}

/// Calls the trait method of `op` once with valid arguments.
fn invoke(fakes: &mut Fakes, op: MainOp) -> Result<(), yaw_core::interfaces::Failure> {
    use crate::MainOp as Op;
    use yaw_core::interfaces::{PictureFolder, Store, StoreFile, SystemTheme, Wallpaper};

    let theme: &mut dyn SystemTheme = &mut fakes.theme;
    let wallpaper: &mut dyn Wallpaper = &mut fakes.wallpaper;
    let folder: &mut dyn PictureFolder = &mut fakes.folder;
    let store: &mut dyn Store = &mut fakes.store;
    match op {
        Op::ApplyTheme => theme.apply(Theme::Dark),
        Op::Displays => wallpaper.displays().map(|_| ()),
        Op::Current => wallpaper.current().map(|_| ()),
        Op::SetPicture => wallpaper.set_picture(&key("display-a"), Path::new("C:/pictures/sample.png")),
        Op::ClearPicture => wallpaper.clear_picture(&key("display-b")),
        Op::SetFit => wallpaper.set_fit(Fit::Span),
        Op::SetColor => wallpaper.set_color(Color::WHITE),
        Op::StartRotation => wallpaper.start_rotation(&WindowsRotation::Spotlight),
        Op::Scan => folder.scan(Path::new("C:/pictures"), true).map(|_| ()),
        Op::Exists => folder.exists(Path::new("C:/pictures/sample.png")).map(|_| ()),
        Op::Read => store.read(StoreFile::Config).map(|_| ()),
        Op::Write => store.write(StoreFile::Config, b"new config"),
        Op::Modified => store.modified(StoreFile::State).map(|_| ()),
        Op::SetAsideConfig => store.set_aside_config(),
    }
}

/// The call `invoke` records for `op`.
fn expected_call(op: MainOp) -> yaw_core::fakes::Call {
    use crate::MainOp as Op;
    use yaw_core::fakes::Call;
    use yaw_core::interfaces::StoreFile;

    match op {
        Op::ApplyTheme => Call::ApplyTheme(Theme::Dark),
        Op::Displays => Call::Displays,
        Op::Current => Call::Current,
        Op::SetPicture => Call::SetPicture {
            display: key("display-a"),
            picture: path("C:/pictures/sample.png"),
        },
        Op::ClearPicture => Call::ClearPicture {
            display: key("display-b"),
        },
        Op::SetFit => Call::SetFit(Fit::Span),
        Op::SetColor => Call::SetColor(Color::WHITE),
        Op::StartRotation => Call::StartRotation(WindowsRotation::Spotlight),
        Op::Scan => Call::Scan {
            folder: path("C:/pictures"),
            subfolders: true,
        },
        Op::Exists => Call::Exists(path("C:/pictures/sample.png")),
        Op::Read => Call::Read(StoreFile::Config),
        Op::Write => Call::Write(StoreFile::Config),
        Op::Modified => Call::Modified(StoreFile::State),
        Op::SetAsideConfig => Call::SetAsideConfig,
    }
}

#[test]
fn every_operation_honors_its_script_before_mutating() {
    use crate::MainOp as Op;
    use yaw_core::interfaces::{Failure, FailureKind, Store, StoreFile};

    let ops = [
        Op::ApplyTheme,
        Op::Displays,
        Op::Current,
        Op::SetPicture,
        Op::ClearPicture,
        Op::SetFit,
        Op::SetColor,
        Op::StartRotation,
        Op::Scan,
        Op::Exists,
        Op::Read,
        Op::Write,
        Op::Modified,
        Op::SetAsideConfig,
    ];
    let causes = all_causes();
    for (index, &op) in ops.iter().enumerate() {
        let cause = causes[index % causes.len()];
        let failure = if index % 2 == 0 {
            Failure::short_lived(cause)
        } else {
            Failure::lasting(cause)
        };
        assert_eq!(
            failure.kind,
            if index % 2 == 0 {
                FailureKind::ShortLived
            } else {
                FailureKind::Lasting
            }
        );

        let mut fakes = seeded();
        let before = model(&mut fakes);
        fakes.log.fail_next(op.op(), failure);

        assert_eq!(invoke(&mut fakes, op), Err(failure), "{op:?} fails as scripted");
        let calls = fakes.log.take();
        assert_eq!(calls, vec![expected_call(op)], "{op:?} logs one call");
        assert_eq!(calls[0].op(), op.op());
        assert_eq!(model(&mut fakes), before, "{op:?} failure changes nothing");

        assert_eq!(
            invoke(&mut fakes, op),
            Ok(()),
            "{op:?} succeeds once the script is used"
        );
        assert_eq!(fakes.log.take(), vec![expected_call(op)]);

        if op == Op::Write {
            let mut control = seeded();
            assert_eq!(invoke(&mut control, Op::Write), Ok(()));
            let after = fakes.store.modified(StoreFile::Config);
            assert_eq!(after, control.store.modified(StoreFile::Config));
            assert_eq!(after, Ok(Some(stamp(3))), "the failed write used no stamp");
        }
    }
}

#[test]
fn fake_clones_share_models_and_log() {
    use yaw_core::fakes::{Call, CallLog, FakePictureFolder, FakeStore, FakeSystemTheme, FakeWallpaper};
    use yaw_core::interfaces::{
        Failure, FailureCause, PictureFolder, Store, StoreFile, SystemTheme, Wallpaper,
    };

    let log = CallLog::new();
    let log_clone = log.clone();

    let mut theme_a = FakeSystemTheme::new(&log);
    let mut theme_b = theme_a.clone();
    {
        let theme: &mut dyn SystemTheme = &mut theme_a;
        theme.apply(Theme::Dark).unwrap();
    }
    assert_eq!(theme_b.theme(), Some(Theme::Dark));
    {
        let theme: &mut dyn SystemTheme = &mut theme_b;
        theme.apply(Theme::Light).unwrap();
    }
    assert_eq!(theme_a.theme(), Some(Theme::Light));

    let mut wallpaper_a = FakeWallpaper::new(&log, two_displays());
    let mut wallpaper_b = wallpaper_a.clone();
    let mut other_pictures = BTreeMap::new();
    other_pictures.insert(key("display-c"), None);
    let other = OwnBackground {
        pictures: other_pictures,
        fit: Fit::Span,
        color: Color::WHITE,
        rotation: None,
    };
    wallpaper_a.set_desktop(other.clone());
    assert_eq!(wallpaper_b.desktop(), other);
    {
        let wallpaper: &mut dyn Wallpaper = &mut wallpaper_b;
        assert_eq!(wallpaper.current(), Ok(other.clone()));
        wallpaper.set_color(Color::BLACK).unwrap();
    }
    let recolored = OwnBackground {
        color: Color::BLACK,
        ..other
    };
    assert_eq!(wallpaper_a.desktop(), recolored);
    {
        let wallpaper: &mut dyn Wallpaper = &mut wallpaper_a;
        assert_eq!(wallpaper.current(), Ok(recolored));
    }

    let mut folder_a = FakePictureFolder::new(&log);
    let mut folder_b = folder_a.clone();
    folder_a.put(Path::new("C:/pictures"), vec![path("C:/pictures/sample.png")]);
    {
        let folder: &mut dyn PictureFolder = &mut folder_b;
        assert_eq!(folder.exists(Path::new("C:/pictures/sample.png")), Ok(true));
    }
    folder_b.remove(Path::new("C:/pictures"));
    {
        let folder: &mut dyn PictureFolder = &mut folder_a;
        assert_eq!(
            folder.scan(Path::new("C:/pictures"), true),
            Err(Failure::lasting(FailureCause::NotFound))
        );
    }

    let store_a = FakeStore::new(&log);
    let mut store_b = store_a.clone();
    store_a.put(StoreFile::Config, b"config").unwrap();
    assert_eq!(store_b.content(StoreFile::Config), Some(b"config".to_vec()));
    {
        let store: &mut dyn Store = &mut store_b;
        store.write(StoreFile::State, b"state").unwrap();
    }
    assert_eq!(store_a.content(StoreFile::State), Some(b"state".to_vec()));
    store_a.remove(StoreFile::State);
    assert_eq!(store_b.content(StoreFile::State), None);
    {
        let store: &mut dyn Store = &mut store_b;
        store.set_aside_config().unwrap();
    }
    assert_eq!(store_a.broken(), Some(b"config".to_vec()));
    assert_eq!(store_a.content(StoreFile::Config), None);

    let expected = vec![
        Call::ApplyTheme(Theme::Dark),
        Call::ApplyTheme(Theme::Light),
        Call::Current,
        Call::SetColor(Color::BLACK),
        Call::Current,
        Call::Exists(path("C:/pictures/sample.png")),
        Call::Scan {
            folder: path("C:/pictures"),
            subfolders: true,
        },
        Call::Write(StoreFile::State),
        Call::SetAsideConfig,
    ];
    assert_eq!(log.calls(), expected);
    assert_eq!(log_clone.calls(), expected);
}

#[test]
fn theme_model_tracks_successful_apply() {
    use yaw_core::fakes::{CallLog, FakeSystemTheme, Op};
    use yaw_core::interfaces::{Failure, FailureCause, SystemTheme};

    let log = CallLog::new();
    let mut theme = FakeSystemTheme::new(&log);
    assert_eq!(theme.theme(), None);
    assert_eq!(theme.apply(Theme::Light), Ok(()));
    assert_eq!(theme.theme(), Some(Theme::Light));
    assert_eq!(theme.apply(Theme::Dark), Ok(()));
    assert_eq!(theme.theme(), Some(Theme::Dark));

    let failure = Failure::short_lived(FailureCause::Other);
    log.fail_next(Op::ApplyTheme, failure);
    assert_eq!(theme.apply(Theme::Light), Err(failure));
    assert_eq!(theme.theme(), Some(Theme::Dark));
}

#[test]
fn wallpaper_reads_connected_displays_and_external_changes() {
    use yaw_core::fakes::{Call, CallLog, FakeWallpaper};
    use yaw_core::interfaces::Wallpaper;

    let mut pictures = BTreeMap::new();
    pictures.insert(key("display-b"), None);
    pictures.insert(key("display-a"), Some(path("C:/pictures/a.png")));
    let fixture = OwnBackground {
        pictures,
        fit: Fit::Center,
        color: Color::rgb(0x40, 0x50, 0x60),
        rotation: Some(slideshow()),
    };

    let log = CallLog::new();
    let mut wallpaper = FakeWallpaper::new(&log, fixture.clone());
    assert_eq!(wallpaper.desktop(), fixture);
    assert_eq!(wallpaper.displays(), Ok(vec![key("display-a"), key("display-b")]));
    assert_eq!(wallpaper.current(), Ok(fixture));

    let mut changed_pictures = BTreeMap::new();
    changed_pictures.insert(key("display-d"), Some(path("C:/pictures/d.png")));
    changed_pictures.insert(key("display-c"), None);
    let changed = OwnBackground {
        pictures: changed_pictures,
        fit: Fit::Span,
        color: Color::WHITE,
        rotation: Some(WindowsRotation::Spotlight),
    };
    wallpaper.set_desktop(changed.clone());
    assert_eq!(wallpaper.desktop(), changed);
    assert_eq!(wallpaper.current(), Ok(changed));
    assert_eq!(wallpaper.displays(), Ok(vec![key("display-c"), key("display-d")]));

    let empty = OwnBackground {
        pictures: BTreeMap::new(),
        fit: Fit::Fill,
        color: Color::BLACK,
        rotation: None,
    };
    wallpaper.set_desktop(empty.clone());
    assert_eq!(wallpaper.desktop(), empty);
    assert_eq!(wallpaper.displays(), Ok(Vec::new()));
    assert_eq!(wallpaper.current(), Ok(empty));

    assert_eq!(
        log.calls(),
        vec![
            Call::Displays,
            Call::Current,
            Call::Current,
            Call::Displays,
            Call::Displays,
            Call::Current,
        ]
    );
}

#[test]
fn wallpaper_picture_changes_stop_rotation_and_preserve_other_fields() {
    use yaw_core::fakes::{Call, CallLog, FakeWallpaper};
    use yaw_core::interfaces::Wallpaper;

    let log = CallLog::new();
    let start = two_displays();
    let mut wallpaper = FakeWallpaper::new(&log, start.clone());

    assert_eq!(
        wallpaper.set_picture(&key("display-b"), Path::new("C:/pictures/new.png")),
        Ok(())
    );
    let mut pictures = start.pictures.clone();
    pictures.insert(key("display-b"), Some(path("C:/pictures/new.png")));
    let picked = OwnBackground {
        pictures,
        rotation: None,
        ..start
    };
    assert_eq!(wallpaper.desktop(), picked);
    assert_eq!(wallpaper.current(), Ok(picked.clone()));

    wallpaper.set_desktop(OwnBackground {
        rotation: Some(slideshow()),
        ..picked.clone()
    });
    // Clearing one display's picture clears every display's, as Windows does (DESIGN.md §5.2).
    assert_eq!(wallpaper.clear_picture(&key("display-a")), Ok(()));
    let mut pictures = picked.pictures.clone();
    pictures.insert(key("display-a"), None);
    pictures.insert(key("display-b"), None);
    let cleared = OwnBackground {
        pictures,
        rotation: None,
        ..picked
    };
    assert_eq!(wallpaper.desktop(), cleared);
    assert_eq!(wallpaper.current(), Ok(cleared.clone()));

    assert_eq!(wallpaper.clear_picture(&key("display-a")), Ok(()));
    assert_eq!(wallpaper.desktop(), cleared);

    assert_eq!(
        log.calls(),
        vec![
            Call::SetPicture {
                display: key("display-b"),
                picture: path("C:/pictures/new.png"),
            },
            Call::Current,
            Call::ClearPicture {
                display: key("display-a"),
            },
            Call::Current,
            Call::ClearPicture {
                display: key("display-a"),
            },
        ]
    );
}

#[test]
fn wallpaper_global_settings_and_rotation_are_independent() {
    use yaw_core::fakes::{Call, CallLog, FakeWallpaper};
    use yaw_core::interfaces::Wallpaper;

    let log = CallLog::new();
    let start = two_displays();
    let mut wallpaper = FakeWallpaper::new(&log, start.clone());

    assert_eq!(wallpaper.set_fit(Fit::Stretch), Ok(()));
    let fitted = OwnBackground {
        fit: Fit::Stretch,
        ..start
    };
    assert_eq!(wallpaper.current(), Ok(fitted.clone()));

    let color = Color::rgb(0xAA, 0xBB, 0xCC);
    assert_eq!(wallpaper.set_color(color), Ok(()));
    let colored = OwnBackground { color, ..fitted };
    assert_eq!(wallpaper.current(), Ok(colored.clone()));

    assert_eq!(wallpaper.start_rotation(&WindowsRotation::Spotlight), Ok(()));
    let spotlight = OwnBackground {
        rotation: Some(WindowsRotation::Spotlight),
        ..colored.clone()
    };
    assert_eq!(wallpaper.current(), Ok(spotlight));

    let other_slideshow = WindowsRotation::Slideshow {
        folder: path("C:/pictures/other"),
        interval_ms: 600_000,
        shuffle: false,
    };
    assert_eq!(wallpaper.start_rotation(&other_slideshow), Ok(()));
    let rotating = OwnBackground {
        rotation: Some(other_slideshow.clone()),
        ..colored
    };
    assert_eq!(wallpaper.current(), Ok(rotating.clone()));
    assert_eq!(wallpaper.desktop(), rotating);

    assert_eq!(
        log.calls(),
        vec![
            Call::SetFit(Fit::Stretch),
            Call::Current,
            Call::SetColor(color),
            Call::Current,
            Call::StartRotation(WindowsRotation::Spotlight),
            Call::Current,
            Call::StartRotation(other_slideshow),
            Call::Current,
        ]
    );
}

#[test]
fn wallpaper_unknown_display_is_not_found_without_changes() {
    use yaw_core::fakes::{Call, CallLog, FakeWallpaper, Op};
    use yaw_core::interfaces::{Failure, FailureCause, Wallpaper};

    let log = CallLog::new();
    let start = two_displays();
    let mut wallpaper = FakeWallpaper::new(&log, start.clone());
    let not_found = Failure::lasting(FailureCause::NotFound);

    assert_eq!(
        wallpaper.set_picture(&key("display-z"), Path::new("C:/pictures/sample.png")),
        Err(not_found)
    );
    assert_eq!(wallpaper.desktop(), start);
    assert_eq!(wallpaper.clear_picture(&key("display-z")), Err(not_found));
    assert_eq!(wallpaper.desktop(), start);

    let scripted = Failure::short_lived(FailureCause::NotReady);
    log.fail_next(Op::SetPicture, scripted);
    assert_eq!(
        wallpaper.set_picture(&key("display-z"), Path::new("C:/pictures/sample.png")),
        Err(scripted)
    );
    assert_eq!(
        wallpaper.set_picture(&key("display-z"), Path::new("C:/pictures/sample.png")),
        Err(not_found)
    );
    assert_eq!(wallpaper.desktop(), start);

    let set_z = Call::SetPicture {
        display: key("display-z"),
        picture: path("C:/pictures/sample.png"),
    };
    assert_eq!(
        log.calls(),
        vec![
            set_z.clone(),
            Call::ClearPicture {
                display: key("display-z"),
            },
            set_z.clone(),
            set_z,
        ]
    );
}

#[test]
fn folder_scan_preserves_order_and_respects_subfolders() {
    use yaw_core::fakes::{Call, CallLog, FakePictureFolder};
    use yaw_core::interfaces::PictureFolder;

    let log = CallLog::new();
    let mut folder = FakePictureFolder::new(&log);
    let root = Path::new("C:/pictures");
    let files = vec![
        path("C:/pictures/zebra.png"),
        path("C:/pictures/trips/beach.jpg"),
        path("C:/pictures/apple.jpg"),
        path("C:/pictures/notes.txt"),
        path("C:/pictures/trips/2025/hill.png"),
    ];
    folder.put(root, files.clone());

    assert_eq!(
        folder.scan(root, false),
        Ok(vec![
            path("C:/pictures/zebra.png"),
            path("C:/pictures/apple.jpg"),
            path("C:/pictures/notes.txt"),
        ])
    );
    assert_eq!(folder.scan(root, true), Ok(files));

    let empty = Path::new("C:/empty");
    folder.put(empty, Vec::new());
    assert_eq!(folder.scan(empty, false), Ok(Vec::new()));
    assert_eq!(folder.scan(empty, true), Ok(Vec::new()));

    folder.put(root, vec![path("C:/pictures/only.png")]);
    assert_eq!(folder.scan(root, true), Ok(vec![path("C:/pictures/only.png")]));

    let scan = |folder: &str, subfolders: bool| Call::Scan {
        folder: path(folder),
        subfolders,
    };
    assert_eq!(
        log.calls(),
        vec![
            scan("C:/pictures", false),
            scan("C:/pictures", true),
            scan("C:/empty", false),
            scan("C:/empty", true),
            scan("C:/pictures", true),
        ]
    );
}

#[test]
fn folder_missing_remove_and_exists_follow_the_model() {
    use yaw_core::fakes::{Call, CallLog, FakePictureFolder};
    use yaw_core::interfaces::{Failure, FailureCause, PictureFolder};

    let log = CallLog::new();
    let mut folder = FakePictureFolder::new(&log);
    let not_found = Failure::lasting(FailureCause::NotFound);
    let pictures = Path::new("C:/pictures");
    let nested = Path::new("C:/pictures/nested");
    let direct = Path::new("C:/pictures/direct.png");
    let deep = Path::new("C:/pictures/nested/deep.png");
    let shared = Path::new("C:/pictures/nested/shared.png");
    let other = Path::new("C:/pictures/nested/other.png");
    let missing = Path::new("C:/pictures/missing.png");

    assert_eq!(folder.scan(pictures, true), Err(not_found));
    assert_eq!(folder.exists(direct), Ok(false));

    folder.put(
        pictures,
        vec![direct.to_path_buf(), deep.to_path_buf(), shared.to_path_buf()],
    );
    folder.put(nested, vec![shared.to_path_buf(), other.to_path_buf()]);
    assert_eq!(folder.exists(direct), Ok(true));
    assert_eq!(folder.exists(deep), Ok(true));
    assert_eq!(folder.exists(shared), Ok(true));
    assert_eq!(folder.exists(other), Ok(true));
    assert_eq!(folder.exists(missing), Ok(false));

    folder.remove(pictures);
    assert_eq!(folder.exists(direct), Ok(false));
    assert_eq!(folder.exists(deep), Ok(false));
    assert_eq!(folder.exists(shared), Ok(true));
    assert_eq!(folder.exists(other), Ok(true));
    assert_eq!(folder.scan(pictures, false), Err(not_found));

    folder.remove(nested);
    assert_eq!(folder.exists(shared), Ok(false));
    assert_eq!(folder.exists(other), Ok(false));
    assert_eq!(folder.scan(nested, true), Err(not_found));

    let exists = |p: &Path| Call::Exists(p.to_path_buf());
    assert_eq!(
        log.calls(),
        vec![
            Call::Scan {
                folder: path("C:/pictures"),
                subfolders: true,
            },
            exists(direct),
            exists(direct),
            exists(deep),
            exists(shared),
            exists(other),
            exists(missing),
            exists(direct),
            exists(deep),
            exists(shared),
            exists(other),
            Call::Scan {
                folder: path("C:/pictures"),
                subfolders: false,
            },
            exists(shared),
            exists(other),
            Call::Scan {
                folder: path("C:/pictures/nested"),
                subfolders: true,
            },
        ]
    );
}

#[test]
fn store_missing_empty_and_named_files_are_distinct() {
    use yaw_core::fakes::{Call, CallLog, FakeStore};
    use yaw_core::interfaces::{Store, StoreFile};

    let log = CallLog::new();
    let mut store = FakeStore::new(&log);
    assert_eq!(store.read(StoreFile::Config), Ok(None));
    assert_eq!(store.read(StoreFile::State), Ok(None));
    assert_eq!(store.modified(StoreFile::Config), Ok(None));
    assert_eq!(store.modified(StoreFile::State), Ok(None));
    assert_eq!(store.content(StoreFile::Config), None);
    assert_eq!(store.content(StoreFile::State), None);
    assert_eq!(store.broken(), None);

    store.put(StoreFile::Config, b"").unwrap();
    store.put(StoreFile::State, b"state-1").unwrap();
    assert_eq!(store.content(StoreFile::Config), Some(Vec::new()));
    assert_eq!(store.read(StoreFile::Config), Ok(Some(Vec::new())));
    assert_eq!(store.read(StoreFile::State), Ok(Some(b"state-1".to_vec())));
    assert_eq!(store.modified(StoreFile::Config), Ok(Some(stamp(1))));
    assert_eq!(store.modified(StoreFile::State), Ok(Some(stamp(2))));

    assert_eq!(store.write(StoreFile::State, b"s2"), Ok(()));
    assert_eq!(store.content(StoreFile::State), Some(b"s2".to_vec()));
    assert_eq!(store.content(StoreFile::Config), Some(Vec::new()));

    let mut content = store.content(StoreFile::State).unwrap();
    content.push(b'x');
    content.clear();
    let mut read = store.read(StoreFile::State).unwrap().unwrap();
    read.push(b'y');
    assert_eq!(store.content(StoreFile::State), Some(b"s2".to_vec()));
    assert_eq!(store.read(StoreFile::State), Ok(Some(b"s2".to_vec())));

    assert_eq!(
        log.calls(),
        vec![
            Call::Read(StoreFile::Config),
            Call::Read(StoreFile::State),
            Call::Modified(StoreFile::Config),
            Call::Modified(StoreFile::State),
            Call::Read(StoreFile::Config),
            Call::Read(StoreFile::State),
            Call::Modified(StoreFile::Config),
            Call::Modified(StoreFile::State),
            Call::Write(StoreFile::State),
            Call::Read(StoreFile::State),
            Call::Read(StoreFile::State),
        ]
    );
}

#[test]
fn store_stamps_advance_without_a_clock() {
    use yaw_core::fakes::{CallLog, FakeStore};
    use yaw_core::interfaces::{Store, StoreFile};

    let log = CallLog::new();
    let mut store = FakeStore::new(&log);

    store.put(StoreFile::Config, b"config").unwrap();
    assert_eq!(store.modified(StoreFile::Config), Ok(Some(stamp(1))));
    assert_eq!(
        stamp(1),
        Timestamp::UNIX_EPOCH + jiff::SignedDuration::from_secs(1)
    );

    store.write(StoreFile::State, b"state").unwrap();
    assert_eq!(store.modified(StoreFile::State), Ok(Some(stamp(2))));
    assert_eq!(store.modified(StoreFile::Config), Ok(Some(stamp(1))));

    store.put(StoreFile::Config, b"config").unwrap();
    assert_eq!(store.modified(StoreFile::Config), Ok(Some(stamp(3))));
    assert_eq!(store.modified(StoreFile::State), Ok(Some(stamp(2))));

    store.write(StoreFile::Config, b"config").unwrap();
    assert_eq!(store.modified(StoreFile::Config), Ok(Some(stamp(4))));
    assert_eq!(store.modified(StoreFile::State), Ok(Some(stamp(2))));

    store.remove(StoreFile::State);
    assert_eq!(store.modified(StoreFile::State), Ok(None));
    store.put(StoreFile::State, b"state").unwrap();
    assert_eq!(store.modified(StoreFile::State), Ok(Some(stamp(5))));

    let mut clone = store.clone();
    clone.write(StoreFile::State, b"state").unwrap();
    assert_eq!(store.modified(StoreFile::State), Ok(Some(stamp(6))));
    store.put(StoreFile::Config, b"config").unwrap();
    assert_eq!(clone.modified(StoreFile::Config), Ok(Some(stamp(7))));
}

#[test]
fn store_set_aside_replaces_broken_and_preserves_state() {
    use yaw_core::fakes::{Call, CallLog, FakeStore};
    use yaw_core::interfaces::{Store, StoreFile};

    let log = CallLog::new();
    let mut store = FakeStore::new(&log);
    store.put(StoreFile::Config, b"config-1").unwrap();
    store.put(StoreFile::State, b"state").unwrap();

    assert_eq!(store.set_aside_config(), Ok(()));
    assert_eq!(store.read(StoreFile::Config), Ok(None));
    assert_eq!(store.content(StoreFile::Config), None);
    assert_eq!(store.modified(StoreFile::Config), Ok(None));
    assert_eq!(store.broken(), Some(b"config-1".to_vec()));
    assert_eq!(store.content(StoreFile::State), Some(b"state".to_vec()));
    assert_eq!(store.modified(StoreFile::State), Ok(Some(stamp(2))));

    store.put(StoreFile::Config, b"config-2").unwrap();
    assert_eq!(store.set_aside_config(), Ok(()));
    assert_eq!(store.broken(), Some(b"config-2".to_vec()));
    assert_eq!(store.content(StoreFile::Config), None);

    assert_eq!(store.write(StoreFile::Config, b"config-3"), Ok(()));
    assert_eq!(store.modified(StoreFile::Config), Ok(Some(stamp(4))));
    assert_eq!(store.broken(), Some(b"config-2".to_vec()));

    assert_eq!(
        log.calls(),
        vec![
            Call::SetAsideConfig,
            Call::Read(StoreFile::Config),
            Call::Modified(StoreFile::Config),
            Call::Modified(StoreFile::State),
            Call::SetAsideConfig,
            Call::Write(StoreFile::Config),
            Call::Modified(StoreFile::Config),
        ]
    );
}

#[test]
fn store_missing_set_aside_and_remove_preserve_other_files() {
    use yaw_core::fakes::{Call, CallLog, FakeStore};
    use yaw_core::interfaces::{Failure, FailureCause, Store, StoreFile};

    let log = CallLog::new();
    let mut store = FakeStore::new(&log);
    store.put(StoreFile::Config, b"bad").unwrap();
    store.set_aside_config().unwrap();
    store.put(StoreFile::State, b"state").unwrap();
    log.take();

    assert_eq!(
        store.set_aside_config(),
        Err(Failure::lasting(FailureCause::NotFound))
    );
    assert_eq!(store.broken(), Some(b"bad".to_vec()));
    assert_eq!(store.content(StoreFile::Config), None);
    assert_eq!(store.content(StoreFile::State), Some(b"state".to_vec()));
    assert_eq!(store.modified(StoreFile::State), Ok(Some(stamp(2))));

    store.remove(StoreFile::State);
    assert_eq!(store.content(StoreFile::State), None);
    assert_eq!(store.modified(StoreFile::State), Ok(None));
    assert_eq!(store.broken(), Some(b"bad".to_vec()));

    store.remove(StoreFile::State);
    store.remove(StoreFile::Config);
    assert_eq!(store.broken(), Some(b"bad".to_vec()));
    store.put(StoreFile::State, b"state").unwrap();
    assert_eq!(store.modified(StoreFile::State), Ok(Some(stamp(3))));

    assert_eq!(
        log.calls(),
        vec![
            Call::SetAsideConfig,
            Call::Modified(StoreFile::State),
            Call::Modified(StoreFile::State),
            Call::Modified(StoreFile::State),
        ]
    );
}
