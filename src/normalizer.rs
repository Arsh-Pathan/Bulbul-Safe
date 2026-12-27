//! Deterministic Indic and Indian-English pre-flight text normalizer.
//!
//! Expands Indian numbering (lakhs/crores), INR currency, percentages, strict
//! `DD/MM/YYYY` dates, common abbreviations, OTP/PIN digit groups, emails, and
//! URLs while masking valid Bulbul emotion/sound tags verbatim.

use regex::Regex;
use serde::Serialize;
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NormalizeEvent {
    pub rule_id: String,
    pub count: usize,
    pub sample: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NormalizeResult {
    pub text: String,
    pub events: Vec<NormalizeEvent>,
}

fn re_tag_mask() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"</?(?:happy|sad|angry|fear|confused|lust|whisper|shout)>|\[(?:LAUGH|CRY|SIGH|COUGH)\]",
        )
        .unwrap()
    })
}

fn re_url() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"https?://([A-Za-z0-9.-]+)(?::\d+)?(?:[/?#][^\s)]*)?").unwrap())
}

fn re_email() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\b([A-Za-z0-9._%+-]+)@([A-Za-z0-9.-]+\.[A-Za-z]{2,})\b").unwrap())
}

fn re_otp() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)\b(OTP|PIN|code|IFSC\s*code)\s*(?:is\s*|:|-)?\s*([0-9]{4,8})\b").unwrap()
    })
}

fn re_currency() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)(?:₹|\bRs\.\s*|\bRs\s+|\bINR\s+)([0-9][0-9,]*(?:\.[0-9]+)?)(?:\s*(Cr|crore|crores|L|lakh|lakhs|K)\b)?")
            .unwrap()
    })
}

fn re_date() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\b(\d{1,2})[/-](\d{1,2})[/-](\d{4})\b").unwrap())
}

fn re_percent() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(\d+(?:\.\d+)?)\s*%").unwrap())
}

fn re_abbrev() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"\b(Dr|Mr|Mrs|Ms|Prof)\.\s*|(\bkm/hr\b|\bmg/dl\b|\be\.g\.|\bi\.e\.)").unwrap()
    })
}

fn re_repeated_punct() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"([!?।]){2,}|[!?]{2,}").unwrap())
}

fn push_event(events: &mut Vec<NormalizeEvent>, rule_id: &str, sample: String) {
    if let Some(ev) = events.iter_mut().find(|e| e.rule_id == rule_id) {
        ev.count += 1;
    } else {
        events.push(NormalizeEvent {
            rule_id: rule_id.to_string(),
            count: 1,
            sample,
        });
    }
}

