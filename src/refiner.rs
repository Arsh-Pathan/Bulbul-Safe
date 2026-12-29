//! Guarded LLM text refinement layer for `bulbul-safe`.
//!
//! Uses Sarvam LLM (`sarvam-105b-conversations` at `temperature: 0.0`) as an
//! optional, proposal-only pre-flight stage to repair messy OCR text, disambiguate
//! abbreviations (`St.`, `Dr.`, `no.`), linearize Markdown tables into spoken
//! prose, and rewrite notes into natural spoken/Hinglish register.
//!
//! Every LLM candidate MUST pass deterministic safety checks in
//! [`verify_refinement`] before being accepted:
//! - Numeric / OTP / PIN / date / currency multiset preservation (folds Indic digits `०-९`)
//! - Zero newly injected angle, escaped-emotion, or bracket vocal tags
//! - Mode-specific length-ratio bounds (prevents truncation or runaway expansion)
//! - No empty output, code fences, or conversational preamble
//!
//! On any violation or API error, callers fall back automatically to
//! deterministic `sanitize_for_bulbul`.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RefineMode {
    #[default]
    CleanOcr,
    Spoken,
    Hinglish,
    TableToProse,
}

impl RefineMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "spoken" => Self::Spoken,
            "hinglish" => Self::Hinglish,
            "table-to-prose" | "table" => Self::TableToProse,
            _ => Self::CleanOcr,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::CleanOcr => "clean-ocr",
            Self::Spoken => "spoken",
            Self::Hinglish => "hinglish",
            Self::TableToProse => "table-to-prose",
        }
    }

    fn length_ratio_bounds(self) -> (f64, f64) {
        match self {
            Self::CleanOcr => (0.70, 1.40),
            Self::Spoken | Self::Hinglish => (0.65, 1.75),
            Self::TableToProse => (0.65, 2.60),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefineOptions {
    #[serde(default)]
    pub mode: RefineMode,
    #[serde(default = "default_en")]
    pub language_code: String,
    #[serde(default = "default_true")]
    pub strict_numbers: bool,
}

fn default_en() -> String {
    "en-IN".to_string()
}

fn default_true() -> bool {
    true
}

impl Default for RefineOptions {
    fn default() -> Self {
        Self {
            mode: RefineMode::CleanOcr,
            language_code: default_en(),
            strict_numbers: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RefinementViolation {
    pub rule_id: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefineResult {
    pub text: String,
    pub used_llm: bool,
    pub model: &'static str,
    pub mode: String,
    pub fallback_reason: Option<String>,
    pub violations: Vec<RefinementViolation>,
    pub original_chars: usize,
    pub refined_chars: usize,
    pub latency_ms: u64,
}

pub(crate) fn fold_indic_digits(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            '\u{0966}'..='\u{096F}' => (b'0' + (c as u32 - 0x0966) as u8) as char,
            '\u{09E6}'..='\u{09EF}' => (b'0' + (c as u32 - 0x09E6) as u8) as char,
            '\u{0A66}'..='\u{0A6F}' => (b'0' + (c as u32 - 0x0A66) as u8) as char,
            '\u{0AE6}'..='\u{0AEF}' => (b'0' + (c as u32 - 0x0AE6) as u8) as char,
            '\u{0B66}'..='\u{0B6F}' => (b'0' + (c as u32 - 0x0B66) as u8) as char,
            '\u{0BE6}'..='\u{0BEF}' => (b'0' + (c as u32 - 0x0BE6) as u8) as char,
            '\u{0C66}'..='\u{0C6F}' => (b'0' + (c as u32 - 0x0C66) as u8) as char,
            '\u{0CE6}'..='\u{0CEF}' => (b'0' + (c as u32 - 0x0CE6) as u8) as char,
            '\u{0D66}'..='\u{0D6F}' => (b'0' + (c as u32 - 0x0D66) as u8) as char,
            _ => c,
        })
        .collect()
}

fn re_ocr_comma_space() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(\d)\s+,\s+(\d{2,3}\b)").unwrap())
}

fn re_number_tokens() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"-?\d+(?:,\d{2,3})*(?:\.\d+)?").unwrap())
}

