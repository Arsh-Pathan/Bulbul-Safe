//! `bulbul-safe` CLI — fast terminal tool for searching all 224 `bulbul:v4-pro`
//! voices, sanitizing scripts/textbooks, narrating single or batched chapters,
//! and running live Pre-GA diagnostic audit probes against `api.sarvam.ai`.

use bulbul_safe::{
    ApiMode, BulbulSafeClient, ClientConfig, SanitizeOptions, SarvamCompanionClient, SpeakOptions,
    inspect_wav_clipping, list_voices, sanitize_for_bulbul,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

fn print_help() {
    println!(
        r#"bulbul-safe — Production reliability CLI for Sarvam AI bulbul:v4-pro

USAGE:
  bulbul-safe speak <input.txt|.md|.html> --out chapter.wav [--lang hi-IN] [--speaker shruti_hi_edtech] [--pace 1.0] [--loudness 1.0]
  bulbul-safe speak --text "Hello world" --out hello.wav
  bulbul-safe batch <input_dir> --out <output_dir> [--lang en-IN] [--speaker shubh_en_audiobook] [--pace 1.0]
  bulbul-safe audit [--out audit-run.json]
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

async fn run_batch(input_dir: &str, out_dir: &str, flags: &HashMap<String, String>) {
    let src = Path::new(input_dir);
    if !src.is_dir() {
        eprintln!("Input directory does not exist: {input_dir}");
        process::exit(1);
    }
    let dst = Path::new(out_dir);
    if let Err(e) = fs::create_dir_all(dst) {
        eprintln!("Failed to create output dir {out_dir}: {e}");
        process::exit(1);
    }

    let mut files: Vec<PathBuf> = fs::read_dir(src)
        .unwrap_or_else(|e| {
            eprintln!("Failed to read {input_dir}: {e}");
            process::exit(1);
        })
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && matches!(
                    p.extension()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_lowercase())
                        .as_deref(),
                    Some("txt" | "md" | "html" | "htm")
                )
        })
        .collect();
    files.sort();

    if files.is_empty() {
        eprintln!("No .txt/.md/.html files found in {input_dir}");
        process::exit(1);
    }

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
        "Batch processing {} files from {input_dir} -> {out_dir} (max_in_flight={})...",
        files.len(),
        client.max_in_flight()
    );

    let mut entries = Vec::new();
    for (idx, file) in files.iter().enumerate() {
        let name = file.file_name().and_then(|s| s.to_str()).unwrap_or("file");
        let stem = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("output");
        let raw = match fs::read_to_string(file) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("  [{}/{}] {name}: read error: {e}", idx + 1, files.len());
                entries.push(json!({ "file": name, "ok": false, "error": e.to_string() }));
                continue;
            }
        };

        match client.speak(&raw, &opts, false).await {
            Ok(res) => {
                let out_wav = dst.join(format!("{stem}.wav"));
                if let Err(e) = fs::write(&out_wav, &res.audio) {
                    eprintln!("  [{}/{}] {name}: write error: {e}", idx + 1, files.len());
                    entries.push(json!({ "file": name, "ok": false, "error": e.to_string() }));
                    continue;
                }
                let dur = res.clipping.as_ref().map(|c| c.duration_sec).unwrap_or(0.0);
                let clipped = res
                    .clipping
                    .as_ref()
                    .map(|c| c.clipped_samples)
                    .unwrap_or(0);
                println!(
                    "  [{}/{}] {name} -> {stem}.wav ({dur:.2}s, {} chunks, clipped={clipped}, repairs={})",
                    idx + 1,
                    files.len(),
                    res.chunks.len(),
                    res.repairs.len()
                );
                entries.push(json!({
                    "file": name,
                    "output_wav": out_wav.to_string_lossy(),
                    "ok": true,
                    "audio_bytes": res.audio.len(),
                    "total_ms": res.total_ms,
                    "telemetry": res.telemetry,
                    "clipping": res.clipping,
                    "repairs": res.repairs,
                    "warnings": res.warnings,
                    "request_ids": res.request_ids,
                }));
            }
            Err(e) => {
                eprintln!("  [{}/{}] {name}: ERROR {e}", idx + 1, files.len());
                entries.push(json!({ "file": name, "ok": false, "error": e.to_string() }));
            }
        }
    }

    let report = json!({
        "input_dir": input_dir,
        "output_dir": out_dir,
        "total_files": files.len(),
        "succeeded": entries.iter().filter(|e| e["ok"] == true).count(),
        "entries": entries,
    });
    let report_path = dst.join("batch-report.json");
    if let Err(e) = fs::write(&report_path, serde_json::to_string_pretty(&report).unwrap()) {
        eprintln!("Warning: could not write batch-report.json: {e}");
    } else {
        println!("\nWrote report: {}", report_path.display());
    }
}

