//! `bulbul-safe` CLI — fast terminal tool for searching all 224 `bulbul:v4-pro`
//! voices, parsing PDFs/scans via Sarvam Document AI, sanitizing scripts/textbooks,
//! narrating single or batched chapters, and running 10 live Pre-GA diagnostic probes.

use bulbul_safe::{
    ApiMode, BulbulSafeClient, ClientConfig, SanitizeOptions, SarvamCompanionClient, SpeakOptions,
    TranslateStyle, inspect_wav_clipping, list_voices, sanitize_for_bulbul, wav::parse_wav,
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

fn print_help() {
    println!(
        r#"bulbul-safe — Production reliability CLI for Sarvam AI bulbul:v4-pro

USAGE:
  bulbul-safe speak <input.txt|.md|.html|.pdf|image> --out chapter.wav [--lang hi-IN] [--speaker shruti_hi_edtech] [--mode rest|stream] [--codec wav|mp3|opus] [--pace 1.0] [--pitch 0.0] [--loudness 1.0] [--dict-id p_...] [--translate hi-IN]
  bulbul-safe speak --text "Hello world" --out hello.wav [--mode stream] [--codec mp3]
  bulbul-safe parse <file.pdf|.png|.jpg|.webp> [--lang en-IN] [--out extracted.txt]
  bulbul-safe batch <input_dir> --out <output_dir> [--lang en-IN] [--speaker shubh_en_audiobook] [--pace 1.0]
  bulbul-safe audit [--out audit-evidence.json]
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

fn doc_mime_for_path(path: &Path) -> Option<&'static str> {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("pdf") => Some("application/pdf"),
        Some("png") => Some("image/png"),
        Some("jpg" | "jpeg") => Some("image/jpeg"),
        Some("webp") => Some("image/webp"),
        _ => None,
    }
}

fn rms_db_window(samples: &[i16]) -> f64 {
    if samples.is_empty() {
        return -60.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let n = s as f64 / 32_768.0;
            n * n
        })
        .sum();
    let rms = (sum_sq / samples.len() as f64).sqrt();
    if rms > 1e-6 {
        ((20.0 * rms.log10()) * 100.0).round() / 100.0
    } else {
        -60.0
    }
}

fn measure_whisper_drift(wav: &[u8]) -> Value {
    let Ok(parsed) = parse_wav(wav) else {
        return json!({ "error": "invalid wav" });
    };
    if parsed.bits_per_sample != 16 {
        return json!({ "error": "unsupported bit depth" });
    }
    let samples: Vec<i16> = parsed
        .pcm
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b))
        .collect();
    if samples.len() < 4000 {
        return json!({ "duration_sec": parsed.duration_sec, "samples": samples.len() });
    }
    let third = samples.len() / 3;
    let start_db = rms_db_window(&samples[..third]);
    let end_db = rms_db_window(&samples[samples.len() - third..]);
    let overall_db = rms_db_window(&samples);
    json!({
        "duration_sec": parsed.duration_sec,
        "overall_rms_db": overall_db,
        "start_third_rms_db": start_db,
        "end_third_rms_db": end_db,
        "end_minus_start_db": ((end_db - start_db) * 100.0).round() / 100.0,
    })
}