fn canonicalize_number(raw: &str) -> String {
    let mut s: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',')
        .collect();
    if let Some((whole, frac)) = s.split_once('.') {
        let trimmed_frac = frac.trim_end_matches('0');
        s = if trimmed_frac.is_empty() {
            whole.to_string()
        } else {
            format!("{whole}.{trimmed_frac}")
        };
    }
    s
}

fn re_control_tag() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"(?i)</?(?:happy|sad|angry|fear|confused|lust|whisper|shout|excited|soft|joy|joyful|cheerful|nervous|scared|afraid|furious|mad|whispering|hushed|yell|scream|screaming|shouting|grief|crying|puzzled|b|i|em|strong|p|br|div|span|script|style|break|prosody|emphasis|say-as|audio|phoneme|voice)(?:\s[^>]*)?>|\[/?(?:LAUGH|CRY|SIGH|COUGH|YAWN|SNEEZE|GASP|SHOUT|WHISPER|CHUCKLE|GIGGLE)\]|(?:&lt;|&#0*60;?|&#x0*3c;?)\s*/?\s*(?:happy|sad|angry|fear|confused|lust|whisper|shout|excited|soft|joy|joyful|cheerful|nervous|scared|afraid|furious|mad|whispering|hushed|yell|scream|screaming|shouting|grief|crying|puzzled|laugh|cry|sigh|cough)\s*(?:&gt;|&#0*62;?|&#x0*3e;?|>)|(?:&lbrack;|&lsqb;|&#0*91;?|&#x0*5b;?)\s*/?\s*(?:laugh|cry|sigh|cough|yawn|sneeze|gasp|chuckle|giggle)\s*(?:&rbrack;|&rsqb;|&#0*93;?|&#x0*5d;?|])|(?:\(|&lpar;|&#0*40;?|&#x0*28;?)\s*(?:whispering|hushed|shouting|screaming|crying|laugh|laughs|laughing|giggle|giggles|chuckle|chuckles|sigh|sighs|sighing|cough|coughs|coughing|sob|sobs|weep|weeps|cries|cry)\s*(?:\)|&rpar;|&#0*41;?|&#x0*29;?)",
        )
        .unwrap()
    })
}

fn extract_number_multiset(text: &str) -> HashMap<String, usize> {
    let mut folded = fold_indic_digits(text);
    // Collapse only OCR double-spaced grouping commas ("1 , 25 , 000"), never lists ("100, 200").
    for _ in 0..4 {
        let next = re_ocr_comma_space()
            .replace_all(&folded, "$1,$2")
            .into_owned();
        if next == folded {
            break;
        }
        folded = next;
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    for m in re_number_tokens().find_iter(&folded) {
        let mut raw = m.as_str();
        // Treat hyphens between digits (`14-08-2026`, `10-20`) as separators, not negative signs.
        if let Some(stripped) = raw.strip_prefix('-')
            && folded[..m.start()]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_digit())
        {
            raw = stripped;
        }
        let norm = canonicalize_number(raw);
        *counts.entry(norm).or_insert(0) += 1;
    }
    counts
}

fn extract_control_tag_multiset(text: &str) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for m in re_control_tag().find_iter(text) {
        let key = m.as_str().to_ascii_lowercase();
        *counts.entry(key).or_insert(0) += 1;
    }
    counts
}

fn has_conversational_preamble(candidate: &str) -> bool {
    let trimmed = candidate.trim_start().to_ascii_lowercase();
    const PREFIXES: &[&str] = &[
        "sure,",
        "sure!",
        "sure:",
        "certainly,",
        "certainly!",
        "here is the",
        "here's the",
        "here is your",
        "here's your",
        "below is the",
        "as requested,",
    ];
    PREFIXES.iter().any(|p| trimmed.starts_with(p))
}