fn below_hundred(n: u64) -> String {
    const ONES: &[&str] = &[
        "",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: &[&str] = &[
        "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    if n < 20 {
        ONES[n as usize].to_string()
    } else {
        let t = TENS[(n / 10) as usize];
        let o = n % 10;
        if o == 0 {
            t.to_string()
        } else {
            format!("{t}-{}", ONES[o as usize])
        }
    }
}

fn below_thousand(n: u64) -> String {
    let h = n / 100;
    let rem = n % 100;
    if h == 0 {
        below_hundred(rem)
    } else if rem == 0 {
        format!("{} hundred", below_hundred(h))
    } else {
        format!("{} hundred {}", below_hundred(h), below_hundred(rem))
    }
}

/// Format an integer using the Indian 2-2-3 numbering system (crore, lakh, thousand).
pub fn number_to_indian_words(n: u64) -> String {
    if n == 0 {
        return "zero".to_string();
    }
    if n > 9_999_999_999 {
        return n.to_string();
    }
    let mut parts = Vec::new();
    let crore = n / 10_000_000;
    let lakh = (n % 10_000_000) / 100_000;
    let thousand = (n % 100_000) / 1_000;
    let rest = n % 1_000;

    if crore > 0 {
        parts.push(format!("{} crore", number_to_indian_words(crore)));
    }
    if lakh > 0 {
        parts.push(format!("{} lakh", below_hundred(lakh)));
    }
    if thousand > 0 {
        parts.push(format!("{} thousand", below_hundred(thousand)));
    }
    if rest > 0 {
        parts.push(below_thousand(rest));
    }
    parts.join(" ")
}

fn ordinal_day(d: u32) -> String {
    let suffix = match (d % 100, d % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{d}{suffix}")
}

fn month_name(m: u32) -> Option<&'static str> {
    const MONTHS: &[&str] = &[
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    MONTHS.get(m.checked_sub(1)? as usize).copied()
}

fn is_valid_date(day: u32, month: u32, year: u32) -> bool {
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    day <= max_day
}

fn is_devanagari(c: char) -> bool {
    matches!(c, '\u{0900}'..='\u{097F}')
}

/// Normalize Indian semiotic classes (currency, dates, OTPs, URLs, abbreviations,
/// and Indic punctuation) while preserving valid Bulbul tags intact.
pub fn normalize_indic_text(input: &str) -> NormalizeResult {
    let mut events = Vec::new();
    let mut masks: Vec<String> = Vec::new();

    // Mask valid Bulbul tags with inert tokens so rules never mutate them.
    let mut text = re_tag_mask()
        .replace_all(input, |caps: &regex::Captures| {
            let idx = masks.len();
            masks.push(caps[0].to_string());
            format!("\u{E000}{idx}\u{E001}")
        })
        .into_owned();

    // Smart quotes and typographic dashes
    let before_quotes = text.clone();
    text = text
        .replace(['\u{2018}', '\u{2019}'], "'")
        .replace(['\u{201C}', '\u{201D}'], "\"");
    if text != before_quotes {
        push_event(
            &mut events,
            "normalize_smart_quotes",
            "smart quotes".to_string(),
        );
    }

    // ASCII pipe used as Devanagari danda `|` next to Devanagari letters
    let chars: Vec<char> = text.chars().collect();
    let mut danda_fixed = false;
    let mut out_chars = String::with_capacity(text.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == '|' {
            let prev_dev = (1..=3)
                .filter_map(|k| i.checked_sub(k))
                .map(|j| chars[j])
                .find(|ch| !ch.is_whitespace())
                .is_some_and(is_devanagari);
            let next_dev = (1..=3)
                .filter_map(|k| chars.get(i + k).copied())
                .find(|ch| !ch.is_whitespace())
                .is_some_and(is_devanagari);
            if prev_dev || next_dev {
                out_chars.push('।');
                danda_fixed = true;
                continue;
            }
        }
        out_chars.push(c);
    }
    if danda_fixed {
        push_event(&mut events, "indic_danda_pipe", "| -> ।".to_string());
        text = out_chars;
    }

    // URLs -> host-only spoken summary (preserve trailing sentence punctuation from full match)
    text = re_url()
        .replace_all(&text, |caps: &regex::Captures| {
            let full = &caps[0];
            let trimmed_full = full.trim_end_matches(['.', ',', ';', ':', '!', '?']);
            let trailing = &full[trimmed_full.len()..];
            let host = caps[1].trim_end_matches('.').replace('.', " dot ");
            push_event(&mut events, "normalize_url", trimmed_full.to_string());
            format!("{host}{trailing}")
        })
        .into_owned();

    // Emails (expand dots in both local part and domain for clear spoken readout)
    text = re_email()
        .replace_all(&text, |caps: &regex::Captures| {
            let spoken = format!(
                "{} at {}",
                caps[1].replace('.', " dot "),
                caps[2].replace('.', " dot ")
            );
            push_event(&mut events, "normalize_email", caps[0].to_string());
            spoken
        })
        .into_owned();

    // Protected identifiers (OTP / PIN / code) -> spaced digits
    text = re_otp()
        .replace_all(&text, |caps: &regex::Captures| {
            let label = &caps[1];
            let digits = caps[2]
                .chars()
                .map(|d| d.to_string())
                .collect::<Vec<_>>()
                .join(" ");
            push_event(&mut events, "normalize_otp_digits", caps[0].to_string());
            format!("{label} {digits}")
        })
        .into_owned();

    // Currency in Indian numbering system
    text = re_currency()
        .replace_all(&text, |caps: &regex::Captures| {
            let raw_num = caps[1].replace(',', "");
            if let Some((_, frac)) = raw_num.split_once('.')
                && frac.len() > 2
            {
                return caps[0].to_string();
            }
            let unit = caps
                .get(2)
                .map(|m| m.as_str().to_lowercase())
                .unwrap_or_default();
            let spoken = if !unit.is_empty() {
                let unit_word = match unit.as_str() {
                    "cr" | "crore" | "crores" => "crore",
                    "l" | "lakh" | "lakhs" => "lakh",
                    "k" => "thousand",
                    _ => unit.as_str(),
                };
                if let Some((whole, frac)) = raw_num.split_once('.') {
                    let frac_words = frac
                        .chars()
                        .map(|d| number_to_indian_words(d.to_digit(10).unwrap_or(0) as u64))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let w = whole
                        .parse::<u64>()
                        .map(number_to_indian_words)
                        .unwrap_or_else(|_| whole.to_string());
                    format!("{w} point {frac_words} {unit_word} rupees")
                } else {
                    let w = raw_num
                        .parse::<u64>()
                        .map(number_to_indian_words)
                        .unwrap_or_else(|_| raw_num.clone());
                    format!("{w} {unit_word} rupees")
                }
            } else if let Some((whole, frac)) = raw_num.split_once('.') {
                let w = whole
                    .parse::<u64>()
                    .map(number_to_indian_words)
                    .unwrap_or_else(|_| whole.to_string());
                let paise_val = if frac.len() == 1 {
                    frac.parse::<u64>().unwrap_or(0) * 10
                } else {
                    frac.parse::<u64>().unwrap_or(0)
                };
                if paise_val > 0 {
                    format!("{w} rupees and {} paise", number_to_indian_words(paise_val))
                } else {
                    format!("{w} rupees")
                }
            } else {
                let w = raw_num
                    .parse::<u64>()
                    .map(number_to_indian_words)
                    .unwrap_or_else(|_| raw_num.clone());
                format!("{w} rupees")
            };
            push_event(&mut events, "normalize_inr_currency", caps[0].to_string());
            spoken
        })
        .into_owned();

    // Strict Indian DD/MM/YYYY or DD-MM-YYYY dates (ASCII digits + real calendar validation)
    text = re_date()
        .replace_all(&text, |caps: &regex::Captures| {
            if !caps[1].is_ascii() || !caps[2].is_ascii() || !caps[3].is_ascii() {
                return caps[0].to_string();
            }
            let day = caps[1].parse::<u32>().unwrap_or(0);
            let month = caps[2].parse::<u32>().unwrap_or(0);
            let year_num = caps[3].parse::<u32>().unwrap_or(0);
            if is_valid_date(day, month, year_num)
                && let Some(mname) = month_name(month)
            {
                push_event(&mut events, "normalize_in_date", caps[0].to_string());
                return format!("{} {mname} {}", ordinal_day(day), &caps[3]);
            }
            caps[0].to_string()
        })
        .into_owned();

    // Percentages
    text = re_percent()
        .replace_all(&text, |caps: &regex::Captures| {
            push_event(&mut events, "normalize_percent", caps[0].to_string());
            format!("{} percent", &caps[1])
        })
        .into_owned();

    // Common word-boundary abbreviations
    text = re_abbrev()
        .replace_all(&text, |caps: &regex::Captures| {
            let out = if let Some(title) = caps.get(1) {
                match title.as_str() {
                    "Dr" => "Doctor ",
                    "Mr" => "Mister ",
                    "Mrs" => "Missus ",
                    "Ms" => "Miss ",
                    "Prof" => "Professor ",
                    _ => return caps[0].to_string(),
                }
            } else if let Some(unit) = caps.get(2) {
                match unit.as_str() {
                    "km/hr" => "kilometers per hour",
                    "mg/dl" => "milligrams per deciliter",
                    "e.g." => "for example",
                    "i.e." => "that is",
                    _ => return caps[0].to_string(),
                }
            } else {
                return caps[0].to_string();
            };
            push_event(
                &mut events,
                "expand_abbreviation",
                caps[0].trim().to_string(),
            );
            out.to_string()
        })
        .into_owned();

    // Collapse repeated exclamation/question/danda runs
    text = re_repeated_punct()
        .replace_all(&text, |caps: &regex::Captures| {
            let first = caps[0].chars().next().unwrap_or('!');
            push_event(&mut events, "collapse_punctuation", caps[0].to_string());
            first.to_string()
        })
        .into_owned();

    // Restore masked Bulbul tags verbatim
    for (idx, tag) in masks.into_iter().enumerate() {
        let token = format!("\u{E000}{idx}\u{E001}");
        text = text.replace(&token, &tag);
    }

    NormalizeResult { text, events }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_indian_lakh_and_crore_numbers() {
        assert_eq!(number_to_indian_words(0), "zero");
        assert_eq!(
            number_to_indian_words(125_000),
            "one lakh twenty-five thousand"
        );
        assert_eq!(
            number_to_indian_words(1_250_000),
            "twelve lakh fifty thousand"
        );
        assert_eq!(
            number_to_indian_words(20_500_001),
            "two crore five lakh one"
        );
    }

    #[test]
    fn normalizes_currency_dates_otps_urls_and_preserves_tags() {
        let input = "<happy> Dr. Sharma paid ₹1,25,000.50 (or ₹2.5 Cr) on 14/08/2026! OTP 482910 at 45 km/hr, 12.5% off. Docs: https://sarvam.ai/docs?v=4, mail hi@sarvam.ai!! [LAUGH]";
        let res = normalize_indic_text(input);
        assert!(res.text.starts_with("<happy>"));
        assert!(res.text.ends_with("[LAUGH]"));
        assert!(res.text.contains("Doctor Sharma"));
        assert!(
            res.text
                .contains("one lakh twenty-five thousand rupees and fifty paise")
        );
        assert!(res.text.contains("two point five crore rupees"));
        assert!(res.text.contains("14th August 2026"));
        assert!(res.text.contains("OTP 4 8 2 9 1 0"));
        assert!(res.text.contains("45 kilometers per hour"));
        assert!(res.text.contains("12.5 percent"));
        assert!(res.text.contains("sarvam dot ai"));
        assert!(res.text.contains("hi at sarvam dot ai"));
        assert!(!res.text.contains("!!"));
        assert!(res.events.len() >= 6);
        let no_unit = normalize_indic_text("Dr. Rao paid ₹1,25,000 on 14/08/2026.");
        assert_eq!(
            no_unit.text,
            "Doctor Rao paid one lakh twenty-five thousand rupees on 14th August 2026."
        );
        let english_rs = "In recent years 2020 and authors 2024 had errors 500 for users 100.";
        assert_eq!(normalize_indic_text(english_rs).text, english_rs);
    }

    #[test]
    fn converts_ascii_pipe_to_devanagari_danda_only_in_indic_context() {
        let res = normalize_indic_text("नमस्ते | कैसे हो? a || b");
        assert!(res.text.contains("नमस्ते । कैसे हो?"));
        assert!(res.text.contains("a || b"));
    }

    #[test]
    fn guards_rs232_invalid_dates_extra_decimals_and_url_periods() {
        let rs = normalize_indic_text("Use RS232 port with ₹100.505 on 31/02/2026.");
        assert!(rs.text.contains("RS232"), "{}", rs.text);
        assert!(rs.text.contains("₹100.505"), "{}", rs.text);
        assert!(rs.text.contains("31/02/2026"), "{}", rs.text);

        let leap = normalize_indic_text("Exam on 29/02/2024.");
        assert!(leap.text.contains("29th February 2024"), "{}", leap.text);

        let url =
            normalize_indic_text("Visit https://sarvam.ai. Now? Or https://sarvam.ai?a=1&b=2");
        assert!(url.text.contains("sarvam dot ai. Now?"), "{}", url.text);
        assert!(!url.text.contains("?a=1"), "{}", url.text);

        let url_q = normalize_indic_text("via https://upi.example.com/tx?id=99. OTP is 482910.");
        assert!(
            url_q
                .text
                .contains("upi dot example dot com. OTP 4 8 2 9 1 0."),
            "{}",
            url_q.text
        );

        let email = normalize_indic_text("Mail first.last@sarvam.ai today.");
        assert!(
            email.text.contains("first dot last at sarvam dot ai"),
            "{}",
            email.text
        );
    }
}
