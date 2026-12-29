//! Offline-first example: guarding messy LLM outputs for voice agents & dev mentors.
//!
//! Addresses failure modes reported by hackathon voice-agent builders:
//! - Markdown headings, code fences, inline code, and bullets spoken literally
//! - Escaped emotion/alias injection (`&lt;angry &gt;`, `&lt;furious&gt;`)
//! - Math expressions with `<`, `>`, and `=` (`if x<b and y=1>`) accidentally stripped
//! - Oversized replies exceeding the 500-char `bulbul:v4-pro` limit
//!
//! Run offline (no API key required):
//!   cargo run --example voice_agent_guard
//!
//! Stream chunk #1 live via `/text-to-speech/stream`:
//!   cargo run --example voice_agent_guard -- --live

use bulbul_safe::{
    BulbulSafeClient, ChunkOptions, SanitizeOptions, SpeakOptions, chunk_text, sanitize_for_bulbul,
};

const LLM_REPLY: &str = r#"### Rate-Limit Fix
**Check** your retry logic! &lt;angry &gt;Never ignore HTTP 429s.&lt;/angry &gt;
```rust
let max_inflight = 4;
if in_flight < max_inflight { dispatch(); }
```
| Status | Action |
| --- | --- |
| 429 | Honor Retry-After |
| 503 | Open circuit breaker |
- Keep `if x<4 and y=1>` intact and never read `<shout>` from docs. [YAWN]
- Spoken replies stay crisp so IVR callers hear the fix right away. [CHUCKLE]"#;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let live = std::env::args().any(|a| a == "--live");

    let sanitized = sanitize_for_bulbul(LLM_REPLY, &SanitizeOptions::default());
    let chunks = chunk_text(
        &sanitized.text,
        &ChunkOptions {
            max_chars: 180,
            carry_emotion: true,
        },
    );

    println!("bulbul-safe · Voice Agent & Dev Mentor LLM Guard\n");
    println!(
        "Sanitized text ({} chars):\n{}\n",
        sanitized.char_count, sanitized.text
    );
    println!("Applied guards ({}):", sanitized.repairs.len());
    for r in &sanitized.repairs {
        println!("  - {r}");
    }
    println!("\nChunk plan (max_chars=180, carry_emotion=true):");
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

    if live {
        let client = BulbulSafeClient::from_env()?;
        let mut received = 0usize;
        let (report, guards) = client
            .synthesize_stream_with_callback(
                &chunks[0].text,
                &SpeakOptions {
                    language_code: "en-IN".into(),
                    output_audio_codec: "mp3".into(),
                    speech_sample_rate: 24000,
                    ..Default::default()
                },
                |bytes| {
                    received += bytes.len();
                },
            )
            .await?;
        println!(
            "\nStreamed {} bytes | TTFB={}ms | headers={}ms | req_id={:?} | guards={:?}",
            received, report.first_chunk_ms, report.headers_ms, report.request_id, guards
        );
    } else {
        println!("\nTip: pass --live (with SARVAM_API_KEY set) to stream chunk #1.");
    }

    Ok(())
}
