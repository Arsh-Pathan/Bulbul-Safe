//! Offline-first example: story & explainer narration with broadcast DSP mastering.
//!
//! Demonstrates:
//! - Devanagari danda & Indic grapheme-safe chunking (never splits mid-matra)
//! - Emotion carry across chunks without emitting empty `<whisper> </whisper>` tags
//! - Pure-Rust Hann crossfades, BS.1770-4 gated LUFS normalization, and 4x true-peak limiting
//!
//! Run offline (no API key required; synthesizes two out-of-phase sine chunks locally):
//!   cargo run --example story_podcast_master
//!
//! Synthesize the story live via Sarvam `bulbul:v4-pro`:
//!   cargo run --example story_podcast_master -- --live

use bulbul_safe::{
    BoundaryKind, BulbulSafeClient, ChunkOptions, CrossfadeConfig, SanitizeOptions, SpeakOptions,
    apply_loudness_and_true_peak, chunk_text, sanitize_for_bulbul, stitch_pcm_crossfade,
    wav::encode_wav_pcm16,
};
use std::f64::consts::PI;

const STORY: &str = "<whisper>सुबह के पाँच बजे दशाश्वमेध घाट पर कोहरा धीरे-धीरे गंगा की लहरों से उठ रहा था। \
दूर मंदिर की घंटियाँ और नाव के चप्पुओं की आहट पुराने शहर को जगा रही थीं। \
किनारे पर खड़ी हर नाव मानो रात के किसी शांत रहस्य को सँजोए हुए थी।</whisper>\n\n\
<excited>तभी क्षितिज पर सूरज की पहली किरण फूट पड़ी और पूरा घाट सोने की तरह चमक उठा!</excited> [CHUCKLE]";

fn make_sine_wav(freq_hz: f64, phase_shift: f64, amp: f64, sr: u32, secs: f64) -> Vec<u8> {
    let n = (sr as f64 * secs) as usize;
    let samples: Vec<f64> = (0..n)
        .map(|i| amp * (2.0 * PI * freq_hz * (i as f64 / sr as f64) + phase_shift).sin())
        .collect();
    encode_wav_pcm16(sr, 1, &samples)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let live = std::env::args().any(|a| a == "--live");

    let san = sanitize_for_bulbul(
        STORY,
        &SanitizeOptions {
            language_code: Some("hi-IN".into()),
            ..Default::default()
        },
    );
    let chunks = chunk_text(
        &san.text,
        &ChunkOptions {
            max_chars: 140,
            carry_emotion: true,
        },
    );

    println!("bulbul-safe · Story & Podcast DSP Mastering Example\n");
    println!("Sanitized chunks ({}):", chunks.len());
    for ch in &chunks {
        println!(
            "  [{}] {} chars | emotion={} | boundary={:?} | {}",
            ch.index + 1,
            ch.chars,
            ch.emotion,
            ch.boundary,
            ch.text
        );
    }

    // Offline DSP proof: stitch two out-of-phase 22050 Hz sine chunks and master to -16 LUFS.
    let part_a = make_sine_wav(440.0, 0.0, 0.92, 22_050, 0.5);
    let part_b = make_sine_wav(440.0, PI, 0.92, 22_050, 0.5);
    let stitched = stitch_pcm_crossfade(
        &[part_a, part_b],
        &[BoundaryKind::Sentence, BoundaryKind::End],
        Some(0.0),
        &CrossfadeConfig::default(),
    )?;
    let (_, applied, before, after) = apply_loudness_and_true_peak(&stitched, Some(-16.0), -1.0)?;

    println!(
        "\nOffline DSP master (applied={applied}):\n  Before: {:.2} LUFS | {:.2} dBTP | peak={:.4}\n  After:  {:.2} LUFS | {:.2} dBTP | peak={:.4}",
        before.integrated_lufs,
        before.true_peak_dbtp,
        before.sample_peak,
        after.integrated_lufs,
        after.true_peak_dbtp,
        after.sample_peak
    );

    if live {
        let client = BulbulSafeClient::from_env()?;
        let res = client
            .speak(
                STORY,
                &SpeakOptions {
                    language_code: "hi-IN".into(),
                    speaker: Some("roopa_hi_narration".into()),
                    target_lufs: Some(-16.0),
                    use_crossfade: true,
                    ..Default::default()
                },
                false,
            )
            .await?;
        let out_path = "story_mastered.wav";
        std::fs::write(out_path, &res.audio)?;
        println!(
            "\nSynthesized {out_path} ({} bytes, {} ms, request_ids={:?})",
            res.audio.len(),
            res.total_ms,
            res.request_ids
        );
    } else {
        println!("\nTip: pass --live (with SARVAM_API_KEY set) to synthesize story_mastered.wav.");
    }

    Ok(())
}