async fn run_parse(path_str: &str, flags: &HashMap<String, String>) {
    let path = Path::new(path_str);
    let Some(mime) = doc_mime_for_path(path) else {
        eprintln!(
            "Unsupported document format for parse: {path_str} (expected .pdf/.png/.jpg/.webp)"
        );
        process::exit(1);
    };
    let bytes = fs::read(path).unwrap_or_else(|e| {
        eprintln!("Failed to read {path_str}: {e}");
        process::exit(1);
    });
    let cfg = ClientConfig::from_env().unwrap_or_else(|e| {
        eprintln!("Config error: {e}");
        process::exit(1);
    });
    let companion = SarvamCompanionClient::new(&cfg.api_key).unwrap();
    let lang = flags.get("lang").map(String::as_str).unwrap_or("en-IN");
    let filename = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("document.pdf");

    println!("Parsing {filename} via Sarvam Document AI (language={lang})...");
    match companion.parse_document(bytes, filename, mime, lang).await {
        Ok(res) => {
            println!(
                "Job ID: {} | Pages: {} | Blocks: {} | Chars: {}",
                res.job_id,
                res.pages_processed,
                res.blocks_count,
                res.text.chars().count()
            );
            if !res.warnings.is_empty() {
                println!("Warnings: {:?}", res.warnings);
            }
            if let Some(out_path) = flags.get("out") {
                if let Err(e) = fs::write(out_path, &res.text) {
                    eprintln!("Failed to write {out_path}: {e}");
                    process::exit(1);
                }
                println!("Saved extracted text to {out_path}");
            } else {
                println!("\n{}", res.text);
            }
        }
        Err(e) => {
            eprintln!("Document AI parse failed: {e}");
            process::exit(1);
        }
    }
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
        pitch: flags
            .get("pitch")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(0.0),
        loudness: flags
            .get("loudness")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(1.0),
        dict_id: flags.get("dict-id").cloned(),
        ..Default::default()
    };

    // Detect stem collisions (e.g. ch1.txt + ch1.md) up front so outputs never overwrite each other.
    let mut stem_counts: HashMap<String, usize> = HashMap::new();
    for file in &files {
        let stem = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("output")
            .to_string();
        *stem_counts.entry(stem).or_insert(0) += 1;
    }
    let mut used_names: HashSet<String> = HashSet::new();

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
        let ext = file
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_lowercase();
        let base_out = if stem_counts.get(stem).copied().unwrap_or(0) > 1 {
            format!("{stem}_{ext}")
        } else {
            stem.to_string()
        };
        let mut final_stem = base_out.clone();
        let mut suffix = 2usize;
        while used_names.contains(&final_stem) {
            final_stem = format!("{base_out}_{suffix}");
            suffix += 1;
        }
        used_names.insert(final_stem.clone());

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
                let out_wav = dst.join(format!("{final_stem}.wav"));
                if let Err(e) = fs::write(&out_wav, &res.audio) {
                    eprintln!("  [{}/{}] {name}: write error: {e}", idx + 1, files.len());
                    entries.push(json!({ "file": name, "ok": false, "error": e.to_string() }));
                    continue;
                }
                let dur = res.clipping.as_ref().map(|c| c.duration_sec).unwrap_or(0.0);
                let clipped = res
                    .clipping
                    .as_ref()
                    .map(|c| c.raw_clipped_samples)
                    .unwrap_or(0);
                println!(
                    "  [{}/{}] {name} -> {final_stem}.wav ({dur:.2}s, {} chunks, raw_clipped={clipped}, repairs={})",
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
    let raw_http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap();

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
    println!("Running 10 live bulbul:v4-pro Pre-GA audit probes...\n");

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
                &format!("<happy>Audit concurrency probe {i} at {ts}.</happy>"),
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
    println!("  [1/10] Concurrency 5x:       {ok_count}/5 succeeded, hit_429={hit_429}");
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
                "  [2/10] Bracket tags:         heard=\"{heard}\" | warnings={:?}",
                rep.warnings
            );
            json!({ "probe": "unsupported_brackets", "input": bracket_text, "heard": heard, "warnings": rep.warnings, "request_id": rep.request_id })
        }
        Err(e) => {
            println!("  [2/10] Bracket tags:         ERROR {e}");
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
                "  [3/10] HTML tag leak:        heard=\"{heard}\" | warnings={:?}",
                rep.warnings
            );
            json!({ "probe": "html_literal_readout", "input": html_text, "heard": heard, "warnings": rep.warnings, "request_id": rep.request_id })
        }
        Err(e) => {
            println!("  [3/10] HTML tag leak:        ERROR {e}");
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
                println!("  [4/10] Clip loudness {ld}:    peak={pk:.4}, clipped_samples={cs}");
                clip_results.push(json!({ "loudness": ld, "clipping": clip, "warnings": rep.warnings, "request_id": rep.request_id }));
            }
            Err(e) => {
                println!("  [4/10] Clip loudness {ld}:    ERROR {e}");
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
                "  [5/10] Cold HTTP stream:     headers={}ms, first_chunk={}ms, total={}ms, bytes={byte_count}",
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
            println!("  [5/10] Cold HTTP stream:     ERROR {e}");
            json!({ "probe": "cold_http_stream", "error": e.to_string() })
        }
    };
    checks.push(stream_entry);

    // 6. Regional & hidden voices: gu-IN, raw as-IN (400), as-IN via bn-IN (200), ml-IN, od-IN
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
    let as_raw_resp = raw_http
        .post("https://api.sarvam.ai/text-to-speech")
        .header("api-subscription-key", &api_key)
        .json(&json!({
            "text": "নমস্কাৰ, আপুনি কেনে আছে?",
            "language_code": "as-IN",
            "model": "bulbul:v4-pro",
            "speaker": "kangkana_as_conversational",
            "output_audio_codec": "wav",
        }))
        .send()
        .await;
    let (as_raw_status, as_raw_body, as_raw_req_id) = match as_raw_resp {
        Ok(r) => {
            let st = r.status().as_u16();
            let rid = r
                .headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let txt = r.text().await.unwrap_or_default();
            (st, txt.chars().take(260).collect::<String>(), rid)
        }
        Err(e) => (0, e.to_string(), None),
    };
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
    let ml_res = raw_client
        .synthesize_chunk(
            "പ്രകാശം നേർരേഖയിൽ സഞ്ചരിക്കുന്നു.",
            &SpeakOptions {
                language_code: "ml-IN".into(),
                speaker: Some("roopa_hi_narration".into()),
                ..Default::default()
            },
        )
        .await;
    let od_res = raw_client
        .synthesize_chunk(
            "ଆଲୋକ ଏକ ସିଧା ରେଖାରେ ଗତି କରେ।",
            &SpeakOptions {
                language_code: "od-IN".into(),
                speaker: Some("roopa_hi_narration".into()),
                ..Default::default()
            },
        )
        .await;
    println!(
        "  [6/10] Regional voices:      gu={} as_raw={as_raw_status} as_via_bn={} ml={} od={}",
        gu_res.is_ok(),
        as_bn_res.is_ok(),
        ml_res.is_ok(),
        od_res.is_ok()
    );
    checks.push(json!({
        "probe": "regional_and_hidden_voices",
        "gujarati_ok": gu_res.is_ok(),
        "gujarati_request_id": gu_res.as_ref().ok().and_then(|(_, r, _)| r.request_id.clone()),
        "assamese_raw_status": as_raw_status,
        "assamese_raw_error": as_raw_body,
        "assamese_raw_request_id": as_raw_req_id,
        "assamese_via_bn_ok": as_bn_res.is_ok(),
        "assamese_via_bn_request_id": as_bn_res.as_ref().ok().and_then(|(_, r, _)| r.request_id.clone()),
        "malayalam_fallback_ok": ml_res.is_ok(),
        "malayalam_request_id": ml_res.as_ref().ok().and_then(|(_, r, _)| r.request_id.clone()),
        "odia_fallback_ok": od_res.is_ok(),
        "odia_request_id": od_res.as_ref().ok().and_then(|(_, r, _)| r.request_id.clone()),
    }));

    // 7. Raw OPUS @ 22050 Hz error probe (checks undocumented 12000 Hz list)
    let opus_resp = raw_http
        .post("https://api.sarvam.ai/text-to-speech")
        .header("api-subscription-key", &api_key)
        .json(&json!({
            "text": "Opus sample rate probe.",
            "language_code": "en-IN",
            "model": "bulbul:v4-pro",
            "speaker": "shubh_en_audiobook",
            "speech_sample_rate": 22050,
            "output_audio_codec": "opus",
        }))
        .send()
        .await;
    let opus_entry = match opus_resp {
        Ok(r) => {
            let st = r.status().as_u16();
            let rid = r
                .headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let txt = r.text().await.unwrap_or_default();
            println!("  [7/10] OPUS 22050 Hz raw:    status={st}");
            json!({
                "probe": "opus_22050_error",
                "status": st,
                "request_id": rid,
                "response": txt.chars().take(300).collect::<String>(),
            })
        }
        Err(e) => json!({ "probe": "opus_22050_error", "error": e.to_string() }),
    };
    checks.push(opus_entry);

    // 8. Raw HTTP streaming @ 32000 Hz cap probe
    let stream32_resp = raw_http
        .post("https://api.sarvam.ai/text-to-speech/stream")
        .header("api-subscription-key", &api_key)
        .json(&json!({
            "text": "Streaming sample rate cap probe.",
            "language_code": "en-IN",
            "model": "bulbul:v4-pro",
            "speaker": "shubh_en_audiobook",
            "speech_sample_rate": 32000,
            "output_audio_codec": "mp3",
        }))
        .send()
        .await;
    let stream32_entry = match stream32_resp {
        Ok(r) => {
            let st = r.status().as_u16();
            let rid = r
                .headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let txt = r.text().await.unwrap_or_default();
            println!("  [8/10] Stream 32000 Hz raw:  status={st}");
            json!({
                "probe": "stream_32000_cap",
                "status": st,
                "request_id": rid,
                "response": txt.chars().take(300).collect::<String>(),
            })
        }
        Err(e) => json!({ "probe": "stream_32000_cap", "error": e.to_string() }),
    };
    checks.push(stream32_entry);

    // 9. Exact 500 vs 501 Unicode Devanagari character limit probe
    let unit = "प्रकाश सीधी रेखा में चलता है और काँच में मुड़ता है। ";
    let repeated = unit.repeat(16);
    let text_500: String = repeated.chars().take(500).collect();
    let text_501: String = repeated.chars().take(501).collect();
    let mut lim_results = Vec::new();
    for (len, payload_txt) in [(500usize, text_500), (501usize, text_501)] {
        let resp = raw_http
            .post("https://api.sarvam.ai/text-to-speech")
            .header("api-subscription-key", &api_key)
            .json(&json!({
                "text": payload_txt,
                "language_code": "hi-IN",
                "model": "bulbul:v4-pro",
                "speaker": "shruti_hi_edtech",
                "output_audio_codec": "wav",
            }))
            .send()
            .await;
        match resp {
            Ok(r) => {
                let st = r.status().as_u16();
                let rid_hdr = r
                    .headers()
                    .get("x-request-id")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                let txt = r.text().await.unwrap_or_default();
                let rid = serde_json::from_str::<Value>(&txt)
                    .ok()
                    .and_then(|v| v["request_id"].as_str().map(str::to_string))
                    .or(rid_hdr);
                let err_excerpt = if st >= 400 {
                    Some(txt.chars().take(240).collect::<String>())
                } else {
                    None
                };
                println!(
                    "  [9/10] Devanagari {len} chars: status={st} utf8_bytes={}",
                    payload_txt.len()
                );
                lim_results.push(json!({
                    "unicode_chars": len,
                    "utf8_bytes": payload_txt.len(),
                    "status": st,
                    "request_id": rid,
                    "error": err_excerpt,
                }));
            }
            Err(e) => lim_results.push(json!({ "unicode_chars": len, "error": e.to_string() })),
        }
    }
    checks.push(json!({ "probe": "unicode_500_vs_501_limit", "results": lim_results }));

    // 10. Neutral vs <whisper> RMS drift probe across a multi-sentence paragraph
    let base_para = "Wait by the wooden door until the footsteps stop outside in the quiet hallway. Do not turn on the lantern yet, because someone might still be watching from the courtyard window. Keep your breathing slow and steady until you hear the bell chime twice at midnight.";
    let neutral_res = raw_client
        .synthesize_chunk(
            base_para,
            &SpeakOptions {
                language_code: "en-IN".into(),
                speaker: Some("rustom_en_suspense".into()),
                ..Default::default()
            },
        )
        .await;
    let whisper_res = raw_client
        .synthesize_chunk(
            &format!("<whisper>{base_para}</whisper>"),
            &SpeakOptions {
                language_code: "en-IN".into(),
                speaker: Some("rustom_en_suspense".into()),
                ..Default::default()
            },
        )
        .await;
    let neutral_entry = neutral_res.as_ref().ok().map(|(wav, r, _)| {
        json!({ "request_id": r.request_id, "warnings": r.warnings, "rms": measure_whisper_drift(wav) })
    });
    let whisper_entry = whisper_res.as_ref().ok().map(|(wav, r, _)| {
        json!({ "request_id": r.request_id, "warnings": r.warnings, "rms": measure_whisper_drift(wav) })
    });
    println!(
        "  [10/10] Whisper RMS drift:   neutral_ok={}, whisper_ok={}",
        neutral_res.is_ok(),
        whisper_res.is_ok()
    );
    checks.push(json!({
        "probe": "whisper_rms_drift",
        "speaker": "rustom_en_suspense",
        "neutral": neutral_entry,
        "whisper": whisper_entry,
    }));

    let summary = json!({
        "timestamp_unix": ts,
        "model": "bulbul:v4-pro",
        "probe_count": checks.len(),
        "checks": checks,
    });

    if let Some(path) = out_file {
        if let Err(e) = fs::write(path, serde_json::to_string_pretty(&summary).unwrap()) {
            eprintln!("Warning: could not write {path}: {e}");
        } else {
            println!("\nSaved full 10-probe audit JSON to {path}");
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
        "parse" => {
            let Some(path) = positional.first() else {
                eprintln!(
                    "Usage: bulbul-safe parse <file.pdf|image> [--lang en-IN] [--out extracted.txt]"
                );
                process::exit(1);
            };
            run_parse(path, &flags).await;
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
            let client = BulbulSafeClient::from_env().unwrap_or_else(|e| {
                eprintln!("Config error: {e}");
                process::exit(1);
            });
            let src_lang = flags
                .get("lang")
                .cloned()
                .unwrap_or_else(|| "en-IN".to_string());

            let mut text = if let Some(t) = flags.get("text") {
                t.clone()
            } else if let Some(path_str) = positional.first() {
                let path = Path::new(path_str);
                if let Some(mime) = doc_mime_for_path(path) {
                    let bytes = fs::read(path).unwrap_or_else(|e| {
                        eprintln!("Failed to read {path_str}: {e}");
                        process::exit(1);
                    });
                    let companion = SarvamCompanionClient::new(client.api_key()).unwrap();
                    let filename = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("document.pdf");
                    println!("Extracting text from {filename} via Sarvam Document AI...");
                    match companion
                        .parse_document(bytes, filename, mime, &src_lang)
                        .await
                    {
                        Ok(parsed) => {
                            println!(
                                "Extracted {} blocks from {} page(s) (job_id={})",
                                parsed.blocks_count, parsed.pages_processed, parsed.job_id
                            );
                            parsed.text
                        }
                        Err(e) => {
                            eprintln!("Document AI extraction failed: {e}");
                            process::exit(1);
                        }
                    }
                } else {
                    fs::read_to_string(path).unwrap_or_else(|e| {
                        eprintln!("Failed to read {path_str}: {e}");
                        process::exit(1);
                    })
                }
            } else {
                eprintln!("Provide an input file path or --text \"...\"");
                process::exit(1);
            };

            let mut target_lang = src_lang.clone();
            if let Some(tl) = flags.get("translate")
                && tl != &src_lang
            {
                let companion = SarvamCompanionClient::new(client.api_key()).unwrap();
                println!("Translating {src_lang} -> {tl}...");
                match companion
                    .translate_with_style(&text, &src_lang, tl, TranslateStyle::CodeMixed)
                    .await
                {
                    Ok(tr) => {
                        text = tr;
                        target_lang = tl.clone();
                    }
                    Err(e) => {
                        eprintln!("Translation failed: {e}");
                        process::exit(1);
                    }
                }
            }

            let codec = flags
                .get("codec")
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_else(|| "wav".to_string());
            let mode = match flags.get("mode").map(|s| s.to_ascii_lowercase()).as_deref() {
                Some("stream") => ApiMode::Stream,
                _ => ApiMode::Rest,
            };
            let out_path = flags
                .get("out")
                .cloned()
                .unwrap_or_else(|| format!("output.{codec}"));

            let opts = SpeakOptions {
                mode,
                language_code: target_lang,
                speaker: flags.get("speaker").cloned(),
                pace: flags
                    .get("pace")
                    .and_then(|v| v.parse::<f32>().ok())
                    .unwrap_or(1.0),
                pitch: flags
                    .get("pitch")
                    .and_then(|v| v.parse::<f32>().ok())
                    .unwrap_or(0.0),
                loudness: flags
                    .get("loudness")
                    .and_then(|v| v.parse::<f32>().ok())
                    .unwrap_or(1.0),
                output_audio_codec: codec,
                dict_id: flags.get("dict-id").cloned(),
                ..Default::default()
            };

            println!(
                "Synthesizing via bulbul-safe (mode={:?}, codec={}, max_in_flight={})...",
                opts.mode,
                opts.output_audio_codec,
                client.max_in_flight()
            );
            match client.speak(&text, &opts, false).await {
                Ok(res) => {
                    if let Err(e) = fs::write(&out_path, &res.audio) {
                        eprintln!("Failed to write {out_path}: {e}");
                        process::exit(1);
                    }
                    println!(
                        "\nSaved {out_path} ({:.1} KB, {})",
                        res.audio.len() as f64 / 1024.0,
                        res.mime_type
                    );
                    println!(
                        "Chunks: {} | Avg chunk: {} ms | Retries: {} | Total time: {} ms",
                        res.telemetry.total_chunks,
                        res.telemetry.avg_chunk_ms,
                        res.telemetry.total_retries,
                        res.total_ms
                    );
                    if !res.request_ids.is_empty() {
                        println!("Request IDs: {}", res.request_ids.join(", "));
                    }
                    if let Some(ref clip) = res.clipping {
                        println!(
                            "Audio QA: duration={:.2}s, raw_peak={:.4}, raw_clipped={}, out_peak={:.4}, out_clipped={}, rms={:.2} dB",
                            clip.duration_sec,
                            clip.raw_peak,
                            clip.raw_clipped_samples,
                            clip.peak,
                            clip.clipped_samples,
                            clip.rms_db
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
