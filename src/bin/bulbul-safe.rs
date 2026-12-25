//! `bulbul-safe` CLI — fast terminal tool for searching all 224 `bulbul:v4-pro`
//! voices, sanitizing scripts/textbooks, and narrating long `.txt`/`.md` chapters
//! directly into stitched, clip-checked WAV files.

use bulbul_safe::{
    BulbulSafeClient, SanitizeOptions, SpeakOptions, list_voices, sanitize_for_bulbul,
};
use std::collections::HashMap;
use std::fs;
use std::process;

fn print_help() {
    println!(
        r#"bulbul-safe — Production reliability CLI for Sarvam AI bulbul:v4-pro

USAGE:
  bulbul-safe speak <input.txt> --out chapter.wav [--lang hi-IN] [--speaker shruti_hi_edtech] [--pace 1.0] [--loudness 1.0]
  bulbul-safe speak --text "Hello world" --out hello.wav
  bulbul-safe voices [--lang mr] [--domain narration] [--search shubh]
  bulbul-safe sanitize "<text with HTML, Markdown, or tags>"
"#
    );
}

fn parse_args(args: &[String]) -> (Vec<String>, HashMap<String, String>) {
    let mut positional = Vec::new();
    let mut flags = HashMap::new();
    let mut i = 0;
    while i < args.len() {
        let tok = &args[i];
        if let Some(key) = tok.strip_prefix("--") {
            if let Some(next) = args.get(i + 1)
                && !next.starts_with("--")
            {
                flags.insert(key.to_string(), next.clone());
                i += 2;
                continue;
            }
            flags.insert(key.to_string(), "true".to_string());
            i += 1;
        } else {
            positional.push(tok.clone());
            i += 1;
        }
    }
    (positional, flags)
}

#[tokio::main]
async fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = raw.first().map(String::as_str) else {
        print_help();
        return;
    };
    let (positional, flags) = parse_args(&raw[1..]);

    match cmd {
        "help" | "--help" | "-h" => print_help(),
        "voices" => {
            let matches = list_voices(
                flags.get("lang").map(String::as_str),
                flags.get("domain").map(String::as_str),
                flags
                    .get("search")
                    .or_else(|| positional.first())
                    .map(String::as_str),
            );
            println!("Found {} bulbul:v4-pro voices:\n", matches.len());
            for v in matches {
                println!("  {:<36} lang={:<5} style={}", v.id, v.lang_tag, v.style);
            }
        }
        "sanitize" => {
            let input = flags
                .get("text")
                .cloned()
                .unwrap_or_else(|| positional.join(" "));
            let res = sanitize_for_bulbul(&input, &SanitizeOptions::default());
            println!("{}", serde_json::to_string_pretty(&res).unwrap());
        }
        "speak" => {
            let text = if let Some(t) = flags.get("text") {
                t.clone()
            } else if let Some(path) = positional.first() {
                fs::read_to_string(path).unwrap_or_else(|e| {
                    eprintln!("Failed to read {path}: {e}");
                    process::exit(1);
                })
            } else {
                eprintln!("Provide an input file path or --text \"...\"");
                process::exit(1);
            };

            let out_path = flags
                .get("out")
                .cloned()
                .unwrap_or_else(|| "output.wav".to_string());

            let client = BulbulSafeClient::from_env().unwrap_or_else(|e| {
                eprintln!("Config error: {e}");
                process::exit(1);
            });

            let opts = SpeakOptions {
                language_code: flags
                    .get("lang")
                    .cloned()
                    .unwrap_or_else(|| "en-IN".to_string()),
                speaker: flags.get("speaker").cloned(),
                pace: flags
                    .get("pace")
                    .and_then(|v| v.parse::<f32>().ok())
                    .unwrap_or(1.0),
                loudness: flags
                    .get("loudness")
                    .and_then(|v| v.parse::<f32>().ok())
                    .unwrap_or(1.0),
                ..Default::default()
            };

            println!(
                "Synthesizing via bulbul-safe (max_in_flight={})...",
                client.max_in_flight()
            );
            match client.speak(&text, &opts, false).await {
                Ok(res) => {
                    if let Err(e) = fs::write(&out_path, &res.audio) {
                        eprintln!("Failed to write {out_path}: {e}");
                        process::exit(1);
                    }
                    println!(
                        "\nSaved {out_path} ({:.1} KB)",
                        res.audio.len() as f64 / 1024.0
                    );
                    println!(
                        "Chunks: {} | Total time: {} ms",
                        res.chunks.len(),
                        res.total_ms
                    );
                    if let Some(ref clip) = res.clipping {
                        println!(
                            "Audio QA: duration={:.2}s, peak={:.4}, rms={:.2} dB, clipped={}",
                            clip.duration_sec, clip.peak, clip.rms_db, clip.clipped_samples
                        );
                    }
                    if !res.repairs.is_empty() {
                        println!("Repairs applied:");
                        for r in &res.repairs {
                            println!("  - {r}");
                        }
                    }
                    if !res.warnings.is_empty() {
                        println!("API warnings:");
                        for w in &res.warnings {
                            println!("  - {w}");
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Synthesis failed: {e}");
                    process::exit(1);
                }
            }
        }
        other => {
            eprintln!("Unknown command: {other}");
            print_help();
            process::exit(1);
        }
    }
}
