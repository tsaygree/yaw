#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The shared appearance types: colors written as `#RRGGBB`, and the JSON forms of themes and fits
//! that `config.json` and `state.json` both rely on (DESIGN.md §5, §7).

#[test]
fn color_parses_and_formats_canonical_hex() {
    use yaw_core::appearance::Color;

    assert_eq!(
        (Color::WHITE.r, Color::WHITE.g, Color::WHITE.b),
        (0xFF, 0xFF, 0xFF)
    );
    assert_eq!(
        (Color::BLACK.r, Color::BLACK.g, Color::BLACK.b),
        (0x00, 0x00, 0x00)
    );
    assert_eq!(Color::WHITE, Color::rgb(255, 255, 255));
    assert_eq!(Color::BLACK, Color::rgb(0, 0, 0));
    assert_ne!(Color::WHITE, Color::BLACK);
    assert_ne!(Color::rgb(1, 2, 3), Color::rgb(3, 2, 1));

    let color: Color = "#aBcD01".parse().unwrap();
    assert_eq!(color, Color::rgb(171, 205, 1));
    assert_eq!((color.r, color.g, color.b), (171, 205, 1));
    assert_eq!(color.to_string(), "#ABCD01");
    assert_eq!(String::from(color), "#ABCD01");
    assert_eq!(Color::try_from(String::from("#aBcD01")), Ok(color));
    assert_eq!(Color::try_from(String::from("#ABCD01")), Ok(color));

    assert_eq!("#000000".parse::<Color>(), Ok(Color::BLACK));
    assert_eq!("#ffffff".parse::<Color>(), Ok(Color::WHITE));
    assert_eq!("#FFFFFF".parse::<Color>(), Ok(Color::WHITE));
    assert_eq!(Color::WHITE.to_string(), "#FFFFFF");
    assert_eq!(Color::BLACK.to_string(), "#000000");
    assert_eq!(Color::rgb(1, 2, 3).to_string(), "#010203");
    assert_eq!(Color::rgb(0x0a, 0xb0, 0xff).to_string(), "#0AB0FF");
}

#[test]
fn color_rejects_non_six_digit_hex() {
    use yaw_core::appearance::{Color, ParseColorError};

    let rejected = [
        "",
        "#",
        "FFFFFF",
        "##FFFFFF",
        "#FFF",
        "#FFFFF",
        "#FFFFFFF",
        "#+FFFFF",
        "#-FFFFF",
        "#GGGGGG",
        "#12345G",
        "#0x1234",
        " #FFFFFF",
        "#FFFFFF ",
        "\t#FFFFFF",
        "#FFFFFF\n",
        "#FF FFF",
        // Unicode lookalikes: a fullwidth number sign, fullwidth digits, an Arabic-Indic zero and a
        // two-byte letter that keeps the text six bytes long after the '#'.
        "\u{FF03}FFFFFF",
        "#\u{FF26}\u{FF26}\u{FF26}\u{FF26}\u{FF26}\u{FF26}",
        "#FFFFF\u{0660}",
        "#FFFF\u{00E9}",
    ];
    for text in rejected {
        assert_eq!(text.parse::<Color>(), Err(ParseColorError), "{text:?}");
        assert_eq!(Color::try_from(text.to_owned()), Err(ParseColorError), "{text:?}");
    }

    assert_eq!(
        ParseColorError.to_string(),
        "expected a color of the form #RRGGBB"
    );
    let error: &dyn std::error::Error = &ParseColorError;
    assert_eq!(error.to_string(), "expected a color of the form #RRGGBB");
}

#[test]
fn appearance_json_uses_agreed_scalar_forms() {
    use yaw_core::appearance::{Color, Fit, Theme};

    let themes = [(Theme::Light, "\"light\""), (Theme::Dark, "\"dark\"")];
    for (theme, json) in themes {
        assert_eq!(serde_json::to_string(&theme).unwrap(), json);
        assert_eq!(serde_json::from_str::<Theme>(json).unwrap(), theme);
    }

    let fits = [
        (Fit::Fill, "\"fill\""),
        (Fit::Fit, "\"fit\""),
        (Fit::Stretch, "\"stretch\""),
        (Fit::Tile, "\"tile\""),
        (Fit::Center, "\"center\""),
        (Fit::Span, "\"span\""),
    ];
    for (fit, json) in fits {
        assert_eq!(serde_json::to_string(&fit).unwrap(), json);
        assert_eq!(serde_json::from_str::<Fit>(json).unwrap(), fit);
    }

    // Colors are written in upper case and read in either case.
    assert_eq!(
        serde_json::to_string(&Color::rgb(0xab, 0xcd, 0x01)).unwrap(),
        "\"#ABCD01\""
    );
    assert_eq!(serde_json::to_string(&Color::WHITE).unwrap(), "\"#FFFFFF\"");
    assert_eq!(serde_json::to_string(&Color::BLACK).unwrap(), "\"#000000\"");
    assert_eq!(
        serde_json::from_str::<Color>("\"#abcd01\"").unwrap(),
        Color::rgb(0xab, 0xcd, 0x01)
    );
    assert_eq!(
        serde_json::from_str::<Color>("\"#ABCD01\"").unwrap(),
        Color::rgb(0xab, 0xcd, 0x01)
    );
    assert_eq!(
        serde_json::from_str::<Color>("\"#aBcD01\"").unwrap(),
        Color::rgb(0xab, 0xcd, 0x01)
    );

    let bad_themes = [
        "\"Light\"",
        "\"DARK\"",
        "\"auto\"",
        "\"\"",
        "0",
        "true",
        "null",
        "[]",
        "{}",
    ];
    for json in bad_themes {
        assert!(serde_json::from_str::<Theme>(json).is_err(), "{json}");
    }

    let bad_fits = [
        "\"Fill\"",
        "\"FIT\"",
        "\"stretched\"",
        "\"cover\"",
        "\"\"",
        "1",
        "null",
        "[]",
        "{}",
    ];
    for json in bad_fits {
        assert!(serde_json::from_str::<Fit>(json).is_err(), "{json}");
    }

    let bad_colors = [
        "16777215",
        "null",
        "true",
        "[255,255,255]",
        "{\"r\":255,\"g\":255,\"b\":255}",
        "\"\"",
        "\"#FFF\"",
        "\"FFFFFF\"",
        "\"#GGGGGG\"",
        "\" #FFFFFF\"",
        "\"white\"",
    ];
    for json in bad_colors {
        assert!(serde_json::from_str::<Color>(json).is_err(), "{json}");
    }
}
