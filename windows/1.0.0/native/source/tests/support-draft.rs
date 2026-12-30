// Private contract driver. Only synthetic content goes to stdout. No OS mail handler.
#[path = "../baseline/native-reader/desktop/src/draft.rs"]
mod draft;

fn main() {
    assert!(draft::message(0, &"x".repeat(161), "", true).is_none());
    assert!(draft::message(0, "Example", &"🟦".repeat(451), true).is_none());
    assert!(draft::message(0, "Example\nSource: Web", "", true).is_none());
    let body = draft::message(0, "Example toolbar wraps", "Fictional step A", true).unwrap();
    assert!(draft::mailto(&body).unwrap().starts_with("mailto:shadowwalkernc@muse.ai?subject=BibleDesk%20feedback&body="));
    print!("{}", draft::preview(&body));
}
