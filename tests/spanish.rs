//! The same tooltip in Spanish. In its own test binary: the language is one setting per process.
use trayserve::lang;
use trayserve::status::{Phase, parse_body, tooltip};

#[test]
fn texts_follow_the_language() {
    let up = Phase::Up(parse_body(r#"{"status":"warn","text":"2 avisos"}"#));
    assert_eq!(tooltip("Acme Notes", &up), "Acme Notes · warning\n2 avisos");
    lang::set_spanish(true);
    assert_eq!(
        tooltip("Acme Notes", &up),
        "Acme Notes · atención\n2 avisos"
    );
}