/// Build the constrained system prompt for `sarvam-105b-conversations` TTS text refinement.
pub fn build_refine_system_prompt(opts: &RefineOptions) -> String {
    let mode_instruction = match opts.mode {
        RefineMode::CleanOcr => {
            "Repair broken OCR line wraps, hyphenated splits, missing punctuation, and garbled spacing while keeping the exact meaning and phrasing."
        }
        RefineMode::Spoken => {
            "Rewrite into natural, clear spoken sentences ready for text-to-speech. Expand context-dependent abbreviations (like St. -> Saint/Street, Dr. -> Doctor/Drive, no. -> number) accurately."
        }
        RefineMode::Hinglish => {
            "Rewrite into smooth everyday spoken Hinglish (Devanagari Hindi mixed with common English words) while keeping all technical terms, facts, and numbers exact."
        }
        RefineMode::TableToProse => {
            "Convert Markdown tables, lists, and dense fragments into crisp, natural spoken sentences preserving every row value and header meaning."
        }
    };
    format!(
        "You are a strict text-to-speech pre-processor for target BCP-47 language '{}'. \
         {mode_instruction} \
         HARD RULES: \
         1) Return ONLY the refined spoken text with NO preamble, explanations, quotes, or Markdown fences. \
         2) Keep EVERY digit sequence EXACTLY as written in digits (never spell numbers, dates, years, OTPs, or rupee amounts out as words). Example: 'Rs. 1,25,000 on 14/08/2026. Bill no. 14.' -> 'rupees 1,25,000 on 14/08/2026. Bill number 14.' \
         3) Do NOT add any new facts, disclaimers, HTML tags, emotion tags (<happy>, <whisper>, etc.), or bracket cues ([LAUGH], etc.). \
         4) Do NOT drop any sentence or fact.",
        opts.language_code
    )
}

