//! Offline-first example: multi-product Sarvam pipeline
//! (`sarvam-prism` -> `bulbul-safe` -> `bulbul:v4-pro`).
//!
//! Shows how Sarvam Prism (`POST /v2/systemone`, `output_tokens: 0`) classifies
//! domain, STEM expansion need, and raw-TTS hazard level before `bulbul-safe`
//! picks the voice, normalizes text, chunks safely, and synthesizes audio.
//!
//! Run offline (no API key required):
//!   cargo run --example prism_director_pipeline
//!
//! Run live against Sarvam Prism + `bulbul:v4-pro`:
//!   cargo run --example prism_director_pipeline -- --live

use bulbul_safe::{
    BulbulSafeClient, ChunkOptions, SanitizeOptions, SarvamCompanionClient, SpeakOptions,
    chunk_text, sanitize_for_bulbul,
};

const SAMPLES: &[(&str, &str, &str)] = &[
    (
        "NCERT Optics Note",
        "en-IN",
        "<b>[NCERT] Exam Tip:</b> For a thin lens, 1/f = 1/v - 1/u. At 100°C water boils; kinetic energy KE = 1/2 mv^2 scales ≥ 4× when speed doubles.",
    ),
    (
        "IRCTC Hindi Announcement",
        "hi-IN",
        "यात्रीगण कृपया ध्यान दें | दिल्ली-मुंबई राजधानी एक्सप्रेस का किराया ₹2,450 है और 5% छूट मिलती है। आज तापमान 38°C है।",
    ),
    (
        "RBI UPI Fraud Alert",
        "en-IN",
        "Dr. Kulkarni received ₹1,25,000.50 on 14/08/2026 (IFSC: SBIN0001234). OTP is 482910. Report: https://cybercrime.gov.in/report?id=99",
    ),
    (
        "Marathi Mandi Advisory",
        "mr-IN",
        "<b>हवामान इशारा:</b> नाशिकमध्ये तापमान 34°C आणि कांद्याचा भाव ₹2,400 प्रति क्विंटल. [YAWN]",
    ),
];

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = dotenvy::dotenv();
    let live = std::env::args().any(|a| a == "--live");
    println!("bulbul-safe · Sarvam Prism Auto-Director Pipeline\n");

    if !live {
        for (label, lang, text) in SAMPLES {
            let san = sanitize_for_bulbul(
                text,
                &SanitizeOptions {
                    language_code: Some((*lang).to_string()),
                    ..Default::default()
                },
            );
            let chunks = chunk_text(
                &san.text,
                &ChunkOptions {
                    max_chars: 440,
                    carry_emotion: true,
                },
            );
            println!("[{label}] lang={lang} | {} chunk(s)", chunks.len());
            println!("  SAFE:  {}", san.text);
            println!("  RULES: {}", san.repairs.join(", "));
            println!(
                "  NEXT:  POST /v2/systemone (sarvam-prism) selects domain voice, STEM toggle & hazard score.\n"
            );
        }
        println!(
            "Tip: pass --live (with SARVAM_API_KEY set) to run real Prism routing + synthesis."
        );
        return Ok(());
    }

    let api_key = std::env::var("SARVAM_API_KEY")?;
    let companion = SarvamCompanionClient::new(&api_key)?;
    let mut first_speaker = None;
    let mut first_stem = true;

    for (idx, (label, lang, text)) in SAMPLES.iter().enumerate() {
        let analysis = companion.prism_analyze_tts(text, lang).await?;
        println!(
            "[{label}] domain={} ({:.0}%) | STEM={:.0}% | hazard={}/2 | speaker={}",
            analysis.domain,
            analysis.domain_confidence * 100.0,
            analysis.needs_stem_prob * 100.0,
            analysis.hazard_level,
            analysis.recommended_speaker
        );
        if idx == 0 {
            first_speaker = Some(analysis.recommended_speaker);
            first_stem = analysis.needs_stem_prob >= 0.5;
        }
    }

    let client = BulbulSafeClient::from_env()?;
    let (label, lang, text) = SAMPLES[0];
    let res = client
        .speak(
            text,
            &SpeakOptions {
                language_code: lang.into(),
                speaker: first_speaker,
                target_lufs: Some(-16.0),
                use_crossfade: true,
                sanitize: SanitizeOptions {
                    normalize_textbook: first_stem,
                    ..Default::default()
                },
                ..Default::default()
            },
            false,
        )
        .await?;
    let out_path = "prism_directed.wav";
    std::fs::write(out_path, &res.audio)?;
    println!(
        "\nSynthesized [{label}] -> {out_path} ({} bytes, {} ms, request_ids={:?})",
        res.audio.len(),
        res.total_ms,
        res.request_ids
    );
    Ok(())
}
