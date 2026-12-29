//! `bulbul-safe` CLI: strict terminal interface and CI evaluation harness for
//! Sarvam AI `bulbul:v4-pro` (and `bulbul:v4-flash`) TTS.

use bulbul_safe::{
    ApiMode, BulbulSafeClient, ChunkOptions, ClientConfig, EvalCaseResult, EvalReport, EvalSuite,
    SanitizeOptions, SarvamCompanionClient, SpeakOptions, TranslateStyle, check_duration_anomaly,
    chunk_text, compare_reports, compute_wer_cer, detect_repetition_loops,
    eval::{percentile, report_to_junit_xml, report_to_markdown},
    inspect_wav_clipping, list_voices, sanitize_for_bulbul,
    voices::PRO_SPEAKERS,
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn print_help() {
    println!(
        r#"bulbul-safe v{VERSION} — Reliability CLI, DSP stitcher, and CI harness for Sarvam AI Bulbul TTS

USAGE:
  bulbul-safe speak (<file> | - | --text "...") --out chapter.wav [options]
  bulbul-safe eval --suite tests/golden_suite.json [--asr-verify] [--out-dir reports] [--compare baseline.json] [--fail-on-regression] [--base-url URL] [--json]
  bulbul-safe bench --text "sample" [--concurrency 1,2,4] [--runs 4] [--mode rest|stream] [--base-url URL] [--json]
  bulbul-safe audit [--out audit-evidence.json] [--base-url URL] [--save-audio DIR]
  bulbul-safe batch <input_dir> --out <output_dir> [--lang en-IN] [--speaker ID] [--pace 1.0] [--json]
  bulbul-safe parse <file.pdf|.png|.jpg|.webp> [--lang en-IN] [--out extracted.txt] [--base-url URL] [--json]
  bulbul-safe voices [--lang mr] [--domain narration] [--search shubh] [--json]
  bulbul-safe sync-voices [--base-url URL] [--json]
  bulbul-safe sanitize ("<text>" | --text "...") [--lang en-IN] [--no-normalize] [--no-stem] [--strip-tags] [--json]
  bulbul-safe refine ("<text>" | --text "..." | <file> | -) [--mode clean-ocr|spoken|hinglish|table-to-prose] [--lang en-IN] [--no-strict-numbers] [--json]

SPEAK OPTIONS:
  --lang CODE          Source language (default: en-IN)
  --translate CODE     Translate to target language before synthesis
  --style MODE         code-mixed | modern-colloquial | formal (default: code-mixed)
  --model ID           bulbul:v4-pro | bulbul:v4-flash (default: bulbul:v4-pro)
  --speaker ID         Speaker voice ID (default: recommended reader for target language)
  --mode rest|stream   API mode (default: rest)
  --codec FMT          wav | mp3 | flac | aac | opus (default: wav)
  --sample-rate HZ     8000|16000|22050|24000|32000|44100|48000 (default: 22050)
  --pace F             Speech speed 0.5..2.0 (default: 1.0)
  --pitch F            Pitch shift -0.5..0.5 (default: 0.0)
  --loudness F         Loudness 0.1..2.5 (default: 1.0; clamped <=1.5 by default)
  --max-chars N        Max chars per chunk (default: 440)
  --pause-sec F        Fixed silence gap override (0 = 15 ms Hann crossfade; omit for punctuation-aware pauses)
  --target-lufs F      Optional BS.1770-4 loudness target (e.g. -16.0 or -18.0)
  --dict-id ID         Pronunciation dictionary ID (p_...)
  --base-url URL       Override API base URL
  --no-crossfade       Use fixed silence concatenation instead of Hann crossfade
  --no-headroom        Disable output headroom ceiling
  --no-normalize       Disable Indic/INR/date/OTP text normalization
  --no-sanitize        Skip sanitization completely
  --dry-run            Sanitize, chunk, and print request plan without calling API
  --json               Emit JSON output
"#
    );
}

type ParsedArgs = (Vec<String>, HashMap<String, String>, HashSet<String>);

fn parse_strict_args(
    args: &[String],
    value_flags: &[&str],
    bool_flags: &[&str],
) -> Result<ParsedArgs, String> {
    let mut positional = Vec::new();
    let mut values = HashMap::new();
    let mut bools = HashSet::new();
    let mut i = 0;

    while i < args.len() {
        let tok = &args[i];
        if tok == "-" {
            positional.push(tok.clone());
            i += 1;
            continue;
        }
        if let Some(rest) = tok.strip_prefix("--") {
            let (key, inline_val) = match rest.split_once('=') {
                Some((k, v)) => (k, Some(v)),
                None => (rest, None),
            };
            if bool_flags.contains(&key) {
                if inline_val.is_some() {
                    return Err(format!("Flag --{key} does not accept a value"));
                }
                bools.insert(key.to_string());
                i += 1;
            } else if value_flags.contains(&key) {
                let val = if let Some(v) = inline_val {
                    v.to_string()
                } else {
                    let Some(next) = args.get(i + 1) else {
                        return Err(format!("Flag --{key} requires a value"));
                    };
                    i += 1;
                    next.clone()
                };
                values.insert(key.to_string(), val);
                i += 1;
            } else {
                return Err(format!("Unknown flag: --{key}"));
            }
        } else {
            positional.push(tok.clone());
            i += 1;
        }
    }
    Ok((positional, values, bools))
}

fn parse_f32_flag(flags: &HashMap<String, String>, key: &str, default: f32) -> Result<f32, String> {
    match flags.get(key) {
        None => Ok(default),
        Some(v) => v
            .parse::<f32>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or_else(|| format!("Invalid numeric value for --{key}: '{v}'")),
    }
}

fn parse_f64_flag(flags: &HashMap<String, String>, key: &str) -> Result<Option<f64>, String> {
    match flags.get(key) {
        None => Ok(None),
        Some(v) => v
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| format!("Invalid numeric value for --{key}: '{v}'")),
    }
}

fn parse_usize_flag(
    flags: &HashMap<String, String>,
    key: &str,
    default: usize,
) -> Result<usize, String> {
    match flags.get(key) {
        None => Ok(default),
        Some(v) => v
            .parse::<usize>()
            .map_err(|_| format!("Invalid integer value for --{key}: '{v}'")),
    }
}

fn parse_u32_flag(flags: &HashMap<String, String>, key: &str, default: u32) -> Result<u32, String> {
    match flags.get(key) {
        None => Ok(default),
        Some(v) => v
            .parse::<u32>()
            .map_err(|_| format!("Invalid integer value for --{key}: '{v}'")),
    }
}

fn parse_style(flags: &HashMap<String, String>) -> Result<TranslateStyle, String> {
    match flags.get("style").map(|s| s.to_lowercase()).as_deref() {
        None | Some("code-mixed" | "hinglish") => Ok(TranslateStyle::CodeMixed),
        Some("modern-colloquial" | "colloquial") => Ok(TranslateStyle::ModernColloquial),
        Some("formal") => Ok(TranslateStyle::Formal),
        Some(other) => Err(format!(
            "Invalid --style '{other}' (expected code-mixed, modern-colloquial, or formal)"
        )),
    }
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

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_indic_lang(lang: &str) -> bool {
    !lang.to_lowercase().starts_with("en")
}

fn build_config(base_url_override: Option<&str>) -> ClientConfig {
    let mut cfg = ClientConfig::from_env().unwrap_or_else(|e| {
        eprintln!("Config error: {e}");
        process::exit(1);
    });
    if let Some(u) = base_url_override {
        cfg.base_url = u.trim_end_matches('/').to_string();
    }
    cfg
}

async fn run_parse(path_str: &str, flags: &HashMap<String, String>, as_json: bool) {
    let path = Path::new(path_str);
    let Some(mime) = doc_mime_for_path(path) else {
        eprintln!("Unsupported document format: {path_str} (expected .pdf/.png/.jpg/.webp)");
        process::exit(2);
    };
    let bytes = fs::read(path).unwrap_or_else(|e| {
        eprintln!("Failed to read {path_str}: {e}");
        process::exit(1);
    });
    let cfg = build_config(flags.get("base-url").map(String::as_str));
    let companion = SarvamCompanionClient::with_base_url(&cfg.api_key, &cfg.base_url).unwrap();
    let lang = flags.get("lang").map(String::as_str).unwrap_or("en-IN");
    let filename = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("document.pdf");

    match companion.parse_document(bytes, filename, mime, lang).await {
        Ok(res) => {
            if let Some(out_path) = flags.get("out")
                && let Err(e) = fs::write(out_path, &res.text)
            {
                eprintln!("Failed to write {out_path}: {e}");
                process::exit(1);
            }
            if as_json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                println!(
                    "Job ID: {} | Pages: {} | Blocks: {} | Chars: {}",
                    res.job_id,
                    res.pages_processed,
                    res.blocks_count,
                    res.text.chars().count()
                );
                if let Some(out_path) = flags.get("out") {
                    println!("Saved extracted text to {out_path}");
                } else {
                    println!("\n{}", res.text);
                }
            }
        }
        Err(e) => {
            eprintln!("Document AI parse failed: {e}");
            process::exit(1);
        }
    }
}

