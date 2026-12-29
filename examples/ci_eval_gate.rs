//! Offline example: CI/QA audio regression gate using `bulbul_safe::eval`.
//!
//! Demonstrates how teams gate TTS prompt/model changes in GitHub Actions:
//! - Normalized WER/CER scoring (raw HTML readout vs clean guarded transcript)
//! - Robust Modified Z-score duration anomaly detection (`13.79 s` runaway vs `3.89 s`)
//! - Neural repetition-loop hallucination detection
//! - Baseline-vs-candidate regression diffing + JUnit XML output
//!
//! Run offline (zero API key required):
//!   cargo run --example ci_eval_gate

use bulbul_safe::eval::{
    EvalCaseResult, EvalReport, check_duration_anomaly, compare_reports, compute_wer_cer,
    detect_repetition_loops, report_to_junit_xml,
};

fn main() {
    println!("bulbul-safe · CI / QA Audio Regression Gate Example\n");

    // 1. WER/CER comparison on real `<b>bold text</b> check.` readout capture.
    let reference = "bold text check";
    let raw_asr = "less than B greater than bold text less than by B greater than check";
    let safe_asr = "bold text check";
    let raw_err = compute_wer_cer(reference, raw_asr);
    let safe_err = compute_wer_cer(reference, safe_asr);
    println!("[1] WER / CER vs reference \"{reference}\"");
    println!(
        "  Raw API:     WER={:.2} | CER={:.2} | sim={:.2}",
        raw_err.wer, raw_err.cer, raw_err.normalized_similarity
    );
    println!(
        "  bulbul-safe: WER={:.2} | CER={:.2} | sim={:.2}",
        safe_err.wer, safe_err.cer, safe_err.normalized_similarity
    );
    let indic_err = compute_wer_cer("वर्ष २०२६ में ₹५००", "वर्ष 2026 में ₹500");
    println!(
        "  Indic digits: WER={:.2} | CER={:.2} (२०२६/₹५०० == 2026/₹500)\n",
        indic_err.wer, indic_err.cer
    );

    // 2. Duration anomaly check on live textbook A/B (`13.79 s` vs `3.89 s`).
    let text = "Exam Tip: Water boils at 100 degrees Celsius.";
    let raw_dur = check_duration_anomaly(text, 13_790.0, 1.0, 0.88, false);
    let safe_dur = check_duration_anomaly(text, 3_890.0, 1.0, 0.88, false);
    println!("[2] Duration Anomaly (Modified Z-score)");
    println!(
        "  Raw (13.79 s):  status={} | z={:.2} | flagged={}",
        raw_dur.status, raw_dur.modified_z, raw_dur.flagged
    );
    println!(
        "  Safe (3.89 s):  status={} | z={:.2} | flagged={}\n",
        safe_dur.status, safe_dur.modified_z, safe_dur.flagged
    );

    // 3. Repetition loop hallucination detector (IRCTC announcement).
    let loop_ref = "train number 12951 rajdhani express is arriving on platform four";
    let hallucinated = "train number 12951 rajdhani express is arriving on is arriving on is arriving on platform four";
    let loops = detect_repetition_loops(loop_ref, hallucinated);
    println!("[3] Repetition Loop Detection");
    println!("  Reference:  \"{loop_ref}\"");
    println!("  Transcript: \"{hallucinated}\"");
    println!("  Flags:      {loops:?}\n");

    // 4. Baseline vs candidate regression diff + JUnit XML emitter.
    let baseline = EvalReport {
        suite: "golden_tts_suite".into(),
        version: "v0.4.1".into(),
        timestamp: "2026-12-26T00:00:00Z".into(),
        total_cases: 1,
        passed_cases: 1,
        failed_cases: 0,
        latency_p50_ms: 420.0,
        latency_p95_ms: 610.0,
        rtf_p50: 0.14,
        rtf_p95: 0.21,
        max_true_peak_dbtp: -0.9,
        total_raw_clipped: 0,
        wer_p95: Some(0.0),
        results: vec![EvalCaseResult {
            id: "html_bold_check".into(),
            category: "sanitization".into(),
            lang: "en-IN".into(),
            speaker: "aparna_en_companion".into(),
            passed: true,
            failures: vec![],
            request_ids: vec!["20261225_adaefd29".into()],
            duration_sec: 3.89,
            latency_ms: 420,
            rtf: 0.14,
            raw_clipped_samples: 0,
            raw_true_peak_dbtp: -0.9,
            raw_lufs: -16.1,
            spectral_hf_ratio: 0.08,
            duration_z: safe_dur.modified_z,
            duration_status: safe_dur.status,
            asr_transcript: Some(safe_asr.into()),
            wer: Some(safe_err.wer),
            cer: Some(safe_err.cer),
            repetition_loops: vec![],
        }],
    };

    let candidate = EvalReport {
        passed_cases: 0,
        failed_cases: 1,
        max_true_peak_dbtp: 0.0,
        total_raw_clipped: 70,
        wer_p95: Some(raw_err.wer),
        results: vec![EvalCaseResult {
            passed: false,
            failures: vec![
                "raw_clipped=70 > 0".into(),
                format!("wer={:.2} > max_wer=0.20", raw_err.wer),
            ],
            request_ids: vec!["20261225_63e73175".into()],
            duration_sec: 13.79,
            raw_clipped_samples: 70,
            raw_true_peak_dbtp: 0.0,
            duration_z: raw_dur.modified_z,
            duration_status: raw_dur.status,
            asr_transcript: Some(raw_asr.into()),
            wer: Some(raw_err.wer),
            cer: Some(raw_err.cer),
            ..baseline.results[0].clone()
        }],
        ..baseline.clone()
    };

    let diffs = compare_reports(&baseline, &candidate);
    println!("[4] Regression Diffs ({}):", diffs.len());
    for d in &diffs {
        println!("  - [{}] {}: {}", d.kind, d.case_id, d.detail);
    }

    let xml = report_to_junit_xml(&candidate);
    println!("\n[5] JUnit XML Output:\n{xml}");
}
