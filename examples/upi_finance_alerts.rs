//! Offline-first example: Indian UPI, banking, and expense voice alerts.
//!
//! Solves the raw-TTS numeric/symbol hazards seen across hackathon finance apps
//! (amounts like `₹1,25,000.50`, dates `14/08/2026`, OTPs, URLs, percentages, and
//! hardware codes like `RS232` that naive regexes accidentally turn into rupees).
//!
//! Run offline (no API key required):
//!   cargo run --example upi_finance_alerts
//!
//! Synthesize the first alert live via Sarvam `bulbul:v4-pro`:
//!   cargo run --example upi_finance_alerts -- --live

use bulbul_safe::{BulbulSafeClient, SanitizeOptions, SpeakOptions, sanitize_for_bulbul};

const ALERTS: &[(&str, &str, &str)] = &[
    (
        "UPI RTGS Credit",
        "en-IN",
        "<b>SBI Credit:</b> Dr. Kulkarni received ₹1,25,000.50 on 14/08/2026 (IFSC: SBIN0001234) via https://upi.sbi.co.in/tx?id=99.",
    ),
    (
        "RBI Scam-Shield OTP",
        "en-IN",
        "Your UPI OTP is 482910. RBI never asks for OTP over calls. [SIGH] Report fraud at report@cybercrime.gov.in",
    ),
    (
        "POS & Cashback Guard",
        "en-IN",
        "Save 12.5% on Rs. 19,000! POS terminal RS232 online; malformed date 31/02/2026 stays raw.",
    ),
    (
        "Hindi UPI Alert",
        "hi-IN",
        "<b>बैंक अलर्ट:</b> आपके खाते में ₹45,500 जमा हुए और 12% कैशबैक मिला। [YAWN] सहायता: https://npci.org.in/help",
    ),
    (
        "Treasury Ledger",
        "en-IN",
        "FY26 disbursement: ₹36,308 settled (₹1,200.00 refunded). Reserve balance: ₹2.5 Cr.",
    ),
];

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let live = std::env::args().any(|a| a == "--live");

    println!("bulbul-safe · UPI & Finance Voice Alerts Example\n");
    for (idx, (label, lang, raw)) in ALERTS.iter().enumerate() {
        let cleaned = sanitize_for_bulbul(
            raw,
            &SanitizeOptions {
                language_code: Some((*lang).into()),
                ..Default::default()
            },
        );
        println!("[{}] {} ({lang})", idx + 1, label);
        println!("  RAW:   {raw}");
        println!("  SAFE:  {}", cleaned.text);
        if !cleaned.repairs.is_empty() {
            println!("  RULES: {}", cleaned.repairs.join(", "));
        }
        println!();
    }

    if live {
        let client = BulbulSafeClient::from_env()?;
        let res = client
            .speak(
                ALERTS[0].2,
                &SpeakOptions {
                    language_code: "en-IN".into(),
                    speaker: Some("shubh_en_numbers".into()),
                    loudness: 1.0,
                    target_lufs: Some(-16.0),
                    use_crossfade: true,
                    ..Default::default()
                },
                false,
            )
            .await?;
        let out_path = "upi_alert_safe.wav";
        std::fs::write(out_path, &res.audio)?;
        println!(
            "Synthesized {out_path} ({} bytes, {} ms, request_ids={:?})",
            res.audio.len(),
            res.total_ms,
            res.request_ids
        );
    } else {
        println!("Tip: pass --live (with SARVAM_API_KEY set) to synthesize alert #1.");
    }

    Ok(())
}