async fn run_batch(input_dir: &str, out_dir: &str, flags: &HashMap<String, String>, as_json: bool) {
    let src = Path::new(input_dir);
    if !src.is_dir() {
        eprintln!("Input directory does not exist: {input_dir}");
        process::exit(2);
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
        process::exit(2);
    }

    let pace = parse_f32_flag(flags, "pace", 1.0).unwrap_or_else(|e| {
        eprintln!("{e}");
        process::exit(2);
    });
    let pitch = parse_f32_flag(flags, "pitch", 0.0).unwrap_or_else(|e| {
        eprintln!("{e}");
        process::exit(2);
    });
    let loudness = parse_f32_flag(flags, "loudness", 1.0).unwrap_or_else(|e| {
        eprintln!("{e}");
        process::exit(2);
    });

    let cfg = build_config(flags.get("base-url").map(String::as_str));
    let client = BulbulSafeClient::new(cfg).unwrap();
    let opts = SpeakOptions {
        language_code: flags
            .get("lang")
            .cloned()
            .unwrap_or_else(|| "en-IN".to_string()),
        speaker: flags.get("speaker").cloned(),
        pace,
        pitch,
        loudness,
        dict_id: flags.get("dict-id").cloned(),
        ..Default::default()
    };

    let mut stem_counts: HashMap<String, usize> = HashMap::new();
    for file in &files {
        let stem = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("output")
            .to_string();
        *stem_counts.entry(stem).or_insert(0) += 1;
    }
    let mut used_names = HashSet::new();
    let mut tasks = Vec::new();
    for file in &files {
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
        tasks.push((file.clone(), final_stem));
    }

    let mut entries = Vec::with_capacity(tasks.len());
    let mut failed = 0usize;
    let mut set = tokio::task::JoinSet::new();

    for (file, final_stem) in tasks {
        let client = client.clone();
        let opts = opts.clone();
        let dst = dst.to_path_buf();
        set.spawn(async move {
            let name = file
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file")
                .to_string();
            let raw = match fs::read_to_string(&file) {
                Ok(t) => t,
                Err(e) => {
                    return (
                        false,
                        json!({ "file": name, "ok": false, "error": e.to_string() }),
                    );
                }
            };
            match client.speak(&raw, &opts, false).await {
                Ok(res) => {
                    let out_wav = dst.join(format!("{final_stem}.wav"));
                    if let Err(e) = fs::write(&out_wav, &res.audio) {
                        return (
                            false,
                            json!({ "file": name, "ok": false, "error": e.to_string() }),
                        );
                    }
                    (
                        true,
                        json!({
                            "file": name,
                            "output_wav": out_wav.to_string_lossy(),
                            "ok": true,
                            "audio_bytes": res.audio.len(),
                            "total_ms": res.total_ms,
                            "telemetry": res.telemetry,
                            "clipping": res.clipping,
                            "request_ids": res.request_ids,
                        }),
                    )
                }
                Err(e) => (
                    false,
                    json!({ "file": name, "ok": false, "error": e.to_string() }),
                ),
            }
        });
    }

    while let Some(res) = set.join_next().await {
        match res {
            Ok((ok, entry)) => {
                if !ok {
                    failed += 1;
                }
                if !as_json {
                    println!(
                        "  {} {}",
                        if ok { "OK  " } else { "FAIL" },
                        entry["file"].as_str().unwrap_or("?")
                    );
                }
                entries.push(entry);
            }
            Err(e) => {
                failed += 1;
                entries.push(json!({ "ok": false, "error": e.to_string() }));
            }
        }
    }

    let succeeded = entries.len() - failed;
    let report = json!({
        "input_dir": input_dir,
        "output_dir": out_dir,
        "total_files": files.len(),
        "succeeded": succeeded,
        "failed": failed,
        "entries": entries,
    });
    let report_path = dst.join("batch-report.json");
    if let Err(e) = fs::write(&report_path, serde_json::to_string_pretty(&report).unwrap()) {
        eprintln!("Failed to write batch-report.json: {e}");
        process::exit(1);
    }
    if as_json {
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
    } else {
        println!(
            "Batch complete: {succeeded}/{} succeeded. Report: {}",
            files.len(),
            report_path.display()
        );
    }
    if failed > 0 {
        process::exit(1);
    }
}

