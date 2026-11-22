#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The settings window's page background (DESIGN.md §9.6): the settings window draws its own
//! backdrop, Mica or its solid color, so its page is transparent there (`:root.native-backdrop`,
//! the class its entry sets). The root keeps the solid window color, which browser mode paints,
//! and the body paints the window color.
//!
//! The style sheets are the UI's real sources, read at compile time as text. Comments are removed
//! first, so a commented example can't satisfy an assertion. The rule lookup splits these sheets'
//! simple rules at `}` and then at the first `{`, and matches the whole selector: it is no general
//! CSS parser.

const TOKENS: &str = include_str!("../../ui/src/style/tokens.css");
const BASE: &str = include_str!("../../ui/src/style/base.css");

/// `css` without its block comments.
fn without_comments(css: &str) -> String {
    let mut out = String::new();
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = match rest[start + 2..].find("*/") {
            Some(end) => &rest[start + 2 + end + 2..],
            None => "",
        };
    }
    out.push_str(rest);
    out
}

/// The body of the first rule whose selector is exactly `selector`.
fn rule(css: &str, selector: &str) -> Option<String> {
    without_comments(css).split('}').find_map(|chunk| {
        let (head, body) = chunk.split_once('{')?;
        (head.trim() == selector).then(|| body.to_string())
    })
}

/// `text` without any whitespace.
fn compact(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Whether the rule body has `declaration` (whitespace removed, without its `;`) as one of its
/// complete declarations.
fn declares(body: &str, declaration: &str) -> bool {
    compact(body).split(';').any(|part| part == declaration)
}

#[test]
fn settings_page_is_transparent_over_its_native_backdrop() {
    let root = rule(TOKENS, ":root").expect("tokens.css has a :root rule");
    assert!(
        declares(&root, "--window-bg:var(--bg-solid)"),
        "the root keeps the solid window color"
    );

    let body = rule(BASE, "body").expect("base.css has a body rule");
    assert!(
        declares(&body, "background:var(--window-bg)"),
        "the body paints the window color"
    );

    assert_eq!(
        rule(TOKENS, ":root.native-backdrop").map(|body| compact(&body)),
        Some("--window-bg:transparent;".to_string()),
        "the native backdrop makes the window color transparent"
    );
}