/// Verify an LLM-refined candidate against deterministic zero-hallucination and
/// zero-tag-injection guardrails. Returns an empty Vec if the candidate is safe.
pub fn verify_refinement(
    original: &str,
    candidate: &str,
    opts: &RefineOptions,
) -> Vec<RefinementViolation> {
    let mut violations = Vec::new();
    let orig_trim = original.trim();
    let cand_trim = candidate.trim();

    if cand_trim.is_empty() {
        violations.push(RefinementViolation {
            rule_id: "empty_output".to_string(),
            detail: "LLM returned empty output".to_string(),
        });
        return violations;
    }

    if cand_trim.contains("```") {
        violations.push(RefinementViolation {
            rule_id: "code_fence_leak".to_string(),
            detail: "LLM output contained a Markdown code fence".to_string(),
        });
    }

    if has_conversational_preamble(cand_trim) {
        violations.push(RefinementViolation {
            rule_id: "conversational_preamble".to_string(),
            detail: "LLM output started with conversational preamble".to_string(),
        });
    }

    // Length-ratio bound (skip overly short inputs where single-word expansion is larger)
    let orig_len = orig_trim.chars().count();
    let cand_len = cand_trim.chars().count();
    if orig_len >= 20 {
        let ratio = cand_len as f64 / orig_len as f64;
        let (min_r, max_r) = opts.mode.length_ratio_bounds();
        if ratio < min_r || ratio > max_r {
            violations.push(RefinementViolation {
                rule_id: "length_ratio_out_of_bounds".to_string(),
                detail: format!(
                    "ratio={ratio:.2} outside [{min_r:.2}, {max_r:.2}] ({orig_len} -> {cand_len} chars)"
                ),
            });
        }
    }

    // Tag injection check: candidate cannot introduce control tags absent in original
    let orig_tags = extract_control_tag_multiset(orig_trim);
    let cand_tags = extract_control_tag_multiset(cand_trim);
    for (tag, cand_c) in cand_tags {
        let orig_c = orig_tags.get(&tag).copied().unwrap_or(0);
        if cand_c > orig_c {
            violations.push(RefinementViolation {
                rule_id: "injected_control_tag".to_string(),
                detail: format!("introduced tag '{tag}' ({orig_c} -> {cand_c})"),
            });
        }
    }

    // Numeric / OTP / date / currency preservation
    if opts.strict_numbers {
        let orig_nums = extract_number_multiset(orig_trim);
        let cand_nums = extract_number_multiset(cand_trim);
        let mut missing = Vec::new();
        let mut extra = Vec::new();
        for (num, &oc) in &orig_nums {
            let cc = cand_nums.get(num).copied().unwrap_or(0);
            if cc < oc {
                missing.push(format!("{num} ({oc}->{cc})"));
            }
        }
        for (num, &cc) in &cand_nums {
            let oc = orig_nums.get(num).copied().unwrap_or(0);
            if cc > oc {
                extra.push(format!("{num} ({oc}->{cc})"));
            }
        }
        missing.sort();
        extra.sort();
        if !missing.is_empty() {
            violations.push(RefinementViolation {
                rule_id: "number_missing_or_altered".to_string(),
                detail: format!("missing/altered numeric token(s): {}", missing.join(", ")),
            });
        }
        if !extra.is_empty() {
            violations.push(RefinementViolation {
                rule_id: "number_hallucinated".to_string(),
                detail: format!("unexpected numeric token(s): {}", extra.join(", ")),
            });
        }
    }

    violations
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_clean_ocr_and_comma_normalized_numbers() {
        let orig =
            "The trans-\nformation cost Rs. 1 , 25 , 000.00 on 14/08/2026 near St. Xavier's.";
        let cand = "The transformation cost Rs. 125000 on 14/08/2026 near Saint Xavier's.";
        let v = verify_refinement(orig, cand, &RefineOptions::default());
        assert!(v.is_empty(), "{v:?}");
    }

    #[test]
    fn rejects_altered_otp_or_dropped_amount() {
        let orig = "Dr. Rao paid ₹1,25,000. OTP is 482910.";
        let cand = "Doctor Rao paid ₹1,20,000. OTP is 482911.";
        let v = verify_refinement(orig, cand, &RefineOptions::default());
        let ids: Vec<&str> = v.iter().map(|x| x.rule_id.as_str()).collect();
        assert!(ids.contains(&"number_missing_or_altered"), "{v:?}");
        assert!(ids.contains(&"number_hallucinated"), "{v:?}");
    }

    #[test]
    fn rejects_injected_emotion_tags_and_preamble() {
        let orig = "Exam tip: Water boils at 100 degrees Celsius.";
        let cand = "Sure, here is the refined text: <angry>Exam tip: Water boils at 100 degrees Celsius.</angry>";
        let v = verify_refinement(orig, cand, &RefineOptions::default());
        let ids: Vec<&str> = v.iter().map(|x| x.rule_id.as_str()).collect();
        assert!(ids.contains(&"conversational_preamble"), "{v:?}");
        assert!(ids.contains(&"injected_control_tag"), "{v:?}");
    }

    #[test]
    fn rejects_truncated_output_and_preserves_indic_digits() {
        let orig = "यह अध्याय 2026 की परीक्षा के लिए बहुत महत्वपूर्ण है और इसमें 12 प्रश्न हैं।";
        let truncated = "यह अध्याय 2026 की।";
        let v = verify_refinement(orig, truncated, &RefineOptions::default());
        assert!(
            v.iter().any(|x| x.rule_id == "length_ratio_out_of_bounds"),
            "{v:?}"
        );

        let indic_ok = "यह अध्याय २०२६ की परीक्षा के लिए बहुत महत्वपूर्ण है और इसमें १२ प्रश्न हैं।";
        assert!(verify_refinement(orig, indic_ok, &RefineOptions::default()).is_empty());
    }

    #[test]
    fn allows_hyphenated_date_rewrite_and_blocks_alias_and_paren_tags() {
        let orig = "Submit form on 14-08-2026 for items 10-20.";
        let cand = "Submit form on 14/08/2026 for items 10 to 20.";
        let v = verify_refinement(orig, cand, &RefineOptions::default());
        assert!(
            v.is_empty(),
            "expected hyphenated dates/ranges to pass: {v:?}"
        );

        let alias_bad = "Submit form on 14-08-2026 <furious>now</furious> for items 10-20.";
        assert!(
            verify_refinement(orig, alias_bad, &RefineOptions::default())
                .iter()
                .any(|x| x.rule_id == "injected_control_tag")
        );

        let paren_bad = "Submit form on 14-08-2026 (whispering) for items 10-20.";
        assert!(
            verify_refinement(orig, paren_bad, &RefineOptions::default())
                .iter()
                .any(|x| x.rule_id == "injected_control_tag")
        );
    }
}