async fn run_eval(flags: &HashMap<String, String>, bools: &HashSet<String>) {
    let suite_path = flags
        .get("suite")
        .map(String::as_str)
        .unwrap_or("tests/golden_suite.json");
    let raw_suite = fs::read_to_string(suite_path).unwrap_or_else(|e| {
        eprintln!("Failed to read suite {suite_path}: {e}");
        process::exit(2);
    });
    let suite: EvalSuite = serde_json::from_str(&raw_suite).unwrap_or_else(|e| {
        eprintln!("Invalid suite JSON {suite_path}: {e}");
        process::exit(2);
    });

    let asr_verify = bools.contains("asr-verify");
    let fail_on_reg = bools.contains("fail-on-regression");
    let as_json = bools.contains("json");
    let out_dir = flags.get("out-dir").map(PathBuf::from);
    if let Some(ref d) = out_dir {
        fs::create_dir_all(d).unwrap_or_else(|e| {
            eprintln!("Failed to create out-dir {}: {e}", d.display());
            process::exit(1);
        });
    }

    let cfg = build_config(flags.get("base-url").map(String::as_str));
    let companion = if asr_verify {
        Some(SarvamCompanionClient::with_base_url(&cfg.api_key, &cfg.base_url).unwrap())
    } else {
        None
    };
    let client = BulbulSafeClient::new(cfg).unwrap();

    if !as_json {
        println!(
            "Running eval suite '{}' ({} cases, asr_verify={asr_verify})...",
            suite.name,
            suite.cases.len()
        );
    }

    let mut results = Vec::with_capacity(suite.cases.len());
    let mut lats = Vec::new();
    let mut rtfs = Vec::new();
    let mut wers = Vec::new();
    let mut max_tp = -120.0f64;
    let mut total_raw_clipped = 0usize;

    for case in &suite.cases {
        let opts = SpeakOptions {
            language_code: case.lang.clone(),
            speaker: case.speaker.clone(),
            pace: case.pace as f32,
            loudness: case.loudness as f32,
            output_audio_codec: "wav".to_string(),
            use_crossfade: true,
            normalize_headroom: true,
            headroom_ceiling_dbfs: -1.0,
            ..Default::default()
        };

        let mut failures = Vec::new();
        match client.speak(&case.text, &opts, false).await {
            Ok(res) => {
                let clip = res.clipping.as_ref();
                let dur_sec = clip.map(|c| c.duration_sec).unwrap_or(0.0);
                let raw_clipped = clip.map(|c| c.raw_clipped_samples).unwrap_or(0);
                let raw_tp = clip.map(|c| c.raw_true_peak_dbtp).unwrap_or(-120.0);
                let raw_lufs = clip.map(|c| c.raw_lufs).unwrap_or(-70.0);
                let hf_ratio = clip.map(|c| c.spectral_hf_ratio).unwrap_or(0.0);
                let active_ratio = clip.map(|c| c.active_speech_ratio).unwrap_or(0.0);
                let rtf = if dur_sec > 0.01 {
                    ((res.total_ms as f64 / (dur_sec * 1000.0)) * 1000.0).round() / 1000.0
                } else {
                    0.0
                };

                lats.push(res.total_ms as f64);
                rtfs.push(rtf);
                if raw_tp > max_tp {
                    max_tp = raw_tp;
                }
                total_raw_clipped += raw_clipped;

                if raw_clipped > 0 {
                    failures.push(format!("raw_clipped={raw_clipped}"));
                }
                let dur_check = check_duration_anomaly(
                    &res.sanitized_text,
                    dur_sec * 1000.0,
                    case.pace,
                    active_ratio,
                    is_indic_lang(&case.lang),
                );
                if dur_check.flagged {
                    failures.push(format!(
                        "duration_anomaly={} (z={:.2}, {:.0}ms/ch)",
                        dur_check.status, dur_check.modified_z, dur_check.ms_per_char_adj
                    ));
                }
                if let Some(min_hf) = case.expect_hf_ratio_above
                    && hf_ratio < min_hf
                {
                    failures.push(format!("spectral_hf_ratio={hf_ratio:.3} < {min_hf:.3}"));
                }

                let (mut asr_tx, mut wer, mut cer, mut loops) = (None, None, None, Vec::new());
                if let Some(ref comp) = companion {
                    let asr_lang = Some(case.lang.as_str());
                    let asr_mode = if case.id.contains("hinglish")
                        || case.category.eq_ignore_ascii_case("hinglish")
                        || case.category.eq_ignore_ascii_case("code_mix")
                    {
                        Some("codemix")
                    } else {
                        Some("verbatim")
                    };
                    match comp
                        .transcribe_with_mode(
                            res.audio.clone(),
                            "eval.wav",
                            "audio/wav",
                            asr_lang,
                            asr_mode,
                        )
                        .await
                    {
                        Ok(tr) => {
                            let norm_hyp = bulbul_safe::normalize_indic_text_for_lang(
                                &tr.transcript,
                                Some(&case.lang),
                            )
                            .text;
                            let metrics = compute_wer_cer(&res.sanitized_text, &norm_hyp);
                            loops = detect_repetition_loops(&res.sanitized_text, &tr.transcript);
                            if metrics.wer > case.max_wer {
                                failures.push(format!(
                                    "wer={:.3} > max={:.3}",
                                    metrics.wer, case.max_wer
                                ));
                            }
                            if metrics.cer > case.max_cer {
                                failures.push(format!(
                                    "cer={:.3} > max={:.3}",
                                    metrics.cer, case.max_cer
                                ));
                            }
                            if !loops.is_empty() {
                                failures.push(format!("loops={}", loops.join(", ")));
                            }
                            wers.push(metrics.wer);
                            wer = Some(metrics.wer);
                            cer = Some(metrics.cer);
                            asr_tx = Some(tr.transcript);
                        }
                        Err(e) => failures.push(format!("asr_error={e}")),
                    }
                }

                let passed = failures.is_empty();
                if !as_json {
                    println!(
                        "  {} {:<28} {:<5} {:.2}s rtf={:.2} clip={} z={:+.2}{}",
                        if passed { "PASS" } else { "FAIL" },
                        case.id,
                        case.lang,
                        dur_sec,
                        rtf,
                        raw_clipped,
                        dur_check.modified_z,
                        wer.map(|w| format!(" wer={w:.3}")).unwrap_or_default()
                    );
                }
                results.push(EvalCaseResult {
                    id: case.id.clone(),
                    category: case.category.clone(),
                    lang: case.lang.clone(),
                    speaker: case
                        .speaker
                        .clone()
                        .unwrap_or_else(|| bulbul_safe::recommended_reader(&case.lang).to_string()),
                    passed,
                    failures,
                    request_ids: res.request_ids,
                    duration_sec: dur_sec,
                    latency_ms: res.total_ms as u128,
                    rtf,
                    raw_clipped_samples: raw_clipped,
                    raw_true_peak_dbtp: raw_tp,
                    raw_lufs,
                    spectral_hf_ratio: hf_ratio,
                    duration_z: dur_check.modified_z,
                    duration_status: dur_check.status,
                    asr_transcript: asr_tx,
                    wer,
                    cer,
                    repetition_loops: loops,
                });
            }
            Err(e) => {
                failures.push(e.to_string());
                if !as_json {
                    println!("  FAIL {:<28} ERROR: {e}", case.id);
                }
                results.push(EvalCaseResult {
                    id: case.id.clone(),
                    category: case.category.clone(),
                    lang: case.lang.clone(),
                    speaker: case
                        .speaker
                        .clone()
                        .unwrap_or_else(|| bulbul_safe::recommended_reader(&case.lang).to_string()),
                    passed: false,
                    failures,
                    request_ids: vec![],
                    duration_sec: 0.0,
                    latency_ms: 0,
                    rtf: 0.0,
                    raw_clipped_samples: 0,
                    raw_true_peak_dbtp: -120.0,
                    raw_lufs: -70.0,
                    spectral_hf_ratio: 0.0,
                    duration_z: 0.0,
                    duration_status: "error".into(),
                    asr_transcript: None,
                    wer: None,
                    cer: None,
                    repetition_loops: vec![],
                });
            }
        }
    }

    lats.sort_by(f64::total_cmp);
    rtfs.sort_by(f64::total_cmp);
    wers.sort_by(f64::total_cmp);
    let passed_cases = results.iter().filter(|r| r.passed).count();
    let failed_cases = results.len() - passed_cases;
    let report = EvalReport {
        suite: suite.name,
        version: suite.version,
        timestamp: unix_now().to_string(),
        total_cases: results.len(),
        passed_cases,
        failed_cases,
        latency_p50_ms: percentile(&lats, 0.50),
        latency_p95_ms: percentile(&lats, 0.95),
        rtf_p50: percentile(&rtfs, 0.50),
        rtf_p95: percentile(&rtfs, 0.95),
        max_true_peak_dbtp: max_tp,
        total_raw_clipped,
        wer_p95: (!wers.is_empty()).then(|| percentile(&wers, 0.95)),
        results,
    };

    if let Some(ref d) = out_dir {
        for (name, content) in [
            (
                "report.json",
                serde_json::to_string_pretty(&report).unwrap(),
            ),
            ("report.junit.xml", report_to_junit_xml(&report)),
            ("report.md", report_to_markdown(&report)),
        ] {
            let path = d.join(name);
            if let Err(e) = fs::write(&path, content) {
                eprintln!("Failed to write {}: {e}", path.display());
                process::exit(1);
            }
        }
        if !as_json {
            println!(
                "Wrote report.json, report.junit.xml, report.md in {}",
                d.display()
            );
        }
    }

    let mut regressed = false;
    let mut regressions: Option<Vec<bulbul_safe::RegressionDiff>> = None;
    if let Some(base_path) = flags.get("compare") {
        let base_raw = fs::read_to_string(base_path).unwrap_or_else(|e| {
            eprintln!("Failed to read baseline {base_path}: {e}");
            process::exit(2);
        });
        let base: EvalReport = serde_json::from_str(&base_raw).unwrap_or_else(|e| {
            eprintln!("Invalid baseline JSON {base_path}: {e}");
            process::exit(2);
        });
        let diffs = compare_reports(&base, &report);
        if !diffs.is_empty() {
            regressed = true;
            if !as_json {
                println!("\nRegressions vs baseline:");
                for d in &diffs {
                    println!("  - {} [{}]: {}", d.case_id, d.kind, d.detail);
                }
            }
        }
        regressions = Some(diffs);
    }

    if as_json {
        if let Some(diffs) = regressions {
            let mut val = serde_json::to_value(&report).unwrap();
            if let Some(obj) = val.as_object_mut() {
                obj.insert("regressed".to_string(), json!(regressed));
                obj.insert("regressions".to_string(), json!(diffs));
            }
            println!("{}", serde_json::to_string_pretty(&val).unwrap());
        } else {
            println!("{}", serde_json::to_string_pretty(&report).unwrap());
        }
    } else {
        println!(
            "\nSummary: {passed_cases}/{} passed | latency p50={:.0}ms p95={:.0}ms | RTF p50={:.2} p95={:.2}",
            report.total_cases,
            report.latency_p50_ms,
            report.latency_p95_ms,
            report.rtf_p50,
            report.rtf_p95
        );
    }

    if failed_cases > 0 || (fail_on_reg && regressed) {
        process::exit(1);
    }
}