async fn run_audit(out_file: Option<&str>) {
    let base_cfg = ClientConfig::from_env().unwrap_or_else(|e| {
        eprintln!("Config error: {e}");
        process::exit(1);
    });
    let api_key = base_cfg.api_key.clone();
    let companion = SarvamCompanionClient::new(&api_key).unwrap();

    // Unclamped/unbounded client specifically for probing raw API behavior
    let mut raw_cfg = ClientConfig::new(&api_key);
    raw_cfg.max_in_flight = 8;
    raw_cfg.max_retries = 0;
    raw_cfg.clamp_loudness = false;
    let raw_client = BulbulSafeClient::new(raw_cfg).unwrap();

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut checks: Vec<Value> = Vec::new();
    println!("Running live bulbul:v4-pro Pre-GA audit probes...\n");

    // 1. 5x Parallel Concurrency Probe
    let mut handles = Vec::new();
    for i in 1..=5 {
        let c = raw_client.clone();
        handles.push(tokio::spawn(async move {
            let opts = SpeakOptions {
                language_code: "en-IN".to_string(),
                speaker: Some("aparna_en_companion".to_string()),
                ..Default::default()
            };
            c.synthesize_chunk(
                &format!("<happy>Audit concurrency probe {i}.</happy>"),
                &opts,
            )
            .await
            .map(|(_, r, _)| ("200".to_string(), r.request_id))
            .unwrap_or_else(|e| (e.to_string(), None))
        }));
    }
    let mut ok_count = 0usize;
    let mut hit_429 = false;
    let mut conc_details = Vec::new();
    for h in handles {
        let (status, rid) = h.await.unwrap();
        if status == "200" {
            ok_count += 1;
        } else if status.contains("429") {
            hit_429 = true;
        }
        conc_details.push(json!({ "status": status, "request_id": rid }));
    }
    println!("  [1/6] Concurrency 5x:   {ok_count}/5 succeeded, hit_429={hit_429}");
    checks.push(json!({
        "probe": "concurrency_5x",
        "succeeded": ok_count,
        "hit_429": hit_429,
        "details": conc_details,
    }));

    // 2. Unsupported [BRACKET] tag probe + Saaras round-trip
    let bracket_text = "A [CHUCKLE] B [YAWN] C.";
    let bracket_res = raw_client
        .synthesize_chunk(
            bracket_text,
            &SpeakOptions {
                language_code: "en-IN".into(),
                speaker: Some("aparna_en_companion".into()),
                ..Default::default()
            },
        )
        .await;
    let bracket_entry = match bracket_res {
        Ok((wav, rep, _)) => {
            let heard = companion
                .transcribe(wav, "bracket.wav", "audio/wav", Some("en-IN"))
                .await
                .map(|t| t.transcript)
                .unwrap_or_else(|e| format!("[STT error: {e}]"));
            println!(
                "  [2/6] Bracket tags:     heard=\"{heard}\" | warnings={:?}",
                rep.warnings
            );
            json!({ "probe": "unsupported_brackets", "input": bracket_text, "heard": heard, "warnings": rep.warnings, "request_id": rep.request_id })
        }
        Err(e) => {
            println!("  [2/6] Bracket tags:     ERROR {e}");
            json!({ "probe": "unsupported_brackets", "error": e.to_string() })
        }
    };
    checks.push(bracket_entry);

    // 3. HTML tag leakage probe + Saaras round-trip
    let html_text = "<b>bold text</b> check.";
    let html_res = raw_client
        .synthesize_chunk(
            html_text,
            &SpeakOptions {
                language_code: "en-IN".into(),
                speaker: Some("aparna_en_companion".into()),
                ..Default::default()
            },
        )
        .await;
    let html_entry = match html_res {
        Ok((wav, rep, _)) => {
            let heard = companion
                .transcribe(wav, "html.wav", "audio/wav", Some("en-IN"))
                .await
                .map(|t| t.transcript)
                .unwrap_or_else(|e| format!("[STT error: {e}]"));
            println!(
                "  [3/6] HTML tag leak:    heard=\"{heard}\" | warnings={:?}",
                rep.warnings
            );
            json!({ "probe": "html_literal_readout", "input": html_text, "heard": heard, "warnings": rep.warnings, "request_id": rep.request_id })
        }
        Err(e) => {
            println!("  [3/6] HTML tag leak:    ERROR {e}");
            json!({ "probe": "html_literal_readout", "error": e.to_string() })
        }
    };
    checks.push(html_entry);

    // 4. Loudness 1.0 vs 2.5 hard PCM clipping probe on <shout>
    let mut clip_results = Vec::new();
    for ld in [1.0f32, 2.5f32] {
        let res = raw_client
            .synthesize_chunk(
                "<shout>UNBELIEVABLE FINISH RIGHT AT THE BUZZER!</shout>",
                &SpeakOptions {
                    language_code: "en-IN".into(),
                    speaker: Some("ashwin_en_sports_energetic".into()),
                    loudness: ld,
                    ..Default::default()
                },
            )
            .await;
        match res {
            Ok((wav, rep, _)) => {
                let clip = inspect_wav_clipping(&wav).ok();
                let cs = clip.as_ref().map(|c| c.clipped_samples).unwrap_or(0);
                let pk = clip.as_ref().map(|c| c.peak).unwrap_or(0.0);
                println!("  [4/6] Clip loudness {ld}: peak={pk:.4}, clipped_samples={cs}");
                clip_results.push(json!({ "loudness": ld, "clipping": clip, "warnings": rep.warnings, "request_id": rep.request_id }));
            }
            Err(e) => {
                println!("  [4/6] Clip loudness {ld}: ERROR {e}");
                clip_results.push(json!({ "loudness": ld, "error": e.to_string() }));
            }
        }
    }
    checks.push(json!({ "probe": "loudness_clipping", "results": clip_results }));

    // 5. Cold HTTP streaming timing (unique text to avoid cache)
    let mut byte_count = 0usize;
    let stream_opts = SpeakOptions {
        mode: ApiMode::Stream,
        language_code: "en-IN".into(),
        speaker: Some("shubh_en_audiobook".into()),
        output_audio_codec: "mp3".into(),
        ..Default::default()
    };
    let stream_entry = match raw_client
        .synthesize_stream_with_callback(
            &format!("Cold stream timing audit probe {ts} measuring true first audio byte."),
            &stream_opts,
            |bytes| byte_count += bytes.len(),
        )
        .await
    {
        Ok((rep, _)) => {
            println!(
                "  [5/6] Cold HTTP stream: headers={}ms, first_chunk={}ms, total={}ms, bytes={byte_count}",
                rep.headers_ms, rep.first_chunk_ms, rep.latency_ms
            );
            json!({
                "probe": "cold_http_stream",
                "headers_ms": rep.headers_ms,
                "first_chunk_ms": rep.first_chunk_ms,
                "total_ms": rep.latency_ms,
                "bytes": byte_count,
                "warnings": rep.warnings,
                "request_id": rep.request_id,
            })
        }
        Err(e) => {
            println!("  [5/6] Cold HTTP stream: ERROR {e}");
            json!({ "probe": "cold_http_stream", "error": e.to_string() })
        }
    };
    checks.push(stream_entry);

    // 6. Undocumented Assamese (bn-IN workaround) & Gujarati voice check
    let gu_res = raw_client
        .synthesize_chunk(
            "નમસ્તે! આ બુલબુલ પ્રો ઓડિટ ટેસ્ટ છે.",
            &SpeakOptions {
                language_code: "gu-IN".into(),
                speaker: Some("pooja_gu_conversational".into()),
                ..Default::default()
            },
        )
        .await;
    let as_bn_res = raw_client
        .synthesize_chunk(
            "নমস্কাৰ, আপুনি কেনে আছে?",
            &SpeakOptions {
                language_code: "bn-IN".into(),
                speaker: Some("kangkana_as_conversational".into()),
                ..Default::default()
            },
        )
        .await;
    let gu_ok = gu_res.is_ok();
    let as_bn_ok = as_bn_res.is_ok();
    println!("  [6/6] Hidden voices:    gujarati_ok={gu_ok}, assamese_via_bn_ok={as_bn_ok}");
    checks.push(json!({
        "probe": "hidden_voices",
        "gujarati_ok": gu_ok,
        "gujarati_request_id": gu_res.as_ref().ok().and_then(|(_, r, _)| r.request_id.clone()),
        "assamese_via_bn_ok": as_bn_ok,
        "assamese_request_id": as_bn_res.as_ref().ok().and_then(|(_, r, _)| r.request_id.clone()),
    }));

    let summary = json!({
        "timestamp_unix": ts,
        "model": "bulbul:v4-pro",
        "checks": checks,
    });

    if let Some(path) = out_file {
        if let Err(e) = fs::write(path, serde_json::to_string_pretty(&summary).unwrap()) {
            eprintln!("Warning: could not write {path}: {e}");
        } else {
            println!("\nSaved full audit JSON to {path}");
        }
    }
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
        "batch" => {
            let Some(in_dir) = positional.first() else {
                eprintln!("Usage: bulbul-safe batch <input_dir> --out <output_dir>");
                process::exit(1);
            };
            let out_dir = flags.get("out").map(String::as_str).unwrap_or("outputs");
            run_batch(in_dir, out_dir, &flags).await;
        }
        "audit" => {
            run_audit(flags.get("out").map(String::as_str)).await;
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
                        "Chunks: {} | Avg chunk: {} ms | Retries: {} | Total time: {} ms",
                        res.telemetry.total_chunks,
                        res.telemetry.avg_chunk_ms,
                        res.telemetry.total_retries,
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
