//! Evaluation, regression gating, and CI report emitters for `bulbul-safe`.
//!
//! Provides:
//! - Normalized Wagner-Fischer Word Error Rate (WER) & Character Error Rate (CER)
//! - N-gram repetition/loop detection for neural TTS stability hallucinations
//! - Robust Modified Z-score duration-per-character anomaly detection (Iglewicz & Hoaglin 1993)
//! - Versioned `EvalSuite` / `EvalReport`, baseline regression diffing, JUnit XML, and Markdown

use crate::sanitizer::strip_bulbul_tags;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
pub struct WerCerMetrics {
    pub ref_words: usize,
    pub hyp_words: usize,
    pub word_errors: usize,
    pub wer: f64,
    pub ref_chars: usize,
    pub char_errors: usize,
    pub cer: f64,
    pub normalized_similarity: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DurationAnomaly {
    pub speakable_chars: usize,
    pub duration_ms: f64,
    pub ms_per_char_adj: f64,
    pub modified_z: f64,
    pub active_speech_ratio: f64,
    pub status: String,
    pub flagged: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalCase {
    pub id: String,
    pub category: String,
    pub lang: String,
    #[serde(default)]
    pub speaker: Option<String>,
    pub text: String,
    #[serde(default = "default_pace")]
    pub pace: f64,
    #[serde(default = "default_loudness")]
    pub loudness: f64,
    #[serde(default = "default_max_wer")]
    pub max_wer: f64,
    #[serde(default = "default_max_cer")]
    pub max_cer: f64,
    #[serde(default)]
    pub expect_hf_ratio_above: Option<f64>,
}

fn default_pace() -> f64 {
    1.0
}
fn default_loudness() -> f64 {
    1.0
}
fn default_max_wer() -> f64 {
    0.20
}
fn default_max_cer() -> f64 {
    0.12
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalSuite {
    pub name: String,
    pub version: String,
    pub cases: Vec<EvalCase>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalCaseResult {
    pub id: String,
    pub category: String,
    pub lang: String,
    pub speaker: String,
    pub passed: bool,
    pub failures: Vec<String>,
    pub request_ids: Vec<String>,
    pub duration_sec: f64,
    pub latency_ms: u128,
    pub rtf: f64,
    pub raw_clipped_samples: usize,
    pub raw_true_peak_dbtp: f64,
    pub raw_lufs: f64,
    pub spectral_hf_ratio: f64,
    pub duration_z: f64,
    pub duration_status: String,
    #[serde(default)]
    pub asr_transcript: Option<String>,
    #[serde(default)]
    pub wer: Option<f64>,
    #[serde(default)]
    pub cer: Option<f64>,
    #[serde(default)]
    pub repetition_loops: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalReport {
    pub suite: String,
    pub version: String,
    pub timestamp: String,
    pub total_cases: usize,
    pub passed_cases: usize,
    pub failed_cases: usize,
    pub latency_p50_ms: f64,
    pub latency_p95_ms: f64,
    pub rtf_p50: f64,
    pub rtf_p95: f64,
    pub max_true_peak_dbtp: f64,
    pub total_raw_clipped: usize,
    pub wer_p95: Option<f64>,
    pub results: Vec<EvalCaseResult>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegressionDiff {
    pub case_id: String,
    pub kind: String,
    pub detail: String,
}

fn normalize_for_alignment(s: &str) -> String {
    static RE_HTML: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re_html =
        RE_HTML.get_or_init(|| regex::Regex::new(r"</?[A-Za-z][A-Za-z0-9_:-]*[^>]*>").unwrap());
    let no_html = re_html.replace_all(s, " ");
    let stripped = strip_bulbul_tags(&no_html);
    let mut out = String::with_capacity(stripped.len());
    for c in stripped.chars() {
        if matches!(
            c,
            '.' | ','
                | '!'
                | '?'
                | ';'
                | ':'
                | '"'
                | '\''
                | '\u{2018}'
                | '\u{2019}'
                | '\u{201C}'
                | '\u{201D}'
                | '('
                | ')'
                | '['
                | ']'
                | '<'
                | '>'
                | '।'
                | '॥'
                | '۔'
                | '-'
                | '—'
                | '–'
        ) {
            out.push(' ');
        } else if let Some(d) = match c {
            '\u{0966}'..='\u{096F}' => Some((b'0' + (c as u32 - 0x0966) as u8) as char),
            '\u{09E6}'..='\u{09EF}' => Some((b'0' + (c as u32 - 0x09E6) as u8) as char),
            '\u{0A66}'..='\u{0A6F}' => Some((b'0' + (c as u32 - 0x0A66) as u8) as char),
            '\u{0AE6}'..='\u{0AEF}' => Some((b'0' + (c as u32 - 0x0AE6) as u8) as char),
            '\u{0B66}'..='\u{0B6F}' => Some((b'0' + (c as u32 - 0x0B66) as u8) as char),
            '\u{0BE6}'..='\u{0BEF}' => Some((b'0' + (c as u32 - 0x0BE6) as u8) as char),
            '\u{0C66}'..='\u{0C6F}' => Some((b'0' + (c as u32 - 0x0C66) as u8) as char),
            '\u{0CE6}'..='\u{0CEF}' => Some((b'0' + (c as u32 - 0x0CE6) as u8) as char),
            '\u{0D66}'..='\u{0D6F}' => Some((b'0' + (c as u32 - 0x0D66) as u8) as char),
            _ => None,
        } {
            out.push(d);
        } else {
            for lc in c.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn levenshtein<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    let m = a.len();
    let n = b.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for (i, ai) in a.iter().enumerate() {
        curr[0] = i + 1;
        for (j, bj) in b.iter().enumerate() {
            let cost = usize::from(ai != bj);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

/// Compute normalized Word Error Rate (WER) and Character Error Rate (CER).
pub fn compute_wer_cer(reference: &str, hypothesis: &str) -> WerCerMetrics {
    let r_norm = normalize_for_alignment(reference);
    let h_norm = normalize_for_alignment(hypothesis);

    let r_words: Vec<&str> = r_norm.split_whitespace().collect();
    let h_words: Vec<&str> = h_norm.split_whitespace().collect();
    let word_errors = levenshtein(&r_words, &h_words);
    let wer = word_errors as f64 / r_words.len().max(1) as f64;

    let r_chars: Vec<char> = r_norm.chars().filter(|c| !c.is_whitespace()).collect();
    let h_chars: Vec<char> = h_norm.chars().filter(|c| !c.is_whitespace()).collect();
    let char_errors = levenshtein(&r_chars, &h_chars);
    let cer = char_errors as f64 / r_chars.len().max(1) as f64;

    WerCerMetrics {
        ref_words: r_words.len(),
        hyp_words: h_words.len(),
        word_errors,
        wer: (wer * 10_000.0).round() / 10_000.0,
        ref_chars: r_chars.len(),
        char_errors,
        cer: (cer * 10_000.0).round() / 10_000.0,
        normalized_similarity: ((1.0 - cer.min(1.0)) * 10_000.0).round() / 10_000.0,
    }
}

/// Detect hallucinated 3-gram repetition loops or excessive word inflation in ASR output.
pub fn detect_repetition_loops(reference: &str, hypothesis: &str) -> Vec<String> {
    let r_norm = normalize_for_alignment(reference);
    let h_norm = normalize_for_alignment(hypothesis);
    let r_words: Vec<&str> = r_norm.split_whitespace().collect();
    let h_words: Vec<&str> = h_norm.split_whitespace().collect();
    let mut flags = Vec::new();

    if h_words.len() >= 9 {
        let mut ref_counts: HashMap<String, usize> = HashMap::new();
        for w in r_words.windows(3) {
            *ref_counts.entry(w.join(" ")).or_insert(0) += 1;
        }
        let mut hyp_counts: HashMap<String, usize> = HashMap::new();
        for w in h_words.windows(3) {
            *hyp_counts.entry(w.join(" ")).or_insert(0) += 1;
        }
        for (gram, count) in hyp_counts {
            let ref_c = ref_counts.get(&gram).copied().unwrap_or(0);
            if count >= 3 && count > ref_c + 1 {
                flags.push(format!("3-gram loop ({count}x): \"{gram}\""));
            }
        }
    }

    if !r_words.is_empty() && h_words.len() as f64 / r_words.len() as f64 > 1.40 {
        flags.push(format!(
            "word inflation ({} hyp vs {} ref)",
            h_words.len(),
            r_words.len()
        ));
    }
    flags.sort();
    flags
}

/// Check speaking duration per character using robust Modified Z-score bounds.
pub fn check_duration_anomaly(
    text: &str,
    duration_ms: f64,
    pace: f64,
    active_speech_ratio: f64,
    is_indic: bool,
) -> DurationAnomaly {
    let speakable = strip_bulbul_tags(text);
    let c_speak = speakable
        .chars()
        .filter(|c| !c.is_whitespace())
        .count()
        .max(1);
    let r_adj = (duration_ms / c_speak as f64) * pace.max(0.25);

    // Empirical baselines at pace=1.0 (ms per non-space character)
    let (mu, mad) = if is_indic { (78.0, 20.0) } else { (68.0, 16.0) };
    let mz = 0.6745 * (r_adj - mu) / mad;

    let (status, flagged) = if c_speak >= 5 && duration_ms < 250.0 {
        ("truncated_short".to_string(), true)
    } else if r_adj < 22.0 || mz < -3.0 {
        ("truncated_fast".to_string(), true)
    } else if r_adj > 220.0 || mz > 3.5 {
        ("runaway_duration".to_string(), true)
    } else if c_speak >= 12 && active_speech_ratio < 0.35 {
        ("excessive_silence".to_string(), true)
    } else {
        ("ok".to_string(), false)
    };

    DurationAnomaly {
        speakable_chars: c_speak,
        duration_ms: (duration_ms * 100.0).round() / 100.0,
        ms_per_char_adj: (r_adj * 100.0).round() / 100.0,
        modified_z: (mz * 100.0).round() / 100.0,
        active_speech_ratio,
        status,
        flagged,
    }
}

/// Compare a candidate `EvalReport` against a previous baseline report.
pub fn compare_reports(baseline: &EvalReport, current: &EvalReport) -> Vec<RegressionDiff> {
    let mut diffs = Vec::new();
    let base_map: HashMap<&str, &EvalCaseResult> = baseline
        .results
        .iter()
        .map(|r| (r.id.as_str(), r))
        .collect();

    for cur in &current.results {
        if let Some(prev) = base_map.get(cur.id.as_str()) {
            if prev.passed && !cur.passed {
                diffs.push(RegressionDiff {
                    case_id: cur.id.clone(),
                    kind: "pass_to_fail".to_string(),
                    detail: cur.failures.join("; "),
                });
            }
            if cur.raw_clipped_samples > prev.raw_clipped_samples {
                diffs.push(RegressionDiff {
                    case_id: cur.id.clone(),
                    kind: "clipping_regression".to_string(),
                    detail: format!(
                        "raw_clipped {} -> {}",
                        prev.raw_clipped_samples, cur.raw_clipped_samples
                    ),
                });
            }
            if let (Some(pw), Some(cw)) = (prev.wer, cur.wer)
                && cw > pw + 0.08
            {
                diffs.push(RegressionDiff {
                    case_id: cur.id.clone(),
                    kind: "wer_regression".to_string(),
                    detail: format!("wer {pw:.3} -> {cw:.3}"),
                });
            }
        }
    }
    diffs
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Emit standard JUnit XML consumable by GitHub Actions, GitLab CI, and Jenkins.
pub fn report_to_junit_xml(report: &EvalReport) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<testsuites name=\"{}\" tests=\"{}\" failures=\"{}\">\n",
        xml_escape(&report.suite),
        report.total_cases,
        report.failed_cases
    ));
    out.push_str(&format!(
        "  <testsuite name=\"{}\" tests=\"{}\" failures=\"{}\">\n",
        xml_escape(&report.suite),
        report.total_cases,
        report.failed_cases
    ));
    for r in &report.results {
        out.push_str(&format!(
            "    <testcase classname=\"{}\" name=\"{}\" time=\"{:.3}\">\n",
            xml_escape(&r.category),
            xml_escape(&r.id),
            r.latency_ms as f64 / 1000.0
        ));
        if !r.passed {
            let msg = xml_escape(&r.failures.join(" | "));
            out.push_str(&format!(
                "      <failure type=\"EvalAssertionError\" message=\"{msg}\">{msg}</failure>\n"
            ));
        }
        let sysout = format!(
            "lang={} speaker={} dur={:.2}s rtf={:.2} raw_clipped={} tp={:.2}dBTP lufs={:.2} z={:.2} wer={} cer={} req={}",
            r.lang,
            r.speaker,
            r.duration_sec,
            r.rtf,
            r.raw_clipped_samples,
            r.raw_true_peak_dbtp,
            r.raw_lufs,
            r.duration_z,
            r.wer
                .map(|v| format!("{v:.3}"))
                .unwrap_or_else(|| "n/a".into()),
            r.cer
                .map(|v| format!("{v:.3}"))
                .unwrap_or_else(|| "n/a".into()),
            r.request_ids.join(",")
        );
        out.push_str(&format!(
            "      <system-out>{}</system-out>\n",
            xml_escape(&sysout)
        ));
        out.push_str("    </testcase>\n");
    }
    out.push_str("  </testsuite>\n</testsuites>\n");
    out
}

/// Emit concise Markdown report suitable for `$GITHUB_STEP_SUMMARY`.
pub fn report_to_markdown(report: &EvalReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "## bulbul-safe eval: {} (v{})\n\n",
        report.suite, report.version
    ));
    out.push_str(&format!(
        "- Cases: **{}/{} passed** ({} failed)\n- Latency: `p50={:.0} ms`, `p95={:.0} ms` | RTF: `p50={:.2}`, `p95={:.2}`\n- Audio: `max_true_peak={:.2} dBTP`, `total_raw_clipped={}`{}\n\n",
        report.passed_cases,
        report.total_cases,
        report.failed_cases,
        report.latency_p50_ms,
        report.latency_p95_ms,
        report.rtf_p50,
        report.rtf_p95,
        report.max_true_peak_dbtp,
        report.total_raw_clipped,
        report
            .wer_p95
            .map(|w| format!(" | WER `p95={w:.3}`"))
            .unwrap_or_default()
    ));
    out.push_str(
        "| Case | Lang | Status | Dur (s) | RTF | Clipped | dBTP | LUFS | Z | WER | Req ID |\n",
    );
    out.push_str("| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |\n");
    for r in &report.results {
        out.push_str(&format!(
            "| `{}` | `{}` | {} | {:.2} | {:.2} | {} | {:.2} | {:.1} | {:.2} | {} | `{}` |\n",
            r.id,
            r.lang,
            if r.passed { "PASS" } else { "FAIL" },
            r.duration_sec,
            r.rtf,
            r.raw_clipped_samples,
            r.raw_true_peak_dbtp,
            r.raw_lufs,
            r.duration_z,
            r.wer
                .map(|v| format!("{v:.3}"))
                .unwrap_or_else(|| "-".into()),
            r.request_ids.first().map(String::as_str).unwrap_or("n/a")
        ));
    }
    let failed: Vec<&EvalCaseResult> = report.results.iter().filter(|r| !r.passed).collect();
    if !failed.is_empty() {
        out.push_str("\n### Failures\n");
        for f in failed {
            out.push_str(&format!("- `{}`: {}\n", f.id, f.failures.join("; ")));
        }
    }
    out
}

pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let clamped = p.clamp(0.0, 1.0);
    let idx = clamped * (sorted.len() - 1) as f64;
    let lo = idx.floor() as usize;
    let hi = idx.ceil() as usize;
    let frac = idx - lo as f64;
    sorted[lo] * (1.0 - frac) + sorted[hi] * frac
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_wer_cer_across_english_and_devanagari() {
        let m = compute_wer_cer(
            "<b>Exam Tip:</b> Water boils at 100 degrees.",
            "exam tip water boils at 100 degrees",
        );
        assert_eq!(m.wer, 0.0);
        assert_eq!(m.cer, 0.0);

        let hi = compute_wer_cer("नमस्ते भारत।", "नमस्ते भारत");
        assert_eq!(hi.wer, 0.0);

        let bad = compute_wer_cer(
            "bold text check",
            "less than b greater than bold text check",
        );
        assert!(bad.wer > 1.0);
    }

    #[test]
    fn detects_repetition_loops_and_runaway_durations() {
        let loops = detect_repetition_loops(
            "hello world friend",
            "hello world friend hello world friend hello world friend",
        );
        assert!(!loops.is_empty());

        let runaway = check_duration_anomaly("Water boils at 100 C.", 13_790.0, 1.0, 0.72, false);
        assert!(runaway.flagged);
        assert_eq!(runaway.status, "runaway_duration");
        assert!(runaway.modified_z > 3.5);

        let clean = check_duration_anomaly(
            "Exam Tip: Water boils at 100 degrees Celsius.",
            3_200.0,
            1.0,
            0.84,
            false,
        );
        assert!(!clean.flagged);
        assert_eq!(clean.status, "ok");

        let indic = compute_wer_cer("परीक्षा २०२६ में १२ प्रश्न", "परीक्षा 2026 में 12 प्रश्न");
        assert_eq!(indic.wer, 0.0);
        assert_eq!(indic.cer, 0.0);
    }

    #[test]
    fn emits_valid_junit_xml_and_diffs_regressions() {
        let base = EvalReport {
            suite: "smoke".into(),
            version: "0.4.0".into(),
            timestamp: "2026-12-26T00:00:00Z".into(),
            total_cases: 1,
            passed_cases: 1,
            failed_cases: 0,
            latency_p50_ms: 800.0,
            latency_p95_ms: 800.0,
            rtf_p50: 0.4,
            rtf_p95: 0.4,
            max_true_peak_dbtp: -1.5,
            total_raw_clipped: 0,
            wer_p95: Some(0.05),
            results: vec![EvalCaseResult {
                id: "en_html".into(),
                category: "safety".into(),
                lang: "en-IN".into(),
                speaker: "aparna_en_companion".into(),
                passed: true,
                failures: vec![],
                request_ids: vec!["req_1".into()],
                duration_sec: 2.1,
                latency_ms: 800,
                rtf: 0.38,
                raw_clipped_samples: 0,
                raw_true_peak_dbtp: -1.5,
                raw_lufs: -18.0,
                spectral_hf_ratio: 0.14,
                duration_z: 0.2,
                duration_status: "ok".into(),
                asr_transcript: Some("exam tip".into()),
                wer: Some(0.05),
                cer: Some(0.02),
                repetition_loops: vec![],
            }],
        };
        let mut cur = base.clone();
        cur.passed_cases = 0;
        cur.failed_cases = 1;
        cur.results[0].passed = false;
        cur.results[0].raw_clipped_samples = 5;
        cur.results[0].wer = Some(0.30);
        cur.results[0].failures = vec!["clipped > 0 & <bad>".into()];

        let xml = report_to_junit_xml(&cur);
        assert!(xml.contains("&amp; &lt;bad&gt;"));
        assert!(xml.contains("<failure type=\"EvalAssertionError\""));

        let diffs = compare_reports(&base, &cur);
        assert_eq!(diffs.len(), 3);
    }
}