async fn run_bench(flags: &HashMap<String, String>, as_json: bool) {
    let text = flags
        .get("text")
        .map(String::as_str)
        .unwrap_or("Benchmarking synthesis latency and real-time factor across Indian languages.");
    let runs = match parse_usize_flag(flags, "runs", 4) {
        Ok(n) if n >= 1 => n,
        Ok(_) => {
            eprintln!("Invalid --runs: must be >= 1");
            process::exit(2);
        }
        Err(e) => {
            eprintln!("{e}");
            process::exit(2);
        }
    };
    let levels: Vec<usize> = match flags.get("concurrency") {
        None => vec![1, 2, 4],
        Some(s) => {
            let mut parsed = Vec::new();
            for part in s.split(',') {
                match part.trim().parse::<usize>() {
                    Ok(n) if n >= 1 => parsed.push(n),
                    _ => {
                        eprintln!(
                            "Invalid --concurrency value: '{part}' (expected positive integers)"
                        );
                        process::exit(2);
                    }
                }
            }
            if parsed.is_empty() {
                eprintln!("--concurrency must contain at least one positive integer");
                process::exit(2);
            }
            parsed
        }
    };
    let mode = match flags.get("mode").map(|s| s.to_lowercase()).as_deref() {
        Some("stream") => ApiMode::Stream,
        _ => ApiMode::Rest,
    };

    let base_cfg = build_config(flags.get("base-url").map(String::as_str));
    let mut rows = Vec::new();
    for conc in levels {
        let mut cfg = base_cfg.clone();
        cfg.max_in_flight = conc;
        cfg.max_retries = 0;
        let client = BulbulSafeClient::new(cfg).unwrap();
        let t_wall = std::time::Instant::now();
        let mut set = tokio::task::JoinSet::new();
        for i in 0..runs {
            let c = client.clone();
            let txt = format!("{text} ({i})");
            let opts = SpeakOptions {
                mode,
                language_code: flags
                    .get("lang")
                    .cloned()
                    .unwrap_or_else(|| "en-IN".to_string()),
                output_audio_codec: if mode == ApiMode::Stream {
                    "mp3".into()
                } else {
                    "wav".into()
                },
                ..Default::default()
            };
            set.spawn(async move { c.synthesize_chunk(&txt, &opts).await });
        }
        let mut ok = 0usize;
        let mut hit_429 = 0usize;
        let mut lats = Vec::new();
        let mut ttfbs = Vec::new();
        let mut rtfs = Vec::new();
        while let Some(res) = set.join_next().await {
            match res {
                Ok(Ok((_, rep, _))) => {
                    ok += 1;
                    lats.push(rep.latency_ms as f64);
                    ttfbs.push(rep.first_chunk_ms as f64);
                    rtfs.push(rep.rtf);
                }
                Ok(Err(e)) => {
                    if e.to_string().contains("429") {
                        hit_429 += 1;
                    }
                }
                Err(_) => {}
            }
        }
        lats.sort_by(f64::total_cmp);
        ttfbs.sort_by(f64::total_cmp);
        rtfs.sort_by(f64::total_cmp);
        rows.push(json!({
            "concurrency": conc,
            "runs": runs,
            "ok": ok,
            "hit_429": hit_429,
            "wall_ms": t_wall.elapsed().as_millis() as u64,
            "ttfb_p50_ms": percentile(&ttfbs, 0.50),
            "ttfb_p95_ms": percentile(&ttfbs, 0.95),
            "latency_p50_ms": percentile(&lats, 0.50),
            "latency_p95_ms": percentile(&lats, 0.95),
            "rtf_p50": percentile(&rtfs, 0.50),
        }));
    }
    if as_json {
        println!("{}", serde_json::to_string_pretty(&rows).unwrap());
    } else {
        println!("Concurrency | OK/Runs | 429s | TTFB p50/p95 ms | Lat p50/p95 ms | RTF p50");
        println!("----------- | ------- | ---- | --------------- | -------------- | -------");
        for r in &rows {
            println!(
                "{:>11} | {:>3}/{:<3} | {:>4} | {:>6.0} / {:<6.0} | {:>5.0} / {:<6.0} | {:>7.2}",
                r["concurrency"].as_u64().unwrap_or(0),
                r["ok"].as_u64().unwrap_or(0),
                r["runs"].as_u64().unwrap_or(0),
                r["hit_429"].as_u64().unwrap_or(0),
                r["ttfb_p50_ms"].as_f64().unwrap_or(0.0),
                r["ttfb_p95_ms"].as_f64().unwrap_or(0.0),
                r["latency_p50_ms"].as_f64().unwrap_or(0.0),
                r["latency_p95_ms"].as_f64().unwrap_or(0.0),
                r["rtf_p50"].as_f64().unwrap_or(0.0),
            );
        }
    }
    let total_ok: u64 = rows.iter().map(|r| r["ok"].as_u64().unwrap_or(0)).sum();
    if total_ok == 0 {
        process::exit(1);
    }
}

async fn run_sync_voices(flags: &HashMap<String, String>, as_json: bool) {
    let cfg = build_config(flags.get("base-url").map(String::as_str));
    let http = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .unwrap();
    let resp = http
        .post(format!("{}/text-to-speech", cfg.base_url))
        .header("api-subscription-key", &cfg.api_key)
        .json(&json!({
            "text": "voice sync",
            "language_code": "en-IN",
            "model": "bulbul:v4-pro",
            "speaker": "__invalid_sync_probe__",
            "output_audio_codec": "wav"
        }))
        .send()
        .await;
    let body = match resp {
        Ok(r) => {
            let status = r.status().as_u16();
            let text = r.text().await.unwrap_or_default();
            if status == 401 || status == 403 || status >= 500 {
                eprintln!(
                    "sync-voices HTTP {status}: {}",
                    text.chars().take(260).collect::<String>()
                );
                process::exit(1);
            }
            text
        }
        Err(e) => {
            eprintln!("sync-voices failed: {e}");
            process::exit(1);
        }
    };
    const VALID_LANG_TAGS: &[&str] = &[
        "en", "hi", "enhi", "mr", "ta", "te", "kn", "bn", "gu", "pa", "as", "ml", "od",
    ];
    let re = regex::Regex::new(r"[a-z]+_[a-z]+_[a-z0-9_]+").unwrap();
    let mut live: HashSet<String> = HashSet::new();
    for m in re.find_iter(&body) {
        let s = m.as_str();
        let mut parts = s.split('_');
        let _name = parts.next();
        let lang_tag = parts.next().unwrap_or("");
        if VALID_LANG_TAGS.contains(&lang_tag)
            && s != "invalid_sync_probe"
            && s != "language_code"
            && s != "output_audio_codec"
        {
            live.insert(s.to_string());
        }
    }
    let embedded: HashSet<String> = PRO_SPEAKERS.iter().map(|s| s.to_string()).collect();
    let mut added: Vec<String> = live.difference(&embedded).cloned().collect();
    let mut removed: Vec<String> = embedded.difference(&live).cloned().collect();
    added.sort();
    removed.sort();
    let out = json!({
        "embedded_count": embedded.len(),
        "live_detected_count": live.len(),
        "added": added,
        "removed": removed,
    });
    if as_json {
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
    } else {
        println!(
            "Embedded: {} | Live parsed: {} | Added: {} | Removed: {}",
            embedded.len(),
            live.len(),
            added.len(),
            removed.len()
        );
        if !added.is_empty() {
            println!("Added: {}", added.join(", "));
        }
        if !removed.is_empty() {
            println!("Removed: {}", removed.join(", "));
        }
    }
}

