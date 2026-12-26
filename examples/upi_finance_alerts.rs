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

const ALERTS: &[(&str, &str)] = &[
    (
        "UPI Credit",
        "<b>Alert:</b> Dr. Rao sent ₹1,25,000.50 on 14/08/2026 via https://upi.example.com/tx?id=99.",
    ),
    (
        "OTP Verification",
        "Your OTP is 482910. Do NOT share it. [SIGH] Support: help@bank.in",
    ),
    (
        "Discount & Limit",
        "Save 12.5% on Rs. 19,000! Invalid date 31/02/2026 and device port RS232 stay untouched.",
    ),
    (
        "Ledger Summary",
        "Monthly expense: ₹36,308 total (₹1,200.00 refunded). Balance: ₹2.5 Cr.",
    ),
];

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let live = std::env::args().any(|a| a == "--live");
    let opts = SanitizeOptions::default();

    println!("bulbul-safe · UPI & Finance Voice Alerts Example\n");
    let mut first_clean = String::new();
    for (idx, (label, raw)) in ALERTS.iter().enumerate() {
        let cleaned = sanitize_for_bulbul(raw, &opts);
        if idx == 0 {
            first_clean = cleaned.text.clone();
        }
        println!("[{}] {}", idx + 1, label);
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
                &first_clean,
                &SpeakOptions {
                    language_code: "en-IN".into(),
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
