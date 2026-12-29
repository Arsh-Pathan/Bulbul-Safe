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
            "Assamese ferry advisory + clipping loudness",
            "নমস্কাৰ! গুৱাহাটীৰ ব্ৰহ্মপুত্ৰ ঘাটত ফেৰী সেৱা পুৱা ৭ বজাৰ পৰা চলিব।",
            SpeakOptions {
                language_code: "as-IN".into(),
                loudness: 2.5,
                ..Default::default()
            },
        ),
        (
            "Hindi IRCTC + OPUS 22050 Hz",
            "यात्रीगण कृपया ध्यान दें, राजधानी एक्सप्रेस प्लेटफ़ॉर्म 4 पर आ रही है।",
            SpeakOptions {
                language_code: "hi-IN".into(),
                output_audio_codec: "opus".into(),
                speech_sample_rate: 22050,
                ..Default::default()
            },
        ),
        (
            "Tamil Metro + HTTP stream 32000 Hz",
            "சென்னை மெட்ரோ: வெப்பநிலை 34°C, டிக்கெட் விலை ₹40.",
            SpeakOptions {
                language_code: "ta-IN".into(),
                mode: ApiMode::Stream,
                speech_sample_rate: 32000,
                ..Default::default()
            },
        ),
        (
            "Malayalam cross-voice fallback",
            "നമസ്കാരം! ഇന്നത്തെ കാലാവസ്ഥാ അറിയിപ്പ് ശ്രദ്ധിക്കുക.",
            SpeakOptions {
                language_code: "ml-IN".into(),
                ..Default::default()
            },
        ),
    ];

    for (label, sample, opts) in cases {
        let cleaned = bulbul_safe::sanitize_for_bulbul(
            sample,
            &bulbul_safe::SanitizeOptions {
                language_code: Some(opts.language_code.clone()),
                ..Default::default()
            },
        );
        let prepared = client.prepare_request(&cleaned.text, &opts);
        println!("  [{label}]");
        println!(
            "    -> lang={} speaker={} sr={}Hz loudness={:.1}",
            prepared.payload.language_code,
            prepared.payload.speaker,
            prepared.payload.speech_sample_rate,
            prepared.payload.loudness
        );
        println!("    text: {}", prepared.payload.text);
        for g in &prepared.guards {
            println!("    guard: {g}");
        }
    }

    Ok(())
}