async fn run_audit(flags: &HashMap<String, String>) {
    let base_cfg = build_config(flags.get("base-url").map(String::as_str));
    let api_key = base_cfg.api_key.clone();
    let base_url = base_cfg.base_url.clone();
    let out_file = flags.get("out").map(String::as_str);
    let save_audio = flags.get("save-audio").map(PathBuf::from);
    if let Some(ref dir) = save_audio {
        let _ = fs::create_dir_all(dir);
    }

    let companion = SarvamCompanionClient::with_base_url(&api_key, &base_url).unwrap();
    let raw_http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap();

    let mut raw_cfg = ClientConfig::new(&api_key);
    raw_cfg.base_url = base_url.clone();
    raw_cfg.max_in_flight = 8;
    raw_cfg.max_retries = 0;
    raw_cfg.clamp_loudness = false;
    let raw_client = BulbulSafeClient::new(raw_cfg).unwrap();

    let ts = unix_now();
    let mut checks: Vec<Value> = Vec::new();
    println!("Running 10 live bulbul:v4-pro audit probes against {base_url}...\n");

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
            c.synthesize_chunk(&format!("Audit concurrency probe {i} at {ts}."), &opts)
                .await
                .map(|(_, r, _)| ("200".to_string(), r.request_id))
                .unwrap_or_else(|e| (e.to_string(), None))
        }));
    }
    let (mut ok_count, mut hit_429) = (0usize, false);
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
    checks.push(json!({ "probe": "concurrency_5x", "succeeded": ok_count, "hit_429": hit_429, "details": conc_details }));

    // 2. Unsupported [BRACKET] tag probe + Saaras WER
    let bracket_text = "A [CHUCKLE] B [YAWN] C.";
    let bracket_entry = match raw_client
        .synthesize_chunk(
            bracket_text,
            &SpeakOptions {
                language_code: "en-IN".into(),
                speaker: Some("aparna_en_companion".into()),
                ..Default::default()
            },
        )
        .await
    {
        Ok((wav, rep, _)) => {
            if let Some(ref d) = save_audio {
                let _ = fs::write(d.join("probe2_bracket.wav"), &wav);
            }
            let heard = companion
                .transcribe_with_mode(
                    wav,
                    "bracket.wav",
                    "audio/wav",
                    Some("en-IN"),
                    Some("verbatim"),
                )
                .await
                .map(|t| t.transcript)
                .unwrap_or_else(|e| format!("[STT error: {e}]"));
            let m = compute_wer_cer("A B C.", &heard);
            println!(
                "  [2/10] Bracket tags:         heard=\"{heard}\" | wer={:.2}",
                m.wer
            );
            json!({ "probe": "unsupported_brackets", "input": bracket_text, "heard": heard, "wer": m.wer, "warnings": rep.warnings, "request_id": rep.request_id })
        }
        Err(e) => json!({ "probe": "unsupported_brackets", "error": e.to_string() }),
    };
    checks.push(bracket_entry);

    // 3. HTML tag leakage probe
    let html_text = "<b>bold text</b> check.";
    let html_entry = match raw_client
        .synthesize_chunk(
            html_text,
            &SpeakOptions {
                language_code: "en-IN".into(),
                speaker: Some("aparna_en_companion".into()),
                ..Default::default()
            },
        )
        .await
    {
        Ok((wav, rep, _)) => {
            if let Some(ref d) = save_audio {
                let _ = fs::write(d.join("probe3_html.wav"), &wav);
            }
            let heard = companion
                .transcribe_with_mode(
                    wav,
                    "html.wav",
                    "audio/wav",
                    Some("en-IN"),
                    Some("verbatim"),
                )
                .await
                .map(|t| t.transcript)
                .unwrap_or_else(|e| format!("[STT error: {e}]"));
            let m = compute_wer_cer("bold text check.", &heard);
            println!(
                "  [3/10] HTML tag leak:        heard=\"{heard}\" | wer={:.2}",
                m.wer
            );
            json!({ "probe": "html_literal_readout", "input": html_text, "heard": heard, "wer": m.wer, "warnings": rep.warnings, "request_id": rep.request_id })
        }
        Err(e) => json!({ "probe": "html_literal_readout", "error": e.to_string() }),
    };
    checks.push(html_entry);

    // 4. Loudness sweep (1.0, 1.5, 2.0, 2.5) with LUFS + true-peak dBTP
    let mut clip_results = Vec::new();
    for ld in [1.0f32, 1.5f32, 2.0f32, 2.5f32] {
        match raw_client
            .synthesize_chunk(
                "<shout>UNBELIEVABLE FINISH RIGHT AT THE BUZZER!</shout>",
                &SpeakOptions {
                    language_code: "en-IN".into(),
                    speaker: Some("ashwin_en_sports_energetic".into()),
                    loudness: ld,
                    ..Default::default()
                },
            )
            .await
        {
            Ok((wav, rep, _)) => {
                let clip = inspect_wav_clipping(&wav).ok();
                let cs = clip.as_ref().map(|c| c.clipped_samples).unwrap_or(0);
                let tp = clip.as_ref().map(|c| c.true_peak_dbtp).unwrap_or(0.0);
                println!("  [4/10] Loudness {ld:.1}:        clipped={cs} tp={tp:.2} dBTP");
                clip_results.push(json!({ "loudness": ld, "clipping": clip, "warnings": rep.warnings, "request_id": rep.request_id }));
            }
            Err(e) => clip_results.push(json!({ "loudness": ld, "error": e.to_string() })),
        }
    }
    checks.push(json!({ "probe": "loudness_clipping", "results": clip_results }));

    // 5. Cold HTTP streaming TTFB
    let mut byte_count = 0usize;
    let stream_entry = match raw_client
        .synthesize_stream_with_callback(
            &format!("Cold stream timing audit probe {ts} measuring first audio byte."),
            &SpeakOptions {
                mode: ApiMode::Stream,
                language_code: "en-IN".into(),
                speaker: Some("shubh_en_audiobook".into()),
                output_audio_codec: "mp3".into(),
                ..Default::default()
            },
            |bytes| byte_count += bytes.len(),
        )
        .await
    {
        Ok((rep, _)) => {
            println!(
                "  [5/10] Cold HTTP stream:     ttfb={}ms total={}ms bytes={byte_count}",
                rep.first_chunk_ms, rep.latency_ms
            );
            json!({ "probe": "cold_http_stream", "headers_ms": rep.headers_ms, "first_chunk_ms": rep.first_chunk_ms, "total_ms": rep.latency_ms, "bytes": byte_count, "warnings": rep.warnings, "request_id": rep.request_id })
        }
        Err(e) => json!({ "probe": "cold_http_stream", "error": e.to_string() }),
    };
    checks.push(stream_entry);

    // 6. Regional & hidden voices
    let gu = raw_client
        .synthesize_chunk(
            "નમસ્તે! આ બુલબુલ પ્રો ઓડિટ ટેસ્ટ છે.",
            &SpeakOptions {
                language_code: "gu-IN".into(),
                speaker: Some("pooja_gu_conversational".into()),
                ..Default::default()
            },
        )
        .await;
    let as_raw = raw_http.post(format!("{base_url}/text-to-speech")).header("api-subscription-key", &api_key).json(&json!({ "text": "নমস্কাৰ, আপুনি কেনে আছে?", "language_code": "as-IN", "model": "bulbul:v4-pro", "speaker": "kangkana_as_conversational", "output_audio_codec": "wav" })).send().await;
    let (as_raw_status, as_raw_req_id, as_raw_error) = match as_raw {
        Ok(r) => {
            let status = r.status().as_u16();
            let hdr_rid = r
                .headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let body = r.text().await.unwrap_or_default();
            let rid = hdr_rid.or_else(|| {
                serde_json::from_str::<Value>(&body)
                    .ok()
                    .and_then(|v| v["request_id"].as_str().map(str::to_string))
            });
            let err = (status >= 400).then(|| body.chars().take(300).collect::<String>());
            (status, rid, err)
        }
        Err(e) => (0, None, Some(e.to_string())),
    };
    let as_bn = raw_client
        .synthesize_chunk(
            "নমস্কাৰ, আপুনি কেনে আছে?",
            &SpeakOptions {
                language_code: "bn-IN".into(),
                speaker: Some("kangkana_as_conversational".into()),
                ..Default::default()
            },
        )
        .await;
    let ml = raw_client
        .synthesize_chunk(
            "പ്രകാശം നേർരേഖയിൽ സഞ്ചരിക്കുന്നു.",
            &SpeakOptions {
                language_code: "ml-IN".into(),
                speaker: Some("roopa_hi_narration".into()),
                ..Default::default()
            },
        )
        .await;
    let od = raw_client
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
        gu.is_ok(),
        as_bn.is_ok(),
        ml.is_ok(),
        od.is_ok()
    );
    let extract_rid_err = |r: &Result<
        (Vec<u8>, bulbul_safe::ChunkReport, Vec<String>),
        bulbul_safe::BulbulError,
    >|
     -> (Option<String>, Option<String>) {
        match r {
            Ok((_, rep, _)) => (rep.request_id.clone(), None),
            Err(e) => (None, Some(e.to_string())),
        }
    };
    let (gu_rid, gu_err) = extract_rid_err(&gu);
    let (as_bn_rid, as_bn_err) = extract_rid_err(&as_bn);
    let (ml_rid, ml_err) = extract_rid_err(&ml);
    let (od_rid, od_err) = extract_rid_err(&od);
    checks.push(json!({
        "probe": "regional_and_hidden_voices",
        "gujarati_ok": gu.is_ok(),
        "gujarati_request_id": gu_rid,
        "gujarati_error": gu_err,
        "assamese_raw_status": as_raw_status,
        "assamese_raw_request_id": as_raw_req_id,
        "assamese_raw_error": as_raw_error,
        "assamese_via_bn_ok": as_bn.is_ok(),
        "assamese_via_bn_request_id": as_bn_rid,
        "assamese_via_bn_error": as_bn_err,
        "malayalam_fallback_ok": ml.is_ok(),
        "malayalam_request_id": ml_rid,
        "malayalam_error": ml_err,
        "odia_fallback_ok": od.is_ok(),
        "odia_request_id": od_rid,
        "odia_error": od_err,
    }));

    // Helper capturing status, request_id, and truncated error body on raw probes.
    let probe_post = |url: String, payload: Value| {
        let client = raw_http.clone();
        let key = api_key.clone();
        async move {
            match client
                .post(url)
                .header("api-subscription-key", key)
                .json(&payload)
                .send()
                .await
            {
                Ok(r) => {
                    let status = r.status().as_u16();
                    let hdr_rid = r
                        .headers()
                        .get("x-request-id")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string);
                    let body = r.text().await.unwrap_or_default();
                    let rid = hdr_rid.or_else(|| {
                        serde_json::from_str::<Value>(&body)
                            .ok()
                            .and_then(|v| v["request_id"].as_str().map(str::to_string))
                    });
                    let err = (status >= 400).then(|| body.chars().take(300).collect::<String>());
                    (status, rid, err)
                }
                Err(e) => (0, None, Some(e.to_string())),
            }
        }
    };

    // 7. OPUS 22050 Hz raw probe
    let (opus_status, opus_rid, opus_err) = probe_post(
        format!("{base_url}/text-to-speech"),
        json!({ "text": "Opus probe.", "language_code": "en-IN", "model": "bulbul:v4-pro", "speaker": "shubh_en_audiobook", "speech_sample_rate": 22050, "output_audio_codec": "opus" }),
    )
    .await;
    println!("  [7/10] OPUS 22050 Hz raw:    status={opus_status}");
    checks.push(json!({ "probe": "opus_22050_error", "status": opus_status, "request_id": opus_rid, "error": opus_err }));

    // 8. Stream 32000 Hz raw probe
    let (s32_status, s32_rid, s32_err) = probe_post(
        format!("{base_url}/text-to-speech/stream"),
        json!({ "text": "Stream cap probe.", "language_code": "en-IN", "model": "bulbul:v4-pro", "speaker": "shubh_en_audiobook", "speech_sample_rate": 32000, "output_audio_codec": "mp3" }),
    )
    .await;
    println!("  [8/10] Stream 32000 Hz raw:  status={s32_status}");
    checks.push(json!({ "probe": "stream_32000_cap", "status": s32_status, "request_id": s32_rid, "error": s32_err }));

    // 9. Devanagari 500 vs 501 Unicode char limit
    let repeated = "प्रकाश सीधी रेखा में चलता है और काँच में मुड़ता है। ".repeat(16);
    let mut lim_results = Vec::new();
    for len in [500usize, 501usize] {
        let txt: String = repeated.chars().take(len).collect();
        let (st, rid, err) = probe_post(
            format!("{base_url}/text-to-speech"),
            json!({ "text": txt, "language_code": "hi-IN", "model": "bulbul:v4-pro", "speaker": "shruti_hi_edtech", "output_audio_codec": "wav" }),
        )
        .await;
        println!("  [9/10] Devanagari {len} chars: status={st}");
        lim_results.push(json!({ "unicode_chars": len, "utf8_bytes": txt.len(), "status": st, "request_id": rid, "error": err }));
    }
    checks.push(json!({ "probe": "unicode_500_vs_501_limit", "results": lim_results }));

    // 10. Spectral HF ratio + LUFS comparison: modal vs <whisper>
    let para = "Wait by the wooden door until footsteps stop outside. Keep your voice low and steady until midnight.";
    let n_res = raw_client
        .synthesize_chunk(
            para,
            &SpeakOptions {
                language_code: "en-IN".into(),
                speaker: Some("rustom_en_suspense".into()),
                ..Default::default()
            },
        )
        .await;
    let w_res = raw_client
        .synthesize_chunk(
            &format!("<whisper>{para}</whisper>"),
            &SpeakOptions {
                language_code: "en-IN".into(),
                speaker: Some("rustom_en_suspense".into()),
                ..Default::default()
            },
        )
        .await;
    let n_metrics = n_res
        .as_ref()
        .ok()
        .and_then(|(wav, _, _)| inspect_wav_clipping(wav).ok());
    let w_metrics = w_res
        .as_ref()
        .ok()
        .and_then(|(wav, _, _)| inspect_wav_clipping(wav).ok());
    let (n_rid, n_err) = extract_rid_err(&n_res);
    let (w_rid, w_err) = extract_rid_err(&w_res);
    println!(
        "  [10/10] Whisper spectral HF: neutral={} whisper={}",
        n_metrics
            .as_ref()
            .map(|m| format!("{:.3}", m.spectral_hf_ratio))
            .unwrap_or_else(|| "err".into()),
        w_metrics
            .as_ref()
            .map(|m| format!("{:.3}", m.spectral_hf_ratio))
            .unwrap_or_else(|| "err".into()),
    );
    checks.push(json!({
        "probe": "whisper_spectral_hf",
        "neutral": n_metrics,
        "neutral_request_id": n_rid,
        "neutral_error": n_err,
        "whisper": w_metrics,
        "whisper_request_id": w_rid,
        "whisper_error": w_err,
    }));

    let summary = json!({ "timestamp_unix": ts, "base_url": base_url, "model": "bulbul:v4-pro", "probe_count": checks.len(), "checks": checks });
    if let Some(path) = out_file {
        if let Err(e) = fs::write(path, serde_json::to_string_pretty(&summary).unwrap()) {
            eprintln!("Warning: could not write {path}: {e}");
        } else {
            println!("\nSaved audit JSON to {path}");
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
    let tail = &raw[1..];

    match cmd {
        "help" | "--help" | "-h" => print_help(),
        "version" | "--version" | "-V" => println!("bulbul-safe {VERSION}"),
        "voices" => {
            let (pos, flags, bools) =
                parse_strict_args(tail, &["lang", "domain", "search"], &["json"]).unwrap_or_else(
                    |e| {
                        eprintln!("{e}");
                        process::exit(2);
                    },
                );
            let matches = list_voices(
                flags.get("lang").map(String::as_str),
                flags.get("domain").map(String::as_str),
                flags
                    .get("search")
                    .or_else(|| pos.first())
                    .map(String::as_str),
            );
            if bools.contains("json") {
                println!("{}", serde_json::to_string_pretty(&matches).unwrap());
            } else {
                println!("Found {} bulbul:v4-pro voices:\n", matches.len());
                for v in matches {
                    let route = v
                        .routed_via
                        .map(|r| format!(" (routed via {r})"))
                        .unwrap_or_default();
                    println!(
                        "  {:<36} lang={:<5} style={}{}",
                        v.id, v.lang_tag, v.style, route
                    );
                }
            }
        }
        "sync-voices" => {
            let (_, flags, bools) = parse_strict_args(tail, &["base-url"], &["json"])
                .unwrap_or_else(|e| {
                    eprintln!("{e}");
                    process::exit(2);
                });
            run_sync_voices(&flags, bools.contains("json")).await;
        }
        "sanitize" => {
            let (pos, flags, bools) = parse_strict_args(
                tail,
                &["text", "lang"],
                &["no-normalize", "no-stem", "strip-tags", "json"],
            )
            .unwrap_or_else(|e| {
                eprintln!("{e}");
                process::exit(2);
            });
            let input = flags.get("text").cloned().unwrap_or_else(|| pos.join(" "));
            let opts = SanitizeOptions {
                enabled: true,
                map_aliases: true,
                normalize_textbook: !bools.contains("no-stem"),
                normalize_indic: !bools.contains("no-normalize"),
                strip_all_tags: bools.contains("strip-tags"),
                language_code: flags.get("lang").cloned(),
            };
            let res = sanitize_for_bulbul(&input, &opts);
            if bools.contains("json") {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                println!("{}", res.text);
                if !res.repairs.is_empty() {
                    eprintln!("Applied: {}", res.repairs.join(", "));
                }
            }
        }
        "parse" => {
            let (pos, flags, bools) =
                parse_strict_args(tail, &["lang", "out", "base-url"], &["json"]).unwrap_or_else(
                    |e| {
                        eprintln!("{e}");
                        process::exit(2);
                    },
                );
            let Some(path) = pos.first() else {
                eprintln!(
                    "Usage: bulbul-safe parse <file.pdf|image> [--lang en-IN] [--out extracted.txt]"
                );
                process::exit(2);
            };
            run_parse(path, &flags, bools.contains("json")).await;
        }
        "batch" => {
            let (pos, flags, bools) = parse_strict_args(
                tail,
                &[
                    "out", "lang", "speaker", "pace", "pitch", "loudness", "dict-id", "base-url",
                ],
                &["json"],
            )
            .unwrap_or_else(|e| {
                eprintln!("{e}");
                process::exit(2);
            });
            let Some(in_dir) = pos.first() else {
                eprintln!("Usage: bulbul-safe batch <input_dir> --out <output_dir>");
                process::exit(2);
            };
            let out_dir = flags.get("out").map(String::as_str).unwrap_or("outputs");
            run_batch(in_dir, out_dir, &flags, bools.contains("json")).await;
        }
        "eval" => {
            let (_, flags, bools) = parse_strict_args(
                tail,
                &["suite", "out-dir", "compare", "base-url"],
                &["asr-verify", "fail-on-regression", "json"],
            )
            .unwrap_or_else(|e| {
                eprintln!("{e}");
                process::exit(2);
            });
            run_eval(&flags, &bools).await;
        }
        "bench" => {
            let (_, flags, bools) = parse_strict_args(
                tail,
                &["text", "concurrency", "runs", "mode", "lang", "base-url"],
                &["json"],
            )
            .unwrap_or_else(|e| {
                eprintln!("{e}");
                process::exit(2);
            });
            run_bench(&flags, bools.contains("json")).await;
        }
        "audit" => {
            let (_, flags, _) = parse_strict_args(tail, &["out", "base-url", "save-audio"], &[])
                .unwrap_or_else(|e| {
                    eprintln!("{e}");
                    process::exit(2);
                });
            run_audit(&flags).await;
        }
        "speak" => {
            let (pos, flags, bools) = parse_strict_args(
                tail,
                &[
                    "text",
                    "out",
                    "lang",
                    "translate",
                    "style",
                    "model",
                    "speaker",
                    "mode",
                    "codec",
                    "sample-rate",
                    "pace",
                    "pitch",
                    "loudness",
                    "max-chars",
                    "pause-sec",
                    "target-lufs",
                    "dict-id",
                    "base-url",
                ],
                &[
                    "no-crossfade",
                    "no-headroom",
                    "no-normalize",
                    "no-sanitize",
                    "dry-run",
                    "json",
                ],
            )
            .unwrap_or_else(|e| {
                eprintln!("{e}");
                process::exit(2);
            });

            let src_lang = flags
                .get("lang")
                .cloned()
                .unwrap_or_else(|| "en-IN".to_string());
            let as_json = bools.contains("json");
            let dry_run = bools.contains("dry-run");

            let mut text = if let Some(t) = flags.get("text") {
                t.clone()
            } else if let Some(path_str) = pos.first() {
                if path_str == "-" {
                    let mut buf = String::new();
                    io::stdin().read_to_string(&mut buf).unwrap_or_else(|e| {
                        eprintln!("Failed to read stdin: {e}");
                        process::exit(1);
                    });
                    buf
                } else {
                    let path = Path::new(path_str);
                    if let Some(mime) = doc_mime_for_path(path) {
                        if dry_run {
                            eprintln!("--dry-run does not call Document AI for binary files");
                            process::exit(2);
                        }
                        let bytes = fs::read(path).unwrap_or_else(|e| {
                            eprintln!("Failed to read {path_str}: {e}");
                            process::exit(1);
                        });
                        let cfg = build_config(flags.get("base-url").map(String::as_str));
                        let companion =
                            SarvamCompanionClient::with_base_url(&cfg.api_key, &cfg.base_url)
                                .unwrap();
                        let filename = path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("document.pdf");
                        companion
                            .parse_document(bytes, filename, mime, &src_lang)
                            .await
                            .unwrap_or_else(|e| {
                                eprintln!("Document AI extraction failed: {e}");
                                process::exit(1);
                            })
                            .text
                    } else {
                        fs::read_to_string(path).unwrap_or_else(|e| {
                            eprintln!("Failed to read {path_str}: {e}");
                            process::exit(1);
                        })
                    }
                }
            } else {
                eprintln!("Provide an input file path, '-' for stdin, or --text \"...\"");
                process::exit(2);
            };

            let style = parse_style(&flags).unwrap_or_else(|e| {
                eprintln!("{e}");
                process::exit(2);
            });
            let pace = parse_f32_flag(&flags, "pace", 1.0).unwrap_or_else(|e| {
                eprintln!("{e}");
                process::exit(2);
            });
            let pitch = parse_f32_flag(&flags, "pitch", 0.0).unwrap_or_else(|e| {
                eprintln!("{e}");
                process::exit(2);
            });
            let loudness = parse_f32_flag(&flags, "loudness", 1.0).unwrap_or_else(|e| {
                eprintln!("{e}");
                process::exit(2);
            });
            let sample_rate = parse_u32_flag(&flags, "sample-rate", 22050).unwrap_or_else(|e| {
                eprintln!("{e}");
                process::exit(2);
            });
            let max_chars = parse_usize_flag(&flags, "max-chars", 440).unwrap_or_else(|e| {
                eprintln!("{e}");
                process::exit(2);
            });
            let pause_sec = parse_f64_flag(&flags, "pause-sec")
                .unwrap_or_else(|e| {
                    eprintln!("{e}");
                    process::exit(2);
                })
                .unwrap_or(0.0);
            let target_lufs = parse_f64_flag(&flags, "target-lufs").unwrap_or_else(|e| {
                eprintln!("{e}");
                process::exit(2);
            });

            let codec = flags
                .get("codec")
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_else(|| "wav".to_string());
            if !matches!(codec.as_str(), "wav" | "mp3" | "flac" | "aac" | "opus") {
                eprintln!("Invalid --codec '{codec}' (expected wav, mp3, flac, aac, or opus)");
                process::exit(2);
            }
            let mode = match flags.get("mode").map(|s| s.to_ascii_lowercase()).as_deref() {
                None | Some("rest") => ApiMode::Rest,
                Some("stream") => ApiMode::Stream,
                Some(other) => {
                    eprintln!("Invalid --mode '{other}' (expected rest or stream)");
                    process::exit(2);
                }
            };

            let target_lang = flags
                .get("translate")
                .cloned()
                .unwrap_or_else(|| src_lang.clone());
            let sanitize_lang = if dry_run && flags.contains_key("translate") {
                src_lang.clone()
            } else {
                target_lang.clone()
            };
            let sanitize_opts = SanitizeOptions {
                enabled: !bools.contains("no-sanitize"),
                map_aliases: !bools.contains("no-sanitize"),
                normalize_textbook: !bools.contains("no-sanitize"),
                normalize_indic: !bools.contains("no-normalize") && !bools.contains("no-sanitize"),
                strip_all_tags: false,
                language_code: Some(sanitize_lang),
            };

            let model_name = flags
                .get("model")
                .cloned()
                .unwrap_or_else(|| "bulbul:v4-pro".to_string());
            let spec = bulbul_safe::ModelSpec::for_model(&model_name);
            let effective_max = if flags.contains_key("max-chars") {
                max_chars.min(spec.api_char_limit.saturating_sub(15))
            } else {
                spec.recommended_chunk_chars
                    .min(spec.api_char_limit.saturating_sub(15))
            };

            if dry_run {
                let san = if bools.contains("no-sanitize") {
                    text.clone()
                } else {
                    sanitize_for_bulbul(&text, &sanitize_opts).text
                };
                let chunks = chunk_text(
                    &san,
                    &ChunkOptions {
                        max_chars: effective_max,
                        carry_emotion: true,
                    },
                );
                let preview_client = BulbulSafeClient::new(ClientConfig::new("dry-run")).unwrap();
                let preview_opts = SpeakOptions {
                    model: model_name.clone(),
                    mode,
                    language_code: target_lang.clone(),
                    speaker: flags.get("speaker").cloned(),
                    pace,
                    pitch,
                    loudness,
                    speech_sample_rate: sample_rate,
                    output_audio_codec: codec.clone(),
                    dict_id: flags.get("dict-id").cloned(),
                    ..Default::default()
                };
                let prep = preview_client.prepare_request(&san, &preview_opts);
                let payload = json!({
                    "dry_run": true,
                    "model": model_name,
                    "source_lang": src_lang,
                    "target_lang": target_lang,
                    "routed_language_code": prep.payload.language_code,
                    "resolved_speaker": prep.payload.speaker,
                    "codec": prep.payload.output_audio_codec,
                    "sample_rate": prep.payload.speech_sample_rate,
                    "loudness": prep.payload.loudness,
                    "mode": mode,
                    "guards": prep.guards,
                    "chars": san.chars().count(),
                    "chunks": chunks,
                });
                println!("{}", serde_json::to_string_pretty(&payload).unwrap());
                return;
            }

            let cfg = build_config(flags.get("base-url").map(String::as_str));
            let client = BulbulSafeClient::new(cfg.clone()).unwrap();

            if let Some(tl) = flags.get("translate")
                && tl != &src_lang
            {
                let pre_clean = if bools.contains("no-sanitize") {
                    text.clone()
                } else {
                    sanitize_for_bulbul(
                        &text,
                        &SanitizeOptions {
                            enabled: true,
                            map_aliases: true,
                            normalize_textbook: false,
                            normalize_indic: false,
                            strip_all_tags: false,
                            language_code: Some(src_lang.clone()),
                        },
                    )
                    .text
                };
                if !pre_clean.trim().is_empty() {
                    let companion =
                        SarvamCompanionClient::with_base_url(&cfg.api_key, &cfg.base_url).unwrap();
                    text = companion
                        .translate_with_style(&pre_clean, &src_lang, tl, style)
                        .await
                        .unwrap_or_else(|e| {
                            eprintln!("Translation failed: {e}");
                            process::exit(1);
                        });
                }
            }

            let out_path_raw = flags
                .get("out")
                .cloned()
                .unwrap_or_else(|| format!("output.{codec}"));
            let explicit_pause_override = if flags.contains_key("pause-sec") {
                Some(pause_sec.max(0.0))
            } else {
                None
            };
            let opts = SpeakOptions {
                model: flags
                    .get("model")
                    .cloned()
                    .unwrap_or_else(|| "bulbul:v4-pro".to_string()),
                mode,
                language_code: target_lang,
                speaker: flags.get("speaker").cloned(),
                pace,
                pitch,
                loudness,
                speech_sample_rate: sample_rate,
                output_audio_codec: codec.clone(),
                dict_id: flags.get("dict-id").cloned(),
                pause_sec,
                pause_override_sec: explicit_pause_override,
                max_chars: effective_max,
                sanitize: sanitize_opts,
                use_crossfade: !bools.contains("no-crossfade"),
                target_lufs,
                normalize_headroom: !bools.contains("no-headroom"),
                headroom_ceiling_dbfs: -1.0,
                ..Default::default()
            };

            match client.speak(&text, &opts, false).await {
                Ok(res) => {
                    // Never write RIFF/WAVE bytes blindly under an `.mp3`/`.opus`/`.flac` filename.
                    let final_out = if res.mime_type == "audio/wav"
                        && Path::new(&out_path_raw)
                            .extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| !e.eq_ignore_ascii_case("wav"))
                    {
                        let renamed = Path::new(&out_path_raw).with_extension("wav");
                        eprintln!(
                            "Note: multi-chunk output switched to WAV; saving to {} instead of {out_path_raw}",
                            renamed.display()
                        );
                        renamed.to_string_lossy().to_string()
                    } else {
                        out_path_raw
                    };

                    if let Err(e) = fs::write(&final_out, &res.audio) {
                        eprintln!("Failed to write {final_out}: {e}");
                        process::exit(1);
                    }

                    if as_json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "output": final_out,
                                "mime_type": res.mime_type,
                                "audio_bytes": res.audio.len(),
                                "total_ms": res.total_ms,
                                "telemetry": res.telemetry,
                                "clipping": res.clipping,
                                "repairs": res.repairs,
                                "warnings": res.warnings,
                                "request_ids": res.request_ids,
                            }))
                            .unwrap()
                        );
                    } else {
                        println!(
                            "Saved {final_out} ({:.1} KB, {}) in {} ms",
                            res.audio.len() as f64 / 1024.0,
                            res.mime_type,
                            res.total_ms
                        );
                        println!(
                            "Chunks: {} | p50={:.0}ms p95={:.0}ms | RTF p50={:.2} | Retries: {} | AIMD limit: {}",
                            res.telemetry.total_chunks,
                            res.telemetry.p50_ms,
                            res.telemetry.p95_ms,
                            res.telemetry.rtf_p50,
                            res.telemetry.total_retries,
                            res.telemetry.aimd_final_limit
                        );
                        if !res.request_ids.is_empty() {
                            println!("Request IDs: {}", res.request_ids.join(", "));
                        }
                        if let Some(ref clip) = res.clipping {
                            println!(
                                "Audio QA: dur={:.2}s raw_clipped={} raw_tp={:.2}dBTP raw_lufs={:.1} out_tp={:.2}dBTP out_lufs={:.1} hf_ratio={:.3}",
                                clip.duration_sec,
                                clip.raw_clipped_samples,
                                clip.raw_true_peak_dbtp,
                                clip.raw_lufs,
                                clip.true_peak_dbtp,
                                clip.lufs,
                                clip.spectral_hf_ratio
                            );
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Synthesis failed: {e}");
                    process::exit(1);
                }
            }
        }
        "refine" => {
            let (pos, flags, bools) = parse_strict_args(
                tail,
                &["text", "mode", "lang", "base-url"],
                &["json", "no-strict-numbers"],
            )
            .unwrap_or_else(|e| {
                eprintln!("{e}");
                process::exit(2);
            });
            let input = if let Some(t) = flags.get("text") {
                t.clone()
            } else if let Some(first) = pos.first() {
                if first == "-" {
                    let mut buf = String::new();
                    std::io::Read::read_to_string(&mut std::io::stdin(), &mut buf).unwrap_or_else(
                        |e| {
                            eprintln!("Failed to read stdin: {e}");
                            process::exit(1);
                        },
                    );
                    buf
                } else if std::path::Path::new(first).is_file() {
                    std::fs::read_to_string(first).unwrap_or_else(|e| {
                        eprintln!("Failed to read {first}: {e}");
                        process::exit(1);
                    })
                } else {
                    pos.join(" ")
                }
            } else {
                eprintln!(
                    "Usage: bulbul-safe refine (<text> | --text \"...\" | <file> | -) [--mode clean-ocr|spoken|hinglish|table-to-prose] [--lang en-IN] [--json]"
                );
                process::exit(2);
            };
            let mode_str = flags
                .get("mode")
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_else(|| "clean-ocr".to_string());
            let mode = match mode_str.as_str() {
                "clean-ocr" => bulbul_safe::RefineMode::CleanOcr,
                "spoken" => bulbul_safe::RefineMode::Spoken,
                "hinglish" => bulbul_safe::RefineMode::Hinglish,
                "table-to-prose" | "table" => bulbul_safe::RefineMode::TableToProse,
                other => {
                    eprintln!(
                        "Invalid --mode '{other}' (expected clean-ocr, spoken, hinglish, or table-to-prose)"
                    );
                    process::exit(2);
                }
            };
            let cfg = build_config(flags.get("base-url").map(String::as_str));
            let companion = SarvamCompanionClient::with_base_url(&cfg.api_key, &cfg.base_url)
                .unwrap_or_else(|e| {
                    eprintln!("{e}");
                    process::exit(1);
                });
            let lang = flags
                .get("lang")
                .cloned()
                .unwrap_or_else(|| "en-IN".to_string());
            let opts = bulbul_safe::RefineOptions {
                mode,
                language_code: lang.clone(),
                strict_numbers: !bools.contains("no-strict-numbers"),
            };
            let san_opts = SanitizeOptions {
                language_code: Some(lang),
                ..Default::default()
            };
            let res = companion.refine_for_tts(&input, &opts, &san_opts).await;
            if bools.contains("json") {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                println!(
                    "model={} mode={} used_llm={} latency={}ms",
                    res.model, res.mode, res.used_llm, res.latency_ms
                );
                if let Some(ref reason) = res.fallback_reason {
                    println!("fallback: {reason}");
                }
                for v in &res.violations {
                    println!("  violation [{}]: {}", v.rule_id, v.detail);
                }
                println!("\n{}", res.text);
            }
        }
        other => {
            eprintln!("Unknown command: {other}");
            print_help();
            process::exit(2);
        }
    }
}
