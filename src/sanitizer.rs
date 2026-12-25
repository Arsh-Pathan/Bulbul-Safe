//! Input sanitizer for Sarvam AI `bulbul:v4-pro` TTS.
//!
//! Prevents verified Pre-GA silent failure modes:
//! - Unknown `[BRACKET]` tags triggering neural gibberish (`[CHUCKLE]` -> `"chocolate"`)
//! - HTML/SSML/unknown `<angle>` tags read aloud (`<b>` -> `"less than B greater than"`)
//! - Illegal closing sound tags (`[/LAUGH]`)
//! - Markdown tables, code fences, HTML entities, and STEM textbook symbols

use regex::Regex;
use serde::Serialize;
use std::sync::OnceLock;

pub const VALID_EMOTION_TAGS: &[&str] = &[
    "happy", "sad", "angry", "fear", "confused", "lust", "whisper", "shout",
];

pub const VALID_SOUND_TAGS: &[&str] = &["LAUGH", "CRY", "SIGH", "COUGH"];

#[derive(Debug, Clone)]
pub struct SanitizeOptions {
    pub map_aliases: bool,
    pub normalize_textbook: bool,
    pub strip_all_tags: bool,
}

impl Default for SanitizeOptions {
    fn default() -> Self {
        Self {
            map_aliases: true,
            normalize_textbook: true,
            strip_all_tags: false,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SanitizedText {
    pub text: String,
    pub repairs: Vec<String>,
    pub char_count: usize,
    /// True if there is at least one non-tag alphanumeric/letter character to speak.
    pub has_speakable_text: bool,
}

fn map_emotion_alias(token: &str) -> Option<&'static str> {
    match token {
        "excited" | "joy" | "joyful" | "cheerful" => Some("happy"),
        "nervous" | "scared" | "afraid" => Some("fear"),
        "furious" | "mad" => Some("angry"),
        "soft" | "whispering" | "hushed" => Some("whisper"),
        "yell" | "scream" | "screaming" | "shouting" => Some("shout"),
        "grief" | "crying" => Some("sad"),
        "puzzled" => Some("confused"),
        _ => None,
    }
}

/// Only unambiguous stage directions are mapped from parenthetical text so ordinary
/// adjectives such as `(soft)`, `(mad)`, `(afraid)`, or `(puzzled)` remain literal prose.
fn map_paren_direction(token: &str) -> Option<(&'static str, bool)> {
    match token {
        "whispering" | "hushed" => Some(("whisper", false)),
        "shouting" | "screaming" => Some(("shout", false)),
        "crying" => Some(("sad", false)),
        "laugh" | "laughs" | "laughing" | "giggle" | "giggles" | "chuckle" | "chuckles" => {
            Some(("LAUGH", true))
        }
        "sob" | "sobs" | "weep" | "weeps" | "cry" | "cries" => Some(("CRY", true)),
        "sigh" | "sighs" | "sighing" => Some(("SIGH", true)),
        "cough" | "coughs" | "coughing" => Some(("COUGH", true)),
        _ => None,
    }
}

fn map_sound_alias(token: &str) -> Option<&'static str> {
    match token {
        "giggle" | "giggles" | "chuckle" | "chuckles" | "laughs" | "laughing" | "laugh" => {
            Some("LAUGH")
        }
        "sob" | "sobs" | "weep" | "weeps" | "cries" | "cry" => Some("CRY"),
        "sighs" | "sighing" | "sigh" => Some("SIGH"),
        "coughs" | "coughing" | "cough" => Some("COUGH"),
        _ => None,
    }
}

fn re_code_fence() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?s)```[a-zA-Z0-9_-]*\r?\n.*?```").unwrap())
}
fn re_html_comment() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?s)<!--.*?-->").unwrap())
}
fn re_doctype() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?is)<!DOCTYPE[^>]*>").unwrap())
}
fn re_numeric_entity() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"&#([0-9]{2,6});").unwrap())
}
fn re_script_style() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?is)<(script|style)[^>]*>.*?</(script|style)>").unwrap())
}
fn re_md_table_sep() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?m)^\s*\|?[\s:-]+\|[\s|:-]*$").unwrap())
}
fn re_md_link() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\[([^\]]+)\]\(https?://[^)]+\)").unwrap())
}
fn re_md_heading() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?m)^#{1,6}\s+").unwrap())
}
fn re_md_bold() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\*\*([^*]+)\*\*|__([^_]+)__|`([^`]+)`").unwrap())
}
fn re_md_bullet() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?m)^\s*[-*•]\s+").unwrap())
}
fn re_paren_dir() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\(([A-Za-z][A-Za-z\s]{1,22})\)").unwrap())
}
fn re_angle_tag() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"<(/?)([A-Za-z][A-Za-z0-9_-]*)([^>]*)>").unwrap())
}
fn re_bracket_tag() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\[(/?)([A-Za-z][A-Za-z\s_-]{0,24})\]").unwrap())
}
fn re_power() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\b([A-Za-z0-9]+)\^([0-9]+)\b").unwrap())
}
fn re_spaces() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[ \t]+").unwrap())
}
fn re_newlines() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\n{3,}").unwrap())
}

/// Remove all valid Bulbul tags to check if any real speakable characters remain.
pub fn strip_bulbul_tags(text: &str) -> String {
    let without_angle = re_angle_tag().replace_all(text, " ");
    let without_bracket = re_bracket_tag().replace_all(&without_angle, " ");
    re_spaces()
        .replace_all(&without_bracket, " ")
        .trim()
        .to_string()
}

/// Sanitize arbitrary input text for safe `bulbul:v4-pro` synthesis.
pub fn sanitize_for_bulbul(input: &str, opts: &SanitizeOptions) -> SanitizedText {
    let mut repairs = Vec::new();
    let mut text = input.to_string();

    // 1. Remove zero-width / BOM Unicode characters
    let stripped_zw: String = text
        .chars()
        .filter(|c| !matches!(*c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}'))
        .collect();
    if stripped_zw != text {
        repairs.push("Removed zero-width Unicode characters".to_string());
        text = stripped_zw;
    }

    // 2. Strip HTML comments, <!DOCTYPE>, and <script>/<style> blocks completely
    let before_blocks = text.clone();
    text = re_html_comment().replace_all(&text, " ").into_owned();
    text = re_doctype().replace_all(&text, " ").into_owned();
    text = re_script_style().replace_all(&text, " ").into_owned();
    if text != before_blocks {
        repairs.push("Removed HTML comments/DOCTYPE/<script>/<style> blocks".to_string());
    }

    // 3. Replace fenced code blocks with a clean spoken placeholder
    let before_code = text.clone();
    text = re_code_fence()
        .replace_all(&text, " (code example omitted for audio) ")
        .into_owned();
    if text != before_code {
        repairs.push("Replaced Markdown code fences with spoken placeholder".to_string());
    }

    // 4. Strip Markdown tables, headings, links, bold/italic, bullets
    let before_md = text.clone();
    text = re_md_table_sep().replace_all(&text, "").into_owned();
    text = text
        .lines()
        .map(|line| {
            if line.matches('|').count() >= 2 {
                line.replace('|', ", ")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    text = re_md_link().replace_all(&text, "$1").into_owned();
    text = re_md_heading().replace_all(&text, "").into_owned();
    text = re_md_bold()
        .replace_all(&text, |caps: &regex::Captures| {
            caps.get(1)
                .or_else(|| caps.get(2))
                .or_else(|| caps.get(3))
                .map(|m| m.as_str())
                .unwrap_or("")
                .to_string()
        })
        .into_owned();
    text = re_md_bullet().replace_all(&text, "").into_owned();
    if text != before_md {
        repairs.push("Stripped Markdown formatting".to_string());
    }

    // 5. Convert unambiguous parenthetical stage directions, e.g. (whispering), (laughs)
    if !opts.strip_all_tags && opts.map_aliases {
        text = re_paren_dir()
            .replace_all(&text, |caps: &regex::Captures| {
                let full = &caps[0];
                let key = caps[1].trim().to_lowercase();
                if let Some((mapped, is_sound)) = map_paren_direction(&key) {
                    if is_sound {
                        repairs.push(format!("Mapped {full} -> [{mapped}]"));
                        return format!("[{mapped}]");
                    }
                    repairs.push(format!("Mapped {full} -> <{mapped}>"));
                    return format!("<{mapped}>");
                }
                full.to_string()
            })
            .into_owned();
    }

    // 6. Filter <angle> tags (allow 8 valid emotions, strip HTML/SSML/unknown tags)
    text = re_angle_tag()
        .replace_all(&text, |caps: &regex::Captures| {
            let full = &caps[0];
            let slash = &caps[1];
            let name = caps[2].to_lowercase();
            let attrs = caps[3].trim();
            let is_close = slash == "/";

            if opts.strip_all_tags {
                repairs.push(format!("Stripped tag {full}"));
                return " ".to_string();
            }
            if attrs.is_empty() && VALID_EMOTION_TAGS.contains(&name.as_str()) {
                return if is_close {
                    format!("</{name}>")
                } else {
                    format!("<{name}>")
                };
            }
            if attrs.is_empty() && opts.map_aliases {
                if let Some(emo) = map_emotion_alias(&name) {
                    let mapped = if is_close {
                        format!("</{emo}>")
                    } else {
                        format!("<{emo}>")
                    };
                    repairs.push(format!("Mapped {full} -> {mapped}"));
                    return mapped;
                }
                if !is_close && let Some(snd) = map_sound_alias(&name) {
                    repairs.push(format!("Mapped {full} -> [{snd}]"));
                    return format!("[{snd}]");
                }
            }
            repairs.push(format!(
                "Removed unsupported HTML/SSML/tag {full} (prevents literal read-out)"
            ));
            " ".to_string()
        })
        .into_owned();

    // 7. Filter [BRACKET] sound tags (prevent verified neural gibberish)
    text = re_bracket_tag()
        .replace_all(&text, |caps: &regex::Captures| {
            let full = &caps[0];
            let slash = &caps[1];
            let upper = caps[2].trim().to_uppercase();
            let lower = caps[2].trim().to_lowercase();

            if opts.strip_all_tags {
                repairs.push(format!("Stripped sound tag {full}"));
                return " ".to_string();
            }
            if slash == "/" {
                repairs.push(format!(
                    "Removed illegal closing sound tag {full} (sound tags must never close)"
                ));
                return " ".to_string();
            }
            if VALID_SOUND_TAGS.contains(&upper.as_str()) {
                return format!("[{upper}]");
            }
            if opts.map_aliases
                && let Some(snd) = map_sound_alias(&lower)
            {
                repairs.push(format!("Mapped {full} -> [{snd}]"));
                return format!("[{snd}]");
            }
            repairs.push(format!(
                "Removed unsupported bracket tag {full} (prevents neural gibberish)"
            ));
            " ".to_string()
        })
        .into_owned();

    // 8. Decode math-symbol HTML entities before STEM normalization
    let before_math_ent = text.clone();
    text = text
        .replace("&deg;", "°")
        .replace("&le;", "≤")
        .replace("&ge;", "≥");
    if text != before_math_ent {
        repairs.push("Decoded HTML math entities (&deg;/&le;/&ge;)".to_string());
    }

    // 9. Normalize textbook math/science notation for natural accessible speech
    if opts.normalize_textbook {
        let before_sym = text.clone();
        for (sym, spoken) in [
            ("≤", " less than or equal to "),
            ("≥", " greater than or equal to "),
            ("≠", " not equal to "),
            ("≈", " approximately equal to "),
            ("±", " plus or minus "),
            ("×", " times "),
            ("÷", " divided by "),
            ("→", " gives "),
            ("⇒", " implies "),
            ("²", " squared"),
            ("³", " cubed"),
            ("√", " square root of "),
            ("∞", " infinity "),
            ("°C", " degrees Celsius"),
            ("°F", " degrees Fahrenheit"),
        ] {
            if text.contains(sym) {
                text = text.replace(sym, spoken);
            }
        }
        text = re_power()
            .replace_all(&text, |caps: &regex::Captures| {
                let base = &caps[1];
                match &caps[2] {
                    "2" => format!("{base} squared"),
                    "3" => format!("{base} cubed"),
                    exp => format!("{base} to the power {exp}"),
                }
            })
            .into_owned();
        if text != before_sym {
            repairs.push("Normalized textbook math/science symbols for speech".to_string());
        }
    }

    // 10. Decode remaining HTML entities cleanly (after tag stripping so &lt;/&gt; are safe)
    let before_ent = text.clone();
    text = text
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", " and ")
        .replace("&nbsp;", " ")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&mdash;", " — ")
        .replace("&ndash;", " - ")
        .replace("&hellip;", "...");
    text = re_numeric_entity()
        .replace_all(&text, |caps: &regex::Captures| {
            caps[1]
                .parse::<u32>()
                .ok()
                .and_then(char::from_u32)
                .map(|c| c.to_string())
                .unwrap_or_else(|| caps[0].to_string())
        })
        .into_owned();
    if text != before_ent {
        repairs.push("Decoded HTML entities for natural speech".to_string());
    }

    // 11. Collapse whitespace while preserving paragraph structure
    text = text.replace("\r\n", "\n");
    text = re_spaces().replace_all(&text, " ").into_owned();
    text = text.lines().map(str::trim).collect::<Vec<_>>().join("\n");
    text = re_newlines().replace_all(&text, "\n\n").into_owned();
    text = text.trim().to_string();

    let char_count = text.chars().count();
    let speakable = strip_bulbul_tags(&text);
    let has_speakable_text = speakable.chars().any(|c| c.is_alphanumeric());

    SanitizedText {
        text,
        repairs,
        char_count,
        has_speakable_text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_html_ssml_and_gibberish_brackets() {
        let input = "<b>Hello</b> <break time='1s'/> [YAWN] [SNEEZE] (whispering) Secret [GIGGLE]!";
        let out = sanitize_for_bulbul(input, &SanitizeOptions::default());
        assert_eq!(out.text, "Hello <whisper> Secret [LAUGH]!");
        assert!(out.has_speakable_text);
        assert!(out.repairs.len() >= 4);
    }

    #[test]
    fn rejects_closing_sound_tags_and_maps_excited() {
        let input = "<excited>Great news! [LAUGH][/LAUGH]</excited>";
        let out = sanitize_for_bulbul(input, &SanitizeOptions::default());
        assert!(!out.text.contains("[/LAUGH]"));
        assert!(out.text.contains("<happy>"));
        assert!(out.has_speakable_text);
    }

    #[test]
    fn normalizes_stem_symbols_for_textbooks() {
        let input = "## Chapter 1\nIf **x^2 + y² ≥ 10** at -5°C → check √16.";
        let out = sanitize_for_bulbul(input, &SanitizeOptions::default());
        assert!(out.text.contains("x squared"));
        assert!(out.text.contains("y squared"));
        assert!(out.text.contains("greater than or equal to"));
        assert!(out.text.contains("degrees Celsius"));
        assert!(out.text.contains("square root of 16"));
    }

    #[test]
    fn handles_html_scripts_code_fences_and_tag_only_input() {
        let html = "<style>body{color:red}</style><script>alert(1)</script><p>Read &amp; learn&mdash;now.</p>\n```rust\nfn main(){}\n```\n| Col A | Col B |\n| --- | --- |\n| 1 | 2 |";
        let out = sanitize_for_bulbul(html, &SanitizeOptions::default());
        assert!(!out.text.contains("color:red"));
        assert!(!out.text.contains("alert(1)"));
        assert!(out.text.contains("Read and learn"));
        assert!(out.text.contains("code example omitted for audio"));
        assert!(!out.text.contains("|"));

        let tag_only =
            sanitize_for_bulbul("<happy>   </happy> [LAUGH]", &SanitizeOptions::default());
        assert!(!tag_only.has_speakable_text);
    }

    #[test]
    fn strips_html_comments_doctype_entities_and_preserves_prose_adjectives() {
        let input = "<!DOCTYPE html><!-- hidden comment -->Water boils at 100&deg;C &amp; x &ge; 5 &le; 10, note &lt;ok&gt; &#169; (soft) cloth | single pipe.";
        let out = sanitize_for_bulbul(input, &SanitizeOptions::default());
        assert!(!out.text.contains("DOCTYPE"));
        assert!(!out.text.contains("hidden comment"));
        assert!(out.text.contains("100 degrees Celsius"));
        assert!(out.text.contains("greater than or equal to 5"));
        assert!(out.text.contains("less than or equal to 10"));
        assert!(out.text.contains("<ok>"));
        assert!(out.text.contains("©"));
        assert!(out.text.contains("(soft) cloth"));
        assert!(!out.text.contains("<whisper>"));
        assert!(out.text.contains(" | single pipe."));
    }
}
