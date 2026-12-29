#![cfg(feature = "companion")]

use serde_json::Value;
use std::process::Command;

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_bulbul-safe"))
}

#[test]
fn sanitize_tamil_lang_flag_preserves_native_script() {
    let out = cli()
        .args([
            "sanitize",
            "--text",
            "வெப்பநிலை 100°C, விலை ₹500.",
            "--lang",
            "ta-IN",
        ])
        .output()
        .expect("run bulbul-safe sanitize ta-IN");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        !stdout.contains("rupees"),
        "leaked English rupees: {stdout}"
    );
    assert!(
        !stdout.contains("Celsius"),
        "leaked English Celsius: {stdout}"
    );
    assert!(stdout.contains("₹500"), "{stdout}");
}

#[test]
fn sanitize_hindi_json_uses_native_hindi_words() {
    let out = cli()
        .args([
            "sanitize",
            "--text",
            "तापमान 100°C, कीमत ₹1,25,000.",
            "--lang",
            "hi-IN",
            "--json",
        ])
        .output()
        .expect("run bulbul-safe sanitize hi-IN --json");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let val: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    let text = val["text"].as_str().unwrap_or("");
    assert!(text.contains("डिग्री सेल्सियस"), "{text}");
    assert!(text.contains("1,25,000 रुपये"), "{text}");
    assert!(!text.contains("rupees"), "{text}");
}

#[test]
fn speak_dry_run_json_resolves_speaker_and_chunks() {
    let out = cli()
        .args([
            "speak",
            "--text",
            "<b>Tip:</b> Dr. Rao paid ₹1,25,000 on 14/08/2026. [YAWN]",
            "--dry-run",
            "--json",
        ])
        .output()
        .expect("run bulbul-safe speak --dry-run");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let val: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(val["dry_run"], true);
    assert!(
        val["resolved_speaker"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    assert!(val["chunks"].as_array().is_some_and(|a| !a.is_empty()));
}

#[test]
fn voices_gujarati_json_returns_three_speakers() {
    let out = cli()
        .args(["voices", "--lang", "gu-IN", "--json"])
        .output()
        .expect("run bulbul-safe voices");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let val: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(val.as_array().map(|a| a.len()), Some(3));
}

#[test]
fn strict_args_reject_unknown_flag_and_invalid_refine_mode() {
    let bad_flag = cli()
        .args(["sanitize", "--bogus"])
        .output()
        .expect("run bad flag");
    assert_eq!(bad_flag.status.code(), Some(2));

    let bad_mode = cli()
        .args(["refine", "hello world", "--mode", "not-a-mode"])
        .output()
        .expect("run bad mode");
    assert_eq!(bad_mode.status.code(), Some(2));
}

#[test]
fn sanitize_upi_ifsc_and_rs232_preserves_hardware_code() {
    let out = cli()
        .args([
            "sanitize",
            "--text",
            "<b>SBI Credit:</b> Dr. Kulkarni received ₹1,25,000.50 on 14/08/2026 (IFSC: SBIN0001234). POS port RS232 active.",
            "--lang",
            "en-IN",
            "--json",
        ])
        .output()
        .expect("run bulbul-safe sanitize upi");
    assert!(out.status.success());
    let val: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    let text = val["text"].as_str().unwrap_or("");
    assert!(
        text.contains("one lakh twenty-five thousand rupees and fifty paise"),
        "{text}"
    );
    assert!(text.contains("14th August 2026"), "{text}");
    assert!(text.contains("IFSC S B I N 0 0 0 1 2 3 4"), "{text}");
    assert!(text.contains("RS232"), "{text}");
    assert!(!text.contains("<b>"), "{text}");
}

#[test]
fn sanitize_marathi_regional_passthrough_strips_markup_only() {
    let out = cli()
        .args([
            "sanitize",
            "--text",
            "<b>हवामान इशारा:</b> तापमान 34°C, भाव ₹2,400. [YAWN]",
            "--lang",
            "mr-IN",
            "--json",
        ])
        .output()
        .expect("run bulbul-safe sanitize mr");
    assert!(out.status.success());
    let val: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    let text = val["text"].as_str().unwrap_or("");
    assert!(text.contains("34°C"), "{text}");
    assert!(text.contains("₹2,400"), "{text}");
    assert!(!text.contains("<b>"), "{text}");
    assert!(!text.contains("[YAWN]"), "{text}");
    assert!(!text.contains("rupees"), "{text}");
    assert!(!text.contains("Celsius"), "{text}");
}
