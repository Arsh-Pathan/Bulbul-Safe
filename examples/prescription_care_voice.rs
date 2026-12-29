//! Offline-first example: prescription reminders & elder-care voice companion.
//!
//! Solves raw-TTS hazards in healthcare and elder-care apps (such as `Roz` and
//! `GharAana`): HTML markup, clinic abbreviations (`Dr.`, `mg/dl`), Hindi gentle
//! `<whisper>` emotion cues, follow-up dates, lab URLs, and bill amounts.
//!
//! Run offline (no API key required):
//!   cargo run --example prescription_care_voice
//!
//! Synthesize snippet #1 live via Sarvam `bulbul:v4-pro`:
//!   cargo run --example prescription_care_voice -- --live

use bulbul_safe::{
    BulbulSafeClient, ChunkOptions, SanitizeOptions, SpeakOptions, chunk_text, sanitize_for_bulbul,
};

const REMINDERS: &[(&str, &str, &str)] = &[
    (
        "Morning Medication",
        "en-IN",
        "<b>Morning Dose:</b> Dr. Mehta advised Metformin 500mg after breakfast. Fasting sugar 112 mg/dl, HbA1c 6.4%. Follow-up on 03/01/2027.",
    ),
    (
        "Gentle Hindi Check-in",
        "hi-IN",
        "<whisper>अम्मा, दवाई का समय हो गया है।</whisper> खाना खाने के बाद 1 गोली लें और पानी पिएं। [SIGH]",
    ),
    (
        "Lab Report & Fee",
        "en-IN",
        "Report URL: https://labs.clinic.in/r?id=44. Cost: ₹1,850.50 (10% senior discount).",
    ),
    (
        "Tamil Elder-Care Check-in",
        "ta-IN",
        "<b>மாலை மருந்து:</b> உடல் வெப்பநிலை 37°C-க்கு மேல் இருந்தால் மருத்துவரை அழைக்கவும். கட்டணம் ₹350. [YAWN]",
    ),
];

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let live = std::env::args().any(|a| a == "--live");

    println!("bulbul-safe · Prescription & Elder-Care Voice Companion\n");
    for (idx, (label, lang, raw)) in REMINDERS.iter().enumerate() {
        let cleaned = sanitize_for_bulbul(
            raw,
            &SanitizeOptions {
                language_code: Some((*lang).into()),
                ..Default::default()
            },
        );
        let chunks = chunk_text(
            &cleaned.text,
            &ChunkOptions {
                max_chars: 180,
                carry_emotion: true,
            },
        );
        println!(
            "[{}] {} ({lang}, {} chunk(s))",
            idx + 1,
            label,
            chunks.len()
        );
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
                REMINDERS[0].2,
                &SpeakOptions {
                    language_code: "en-IN".into(),
                    speaker: Some("ritu_en_medical".into()),
                    pace: 0.94,
                    target_lufs: Some(-16.0),
                    use_crossfade: true,
                    ..Default::default()
                },
                false,
            )
            .await?;
        let out_path = "care_reminder_safe.wav";
        std::fs::write(out_path, &res.audio)?;
        println!(
            "Synthesized {out_path} ({} bytes, {} ms, request_ids={:?})",
            res.audio.len(),
            res.total_ms,
            res.request_ids
        );
    } else {
        println!(
            "Tip: pass --live (with SARVAM_API_KEY set) to synthesize care_reminder_safe.wav."
        );
    }

    Ok(())
}
