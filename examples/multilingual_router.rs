//! Offline example: multilingual routing, codec guards, and 224-voice inspection.
//!
//! Demonstrates how `bulbul-safe` prevents HTTP 400 errors across rapid multilingual
//! voice switching (like fitness coaches, 3D tutors, and regional assistants):
//! - Assamese (`as-IN`) selects an Assamese voice and routes via `bn-IN`
//! - Malayalam (`ml-IN`) and Odia (`od-IN`) fall back cleanly to valid Pro voices
//! - OPUS `22050 Hz` upgrades automatically to `24000 Hz`
//! - HTTP streaming `32000 Hz` clamps automatically to `24000 Hz`
//! - Loudness `2.5` clamps safely to `1.5` to prevent hard PCM clipping
//!
//! Run offline (zero API key required):
//!   cargo run --example multilingual_router

use bulbul_safe::{
    ApiMode, BulbulSafeClient, ClientConfig, PRO_SPEAKERS, SUPPORTED_LANGUAGES, SpeakOptions,
    list_voices, recommended_reader,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = BulbulSafeClient::new(ClientConfig::new("offline-dry-run"))?;

    println!("bulbul-safe · Multilingual Router & Guard Preview");
    println!(
        "Validated Pro speaker catalog: {} voices\n",
        PRO_SPEAKERS.len()
    );

    println!(
        "Language routing table ({} languages):",
        SUPPORTED_LANGUAGES.len()
    );
    for lang in SUPPORTED_LANGUAGES {
        let count = list_voices(Some(lang.code), None, None).len();
        let rec = recommended_reader(lang.code);
        let note = lang.note.unwrap_or("native Pro route");
        println!(
            "  {:5} | {:15} | {:2} voices | default={:26} | {}",
            lang.code, lang.name, count, rec, note
        );
    }

    println!("\nPre-flight guard demonstrations:");
    let cases = [
        (
            "Assamese + clipping loudness",
            SpeakOptions {
                language_code: "as-IN".into(),
                loudness: 2.5,
                ..Default::default()
            },
        ),
        (
            "OPUS at invalid 22050 Hz",
            SpeakOptions {
                language_code: "hi-IN".into(),
                output_audio_codec: "opus".into(),
                speech_sample_rate: 22050,
                ..Default::default()
            },
        ),
        (
            "HTTP stream at 32000 Hz",
            SpeakOptions {
                language_code: "ta-IN".into(),
                mode: ApiMode::Stream,
                speech_sample_rate: 32000,
                ..Default::default()
            },
        ),
    ];

    for (label, opts) in cases {
        let prepared = client.prepare_request("Namaste!", &opts);
        println!("  [{label}]");
        println!(
            "    -> lang={} speaker={} sr={}Hz loudness={:.1}",
            prepared.payload.language_code,
            prepared.payload.speaker,
            prepared.payload.speech_sample_rate,
            prepared.payload.loudness
        );
        for g in &prepared.guards {
            println!("    guard: {g}");
        }
    }

    Ok(())
}
