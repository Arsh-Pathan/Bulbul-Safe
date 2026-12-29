//! Input sanitizer for Sarvam AI `bulbul:v4-pro` TTS.
//!
//! Guards against live-probed pre-GA issues:
//! - HTML/SSML tags read aloud verbatim (e.g. `<b>` -> `"less than B greater than"`)
//! - Unrecognized `[BRACKET]` vocal directives spoken literally with `warnings: []`
//! - Illegal closing sound tags (`[/LAUGH]`)
//! - Markdown formatting, code fences, tables, HTML entities, and STEM notation
//!
//! Preserves prose math comparisons (`if x<y and y>z`), generics (`vector<int>`),
//! logical OR (`a || b`), and editorial brackets (`[sic]`, `[Note]`, `[1]`).

use crate::normalizer::normalize_indic_text_for_lang;
use regex::Regex;
use serde::Serialize;
use std::sync::OnceLock;

pub const VALID_EMOTION_TAGS: &[&str] = &[
    "happy", "sad", "angry", "fear", "confused", "lust", "whisper", "shout",
];

pub const VALID_SOUND_TAGS: &[&str] = &["LAUGH", "CRY", "SIGH", "COUGH"];

const HTML_SSML_TAGS: &[&str] = &[
    "b",
    "i",
    "u",
    "s",
    "em",
    "strong",
    "small",
    "sub",
    "sup",
    "p",
    "br",
    "hr",
    "div",
    "span",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "a",
    "img",
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "th",
    "td",
    "code",
    "pre",
    "blockquote",
    "section",
    "article",
    "header",
    "footer",
    "nav",
    "main",
    "aside",
    "figure",
    "figcaption",
    "script",
    "style",
    "meta",
    "link",
    "head",
    "body",
    "html",
    "title",
    "label",
    "input",
    "button",
    "select",
    "option",
    "textarea",
    "form",
    "mark",
    "kbd",
    "samp",
    "var",
    "abbr",
    "cite",
    "q",
    "del",
    "ins",
    // SSML tags unsupported by Bulbul
    "speak",
    "break",
    "prosody",
    "emphasis",
    "say-as",
    "audio",
    "phoneme",
    "voice",
    "mstts",
    "lexicon",
    "lookup",
    "amazon",
];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SanitizeEvent {
    pub rule_id: String,
    pub count: usize,
    pub sample: String,
}

#[derive(Debug, Clone)]
pub struct SanitizeOptions {
    pub enabled: bool,
    pub map_aliases: bool,
    pub normalize_textbook: bool,
    pub normalize_indic: bool,
    pub strip_all_tags: bool,
    /// Optional BCP-47 language code for language-aware normalization (`hi-IN`, `ta-IN`, `en-IN`, etc.).
    pub language_code: Option<String>,
}

impl Default for SanitizeOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            map_aliases: true,
            normalize_textbook: true,
            normalize_indic: true,
            strip_all_tags: false,
            language_code: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SanitizedText {
    pub text: String,
    pub events: Vec<SanitizeEvent>,
    pub repairs: Vec<String>,
    pub char_count: usize,
    /// True if there is at least one non-tag alphanumeric/letter character to speak.
    pub has_speakable_text: bool,
}

fn push_event_count(
    events: &mut Vec<SanitizeEvent>,
    rule_id: &str,
    sample: impl Into<String>,
    count: usize,
) {
    let s = sample.into();
    if let Some(ev) = events.iter_mut().find(|e| e.rule_id == rule_id) {
        ev.count += count;
    } else {
        events.push(SanitizeEvent {
            rule_id: rule_id.to_string(),
            count,
            sample: s,
        });
    }
}

fn push_event(events: &mut Vec<SanitizeEvent>, rule_id: &str, sample: impl Into<String>) {
    push_event_count(events, rule_id, sample, 1);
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

fn is_prose_bracket(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    let lower = trimmed.to_lowercase();
    matches!(
        lower.as_str(),
        "sic"
            | "note"
            | "ref"
            | "refs"
            | "citation needed"
            | "ed"
            | "eds"
            | "sic."
            | "a"
            | "b"
            | "c"
            | "d"
    )
}

fn is_likely_vocal_bracket(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    // Use an explicit vocal/stage-direction allowlist so real acronyms like
    // [NCERT], [CBSE], [UPI], [NEET], [JEE], [API], [PDF], and [TODO] survive.
    let lower = trimmed.to_lowercase();
    map_sound_alias(&lower).is_some()
        || map_emotion_alias(&lower).is_some()
        || matches!(
            lower.as_str(),
            "yawn"
                | "yawns"
                | "yawning"
                | "sneeze"
                | "sneezes"
                | "sneezing"
                | "cough"
                | "applause"
                | "clapping"
                | "music"
                | "pause"
                | "silence"
                | "beat"
                | "gasp"
                | "gasps"
                | "snort"
                | "chuckle"
                | "giggle"
                | "groan"
                | "grunt"
                | "cheering"
                | "laughter"
                | "whisper"
                | "whispering"
                | "shout"
                | "shouting"
                | "inhale"
                | "exhale"
                | "clear throat"
                | "clears throat"
                | "snicker"
                | "hmm"
                | "sfx"
                | "bgm"
        )
}

fn re_code_fence() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?s)```[a-zA-Z0-9_-]*\r?\n.*?```|```[^`\n]+```").unwrap())
}
fn re_html_comment() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?s)<!--.*?-->").unwrap())
}
fn re_doctype() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?is)<!DOCTYPE[^>]*>").unwrap())
}
fn re_numeric_dec_entity() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"&#([0-9]{2,6});").unwrap())
}
fn re_numeric_hex_entity() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)&#x([0-9a-f]{2,6});").unwrap())
}
fn re_script_style() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?is)<(script|style)(?:\s[^>]*)?>.*?(?:</(?:script|style)>|$)").unwrap()
    })
}
fn re_md_table_sep() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?m)^[ \t]*(?:\|[ \t:-]+\|[ \t:|-]*|[:-][ \t:-]*\|[ \t:|-]*)$").unwrap()
    })
}
fn re_md_image() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"!\[([^\]]*)\]\([^)]+\)").unwrap())
}
fn re_md_link() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\[([^\]]+)\]\([^)]+\)").unwrap())
}
fn re_md_heading() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?m)^#{1,6}\s+").unwrap())
}
fn re_md_blockquote() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?m)^>\s+").unwrap())
}
fn re_md_bold() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\*\*([^*]+)\*\*|~~([^~]+)~~|`([^`]+)`").unwrap())
}
fn re_md_dunder_bold() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(^|[^\w_])__([^_\n]*\s[^_\n]*|[^_\n]{2,})__([^\w_]|$)").unwrap())
}
fn re_md_italic() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(^|[^\w*])\*([^\s*](?:[^*\n]*[^\s*])?)\*([^\w*]|$)").unwrap())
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
    R.get_or_init(|| Regex::new(r"<(/?)([A-Za-z][A-Za-z0-9_:-]*)([^>]*)>").unwrap())
}
fn re_valid_bulbul_angle() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"</?(?:happy|sad|angry|fear|confused|lust|whisper|shout)>").unwrap()
    })
}
fn re_valid_bulbul_bracket() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\[(?:LAUGH|CRY|SIGH|COUGH)\]").unwrap())
}
fn re_bracket_tag() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\[(/?)([A-Za-z0-9][A-Za-z0-9\s_-]{0,24})\]").unwrap())
}
fn re_power() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"([A-Za-z0-9]+)\^(-?[A-Za-z0-9]+)").unwrap())
}
fn re_escaped_emotion_tag() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"(?i)(?:&lt;|&#0*60;?|&#x0*3c;?)\s*/?\s*([a-z*_~`][a-z0-9*_~`-]{0,40})\s*(?:&gt;|&#0*62;?|&#x0*3e;?|>)|<\s*/?\s*([a-z*_~`][a-z0-9*_~`-]{0,40})\s*(?:&gt;|&#0*62;?|&#x0*3e;?)",
        )
        .unwrap()
    })
}
fn re_escaped_sound_tag() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"(?i)(?:&lbrack;|&lsqb;|&#0*91;?|&#x0*5b;?)\s*/?\s*([a-z*_~`][a-z0-9*_~`-]{0,40})\s*(?:&rbrack;|&rsqb;|&#0*93;?|&#x0*5d;?|])|\[\s*/?\s*([a-z*_~`][a-z0-9*_~`-]{0,40})\s*(?:&rbrack;|&rsqb;|&#0*93;?|&#x0*5d;?)",
        )
        .unwrap()
    })
}
fn re_escaped_paren_dir() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"(?i)(?:&lpar;|&#0*40;?|&#x0*28;?)\s*([a-z*_~`][a-z0-9*_~`\s]{1,38})\s*(?:&rpar;|&#0*41;?|&#x0*29;?|\))|\(\s*([a-z*_~`][a-z0-9*_~`\s]{1,38})\s*(?:&rpar;|&#0*41;?|&#x0*29;?)",
        )
        .unwrap()
    })
}
fn re_obf_angle_tag() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)</?\s*([a-z*_~`][a-z0-9*_~`-]{0,40})\s*>").unwrap())
}
fn re_obf_bracket_tag() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\[/?\s*([a-z*_~`][a-z0-9*_~`-]{0,40})\s*\]").unwrap())
}
fn re_obf_paren_dir() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\(\s*([a-z*_~`][a-z0-9*_~`\s]{1,38})\s*\)").unwrap())
}
fn strip_md_chars(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(*c, '*' | '_' | '~' | '`'))
        .collect()
}

fn attrs_look_like_html(attrs: &str) -> bool {
    const BOOL_ATTRS: &[&str] = &[
        "disabled",
        "hidden",
        "controls",
        "async",
        "defer",
        "readonly",
        "required",
        "checked",
        "selected",
        "multiple",
        "open",
        "autoplay",
        "loop",
        "muted",
        "playsinline",
        "novalidate",
        "autofocus",
        "crossorigin",
        "nomodule",
        "reversed",
        "ismap",
        "itemscope",
        "scoped",
        "seamless",
        "inert",
        "contenteditable",
        "draggable",
        "popover",
        "spellcheck",
        "translate",
        "allowfullscreen",
        "default",
        "formnovalidate",
        "truespeed",
        "/",
    ];
    let trimmed = attrs.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return true;
    }
    let mut i = 0usize;
    let bytes = trimmed.as_bytes();
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        if i == start {
            if bytes[i] == b'/' {
                i += 1;
                continue;
            }
            return false;
        }
        let name = &trimmed[start..i];
        let valid_name = name.bytes().enumerate().all(|(idx, b)| {
            b.is_ascii_alphabetic()
                || b == b'_'
                || b == b':'
                || (idx > 0 && (b.is_ascii_digit() || b == b'-' || b == b'.'))
        });
        if !valid_name {
            return false;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                return false;
            }
            if bytes[i] == b'"' || bytes[i] == b'\'' {
                let q = bytes[i];
                i += 1;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                if i >= bytes.len() {
                    return false;
                }
                i += 1;
            } else {
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
            }
        } else {
            let lower = name.to_ascii_lowercase();
            if !lower.starts_with("data-")
                && !lower.starts_with("aria-")
                && !BOOL_ATTRS.contains(&lower.as_str())
            {
                return false;
            }
        }
    }
    true
}
fn re_spaces() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[ \t]+").unwrap())
}
fn re_space_before_punct() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r" +([.,;:!?।])").unwrap())
}
fn re_newlines() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\n{3,}").unwrap())
}

fn re_url_amp() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#"https?://[^\s<>"')]+"#).unwrap())
}

fn re_named_entity() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"&([A-Za-z]{2,8});").unwrap())
}

fn decode_entities(input: &str, language_code: Option<&str>) -> (String, bool) {
    let lc = language_code.unwrap_or("en-IN").trim().to_ascii_lowercase();
    let amp_word = if lc.is_empty() || lc.starts_with("en") {
        " and "
    } else if lc.starts_with("hi") {
        " और "
    } else {
        " & "
    };
    // Keep query-string `&amp;` intact as `&` inside URLs before converting prose `&amp;`.
    let mut text = re_url_amp()
        .replace_all(input, |caps: &regex::Captures| {
            caps[0].replace("&amp;", "&").replace("&AMP;", "&")
        })
        .into_owned();
    text = text.replace("&#39;", "'");
    text = re_named_entity()
        .replace_all(&text, |caps: &regex::Captures| {
            match caps[1].to_ascii_lowercase().as_str() {
                "deg" => "°",
                "le" => "≤",
                "ge" => "≥",
                "ne" => "≠",
                "times" => "×",
                "divide" => "÷",
                "plusmn" => "±",
                "sup2" => "²",
                "sup3" => "³",
                "radic" => "√",
                "infin" => "∞",
                "copy" => "©",
                "nbsp" => " ",
                "quot" => "\"",
                "apos" => "'",
                "rsquo" | "lsquo" => "'",
                "rdquo" | "ldquo" => "\"",
                "mdash" => " — ",
                "ndash" => " - ",
                "hellip" => "...",
                "lbrack" | "lsqb" => "[",
                "rbrack" | "rsqb" => "]",
                "lpar" => "(",
                "rpar" => ")",
                "lt" => "<",
                "gt" => ">",
                "amp" => amp_word,
                _ => return caps[0].to_string(),
            }
            .to_string()
        })
        .into_owned();
    text = re_numeric_hex_entity()
        .replace_all(&text, |caps: &regex::Captures| {
            u32::from_str_radix(&caps[1], 16)
                .ok()
                .and_then(char::from_u32)
                .map(|c| {
                    let code = c as u32;
                    if (code < 0x20 && !matches!(code, 0x09 | 0x0A | 0x0D)) || code == 0x7F {
                        " ".to_string()
                    } else {
                        c.to_string()
                    }
                })
                .unwrap_or_else(|| caps[0].to_string())
        })
        .into_owned();
    text = re_numeric_dec_entity()
        .replace_all(&text, |caps: &regex::Captures| {
            caps[1]
                .parse::<u32>()
                .ok()
                .and_then(char::from_u32)
                .map(|c| {
                    let code = c as u32;
                    if (code < 0x20 && !matches!(code, 0x09 | 0x0A | 0x0D)) || code == 0x7F {
                        " ".to_string()
                    } else {
                        c.to_string()
                    }
                })
                .unwrap_or_else(|| caps[0].to_string())
        })
        .into_owned();
    let changed = text != input;
    (text, changed)
}

/// Remove only valid Bulbul emotion and sound tags to measure speakable text length.
pub fn strip_bulbul_tags(text: &str) -> String {
    let without_angle = re_valid_bulbul_angle().replace_all(text, " ");
    let without_bracket = re_valid_bulbul_bracket().replace_all(&without_angle, " ");
    re_spaces()
        .replace_all(&without_bracket, " ")
        .trim()
        .to_string()
}

/// Sanitize arbitrary input text for safe `bulbul:v4-pro` / `bulbul:v4-flash` synthesis.
pub fn sanitize_for_bulbul(input: &str, opts: &SanitizeOptions) -> SanitizedText {
    if !opts.enabled {
        let char_count = input.chars().count();
        let speakable = strip_bulbul_tags(input);
        return SanitizedText {
            text: input.to_string(),
            events: Vec::new(),
            repairs: Vec::new(),
            char_count,
            has_speakable_text: speakable.chars().any(|c| c.is_alphanumeric()),
        };
    }
    let mut events = Vec::new();
    let mut text = input.replace("\r\n", "\n").replace('\r', "\n");

    // 1. Remove zero-width space / BOM Unicode characters (preserve Indic ZWNJ/ZWJ).
    let stripped_zw: String = text
        .chars()
        .filter(|c| !matches!(*c, '\u{200B}' | '\u{FEFF}'))
        .collect();
    if stripped_zw != text {
        push_event(&mut events, "strip_zero_width", "zero-width Unicode");
        text = stripped_zw;
    }

    // 2. Decode entities BEFORE stripping HTML/SSML tags so `&lt;b&gt;` cannot
    //    resurface as a live `<b>` tag. Also neutralize escaped Bulbul emotion tags
    //    (`&lt;angry&gt;`) so untrusted text cannot inject prosody directives.
    let before_esc_emo = text.clone();
    text = re_escaped_emotion_tag()
        .replace_all(&text, |caps: &regex::Captures| {
            let raw_name = caps.get(1).or_else(|| caps.get(2)).unwrap().as_str();
            let name = strip_md_chars(raw_name).to_lowercase();
            if VALID_EMOTION_TAGS.contains(&name.as_str())
                || map_emotion_alias(&name).is_some()
                || map_sound_alias(&name).is_some()
            {
                " ".to_string()
            } else {
                caps[0].to_string()
            }
        })
        .into_owned();
    if text != before_esc_emo {
        push_event(&mut events, "strip_escaped_emotion_tag", "&lt;emotion&gt;");
    }
    let before_esc_snd = text.clone();
    text = re_escaped_sound_tag()
        .replace_all(&text, |caps: &regex::Captures| {
            let raw_name = caps.get(1).or_else(|| caps.get(2)).unwrap().as_str();
            let cleaned = strip_md_chars(raw_name);
            let name = cleaned.to_lowercase();
            let upper = cleaned.to_uppercase();
            if VALID_SOUND_TAGS.contains(&upper.as_str())
                || map_sound_alias(&name).is_some()
                || is_likely_vocal_bracket(&upper)
            {
                " ".to_string()
            } else {
                caps[0].to_string()
            }
        })
        .into_owned();
    if text != before_esc_snd {
        push_event(&mut events, "strip_escaped_sound_tag", "&#91;SOUND&#93;");
    }
    let before_esc_paren = text.clone();
    text = re_escaped_paren_dir()
        .replace_all(&text, |caps: &regex::Captures| {
            let raw = caps.get(1).or_else(|| caps.get(2)).unwrap().as_str();
            let key = strip_md_chars(raw).trim().to_lowercase();
            if map_paren_direction(&key).is_some() {
                " ".to_string()
            } else {
                caps[0].to_string()
            }
        })
        .into_owned();
    if text != before_esc_paren {
        push_event(
            &mut events,
            "strip_escaped_paren_direction",
            "&#40;direction&#41;",
        );
    }
    let (decoded, ent_changed) = decode_entities(&text, opts.language_code.as_deref());
    if ent_changed {
        push_event(&mut events, "decode_html_entities", "HTML entities");
        text = decoded;
    }

    // 3. Strip HTML comments, <!DOCTYPE>, and <script>/<style> blocks completely
    let before_blocks = text.clone();
    text = re_html_comment().replace_all(&text, " ").into_owned();
    text = re_doctype().replace_all(&text, " ").into_owned();
    text = re_script_style().replace_all(&text, " ").into_owned();
    if text != before_blocks {
        push_event(
            &mut events,
            "strip_html_blocks",
            "comment/DOCTYPE/script/style",
        );
    }

    // 4. Replace fenced code blocks (multi-line and single-line)
    let before_code = text.clone();
    let code_placeholder = {
        let lc = opts
            .language_code
            .as_deref()
            .unwrap_or("en-IN")
            .trim()
            .to_ascii_lowercase();
        if lc.is_empty() || lc.starts_with("en") {
            " code block omitted. "
        } else {
            " "
        }
    };
    text = re_code_fence()
        .replace_all(&text, code_placeholder)
        .into_owned();
    if text != before_code {
        push_event(&mut events, "replace_code_fence", "code fence");
    }

    // 4b. Neutralize Markdown-obfuscated Bulbul directives (`<an**gry**>`, `[LA**UGH**]`, `(whisper**ing**)`)
    //     BEFORE stripping Markdown syntax so emphasis markers cannot reconstitute live tags.
    let before_obf = text.clone();
    text = re_obf_angle_tag()
        .replace_all(&text, |caps: &regex::Captures| {
            let raw = &caps[1];
            if !raw.chars().any(|c| matches!(c, '*' | '_' | '~' | '`')) {
                return caps[0].to_string();
            }
            let name = strip_md_chars(raw).to_lowercase();
            if VALID_EMOTION_TAGS.contains(&name.as_str())
                || map_emotion_alias(&name).is_some()
                || map_sound_alias(&name).is_some()
            {
                " ".to_string()
            } else {
                caps[0].to_string()
            }
        })
        .into_owned();
    text = re_obf_bracket_tag()
        .replace_all(&text, |caps: &regex::Captures| {
            let raw = &caps[1];
            if !raw.chars().any(|c| matches!(c, '*' | '_' | '~' | '`')) {
                return caps[0].to_string();
            }
            let cleaned = strip_md_chars(raw);
            let upper = cleaned.to_uppercase();
            let lower = cleaned.to_lowercase();
            if VALID_SOUND_TAGS.contains(&upper.as_str())
                || map_sound_alias(&lower).is_some()
                || is_likely_vocal_bracket(&upper)
            {
                " ".to_string()
            } else {
                caps[0].to_string()
            }
        })
        .into_owned();
    text = re_obf_paren_dir()
        .replace_all(&text, |caps: &regex::Captures| {
            let raw = &caps[1];
            if !raw.chars().any(|c| matches!(c, '*' | '_' | '~' | '`')) {
                return caps[0].to_string();
            }
            let key = strip_md_chars(raw).trim().to_lowercase();
            if map_paren_direction(&key).is_some() {
                " ".to_string()
            } else {
                caps[0].to_string()
            }
        })
        .into_owned();
    if text != before_obf {
        push_event(
            &mut events,
            "strip_obfuscated_tag",
            "Markdown-obfuscated tag",
        );
    }

    // 5. Strip Markdown tables (without touching `a || b`), images, links, headings, emphasis
    let before_md = text.clone();
    text = re_md_table_sep().replace_all(&text, "").into_owned();
    text = text
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            let looks_like_table = !trimmed.contains("||")
                && trimmed.matches('|').count() >= 2
                && (trimmed.starts_with('|') || trimmed.ends_with('|'));
            if looks_like_table {
                trimmed
                    .trim_matches('|')
                    .split('|')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    text = re_md_image().replace_all(&text, "$1").into_owned();
    text = re_md_link().replace_all(&text, "$1").into_owned();
    text = re_md_heading().replace_all(&text, "").into_owned();
    text = re_md_blockquote().replace_all(&text, "").into_owned();
    text = re_md_bold()
        .replace_all(&text, |caps: &regex::Captures| {
            if let Some(code) = caps.get(3) {
                // Neutralize Bulbul emotion, sound, or paren-direction tags inside inline code
                // so stripping backticks cannot promote documentation examples into live directives.
                let mut inner = re_angle_tag()
                    .replace_all(code.as_str(), |tc: &regex::Captures| {
                        let name = tc[2].to_lowercase();
                        if VALID_EMOTION_TAGS.contains(&name.as_str())
                            || map_emotion_alias(&name).is_some()
                            || map_sound_alias(&name).is_some()
                        {
                            " ".to_string()
                        } else {
                            tc[0].to_string()
                        }
                    })
                    .into_owned();
                inner = re_bracket_tag()
                    .replace_all(&inner, |bc: &regex::Captures| {
                        let raw = bc[2].trim();
                        let upper = raw.to_uppercase();
                        let lower = raw.to_lowercase();
                        if VALID_SOUND_TAGS.contains(&upper.as_str())
                            || map_sound_alias(&lower).is_some()
                            || is_likely_vocal_bracket(raw)
                        {
                            " ".to_string()
                        } else {
                            bc[0].to_string()
                        }
                    })
                    .into_owned();
                inner = re_paren_dir()
                    .replace_all(&inner, |pc: &regex::Captures| {
                        let key = pc[1].trim().to_lowercase();
                        if map_paren_direction(&key).is_some() {
                            " ".to_string()
                        } else {
                            pc[0].to_string()
                        }
                    })
                    .into_owned();
                return inner;
            }
            caps.get(1)
                .or_else(|| caps.get(2))
                .map(|m| m.as_str())
                .unwrap_or("")
                .to_string()
        })
        .into_owned();
    text = re_md_dunder_bold()
        .replace_all(&text, |caps: &regex::Captures| {
            let inner = &caps[2];
            // Preserve Python-style dunder identifiers (`__init__`, `__main__`, etc.).
            if !inner.contains(' ')
                && inner
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            {
                return caps[0].to_string();
            }
            format!("{}{inner}{}", &caps[1], &caps[3])
        })
        .into_owned();
    text = re_md_italic().replace_all(&text, "$1$2$3").into_owned();
    text = re_md_bullet().replace_all(&text, "").into_owned();
    if text != before_md {
        push_event(&mut events, "strip_markdown", "Markdown syntax");
    }
    // Re-strip comments/DOCTYPE/script/style in case Markdown removal reconstituted `<scr**ipt**>`.
    let before_blocks2 = text.clone();
    text = re_html_comment().replace_all(&text, " ").into_owned();
    text = re_doctype().replace_all(&text, " ").into_owned();
    text = re_script_style().replace_all(&text, " ").into_owned();
    if text != before_blocks2 {
        push_event(&mut events, "strip_html_blocks", "reconstituted HTML block");
    }

    // 6. Convert unambiguous parenthetical stage directions, e.g. (whispering), (laughs)
    if !opts.strip_all_tags && opts.map_aliases {
        text = re_paren_dir()
            .replace_all(&text, |caps: &regex::Captures| {
                let full = &caps[0];
                let key = caps[1].trim().to_lowercase();
                if let Some((mapped, is_sound)) = map_paren_direction(&key) {
                    if is_sound {
                        push_event(
                            &mut events,
                            "map_paren_sound",
                            format!("{full} -> [{mapped}]"),
                        );
                        return format!("[{mapped}]");
                    }
                    push_event(
                        &mut events,
                        "map_paren_emotion",
                        format!("{full} -> <{mapped}>"),
                    );
                    return format!("<{mapped}>");
                }
                full.to_string()
            })
            .into_owned();
    }

    // 7. Filter <angle> tags using allowlist so math (`x<y and y>z`) and generics (`vector<int>`) survive.
    text = re_angle_tag()
        .replace_all(&text, |caps: &regex::Captures| {
            let full = &caps[0];
            let slash = &caps[1];
            let name = caps[2].to_lowercase();
            let attrs = caps[3].trim();
            let is_close = slash == "/";

            if VALID_EMOTION_TAGS.contains(&name.as_str()) && attrs.is_empty() {
                if opts.strip_all_tags {
                    push_event(&mut events, "strip_emotion_tag", full);
                    return " ".to_string();
                }
                return if is_close {
                    format!("</{name}>")
                } else {
                    format!("<{name}>")
                };
            }

            if attrs.is_empty() && opts.map_aliases {
                if let Some(emo) = map_emotion_alias(&name) {
                    if opts.strip_all_tags {
                        push_event(&mut events, "strip_emotion_alias", full);
                        return " ".to_string();
                    }
                    let mapped = if is_close {
                        format!("</{emo}>")
                    } else {
                        format!("<{emo}>")
                    };
                    push_event(
                        &mut events,
                        "map_emotion_alias",
                        format!("{full} -> {mapped}"),
                    );
                    return mapped;
                }
                if !is_close && let Some(snd) = map_sound_alias(&name) {
                    if opts.strip_all_tags {
                        push_event(&mut events, "strip_sound_alias", full);
                        return " ".to_string();
                    }
                    push_event(&mut events, "map_sound_alias", format!("{full} -> [{snd}]"));
                    return format!("[{snd}]");
                }
            }

            let base_tag = name.split(':').next().unwrap_or(name.as_str());
            let looks_like_markup = attrs_look_like_html(attrs);
            if looks_like_markup
                && (HTML_SSML_TAGS.contains(&name.as_str())
                    || HTML_SSML_TAGS.contains(&base_tag)
                    || (!attrs.is_empty() && VALID_EMOTION_TAGS.contains(&name.as_str())))
            {
                push_event(&mut events, "strip_html_ssml_tag", full);
                return " ".to_string();
            }

            // Preserve non-HTML angle tokens such as `vector<int>` or `x<y and y>z`.
            full.to_string()
        })
        .into_owned();

    // 8. Filter [BRACKET] sound tags while preserving prose brackets like `[sic]`, `[Note]`, `[1]`.
    text = re_bracket_tag()
        .replace_all(&text, |caps: &regex::Captures| {
            let full = &caps[0];
            let slash = &caps[1];
            let inner = caps[2].trim();
            let upper = inner.to_uppercase();
            let lower = inner.to_lowercase();

            if VALID_SOUND_TAGS.contains(&upper.as_str()) {
                if slash == "/" {
                    push_event(&mut events, "strip_closing_sound_tag", full);
                    return " ".to_string();
                }
                if opts.strip_all_tags {
                    push_event(&mut events, "strip_sound_tag", full);
                    return " ".to_string();
                }
                return format!("[{upper}]");
            }
            if is_prose_bracket(inner) {
                return full.to_string();
            }
            if opts.map_aliases
                && let Some(snd) = map_sound_alias(&lower)
            {
                if opts.strip_all_tags || slash == "/" {
                    push_event(&mut events, "strip_sound_alias", full);
                    return " ".to_string();
                }
                push_event(&mut events, "map_sound_alias", format!("{full} -> [{snd}]"));
                return format!("[{snd}]");
            }
            if is_likely_vocal_bracket(inner) {
                push_event(&mut events, "strip_unknown_bracket_tag", full);
                return " ".to_string();
            }
            full.to_string()
        })
        .into_owned();

    // 9. Optional Indic / Indian-English text normalization (tags remain masked inside)
    if opts.normalize_indic {
        let norm = normalize_indic_text_for_lang(&text, opts.language_code.as_deref());
        if norm.text != text {
            text = norm.text;
            for ev in norm.events {
                push_event_count(&mut events, &ev.rule_id, ev.sample, ev.count);
            }
        }
    }

    // 10. Language-aware textbook math/science notation with safe trailing spaces
    if opts.normalize_textbook {
        let lc = opts
            .language_code
            .as_deref()
            .unwrap_or("en-IN")
            .trim()
            .to_ascii_lowercase();
        let before_sym = text.clone();
        if lc.is_empty() || lc.starts_with("en") {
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
                ("²", " squared "),
                ("³", " cubed "),
                ("√", " square root of "),
                ("∞", " infinity "),
                ("°C", " degrees Celsius "),
                ("°F", " degrees Fahrenheit "),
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
        } else if lc.starts_with("hi") {
            for (sym, spoken) in [
                ("≤", " छोटा या बराबर "),
                ("≥", " बड़ा या बराबर "),
                ("≠", " बराबर नहीं "),
                ("≈", " लगभग "),
                ("±", " प्लस या माइनस "),
                ("×", " गुना "),
                ("÷", " भाग "),
                ("°C", " डिग्री सेल्सियस "),
                ("°F", " डिग्री फ़ारेनहाइट "),
            ] {
                if text.contains(sym) {
                    text = text.replace(sym, spoken);
                }
            }
        }
        if text != before_sym {
            push_event(&mut events, "normalize_stem_symbols", "STEM symbols");
        }
    }

    // 11. Collapse whitespace while preserving paragraph structure and removing stray spaces before punctuation
    text = re_spaces().replace_all(&text, " ").into_owned();
    text = re_space_before_punct()
        .replace_all(&text, "$1")
        .into_owned();
    text = text.lines().map(str::trim).collect::<Vec<_>>().join("\n");
    text = re_newlines().replace_all(&text, "\n\n").into_owned();
    text = text.trim().to_string();

    let repairs = events
        .iter()
        .map(|e| format!("{} ({}x: {})", e.rule_id, e.count, e.sample))
        .collect();
    let char_count = text.chars().count();
    let speakable = strip_bulbul_tags(&text);
    let has_speakable_text = speakable.chars().any(|c| c.is_alphanumeric());

    SanitizedText {
        text,
        events,
        repairs,
        char_count,
        has_speakable_text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_html_ssml_and_unknown_vocal_brackets() {
        let input = "<b>Hello</b> <break time='1s'/> [YAWN] [SNEEZE] (whispering) Secret [GIGGLE]!";
        let out = sanitize_for_bulbul(input, &SanitizeOptions::default());
        assert_eq!(out.text, "Hello <whisper> Secret [LAUGH]!");
        assert!(out.has_speakable_text);
        assert!(out.events.len() >= 4);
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
    fn normalizes_stem_symbols_with_safe_spacing() {
        let input = "## Chapter 1\nIf **x^2 + y²z ≥ 10** and 10^-3 at -5°C → √16.";
        let out = sanitize_for_bulbul(input, &SanitizeOptions::default());
        assert!(out.text.contains("x squared"));
        assert!(out.text.contains("y squared z"));
        assert!(out.text.contains("10 to the power -3"));
        assert!(out.text.contains("greater than or equal to"));
        assert!(out.text.contains("degrees Celsius"));
        assert!(out.text.contains("square root of 16"));
    }

    #[test]
    fn escaped_html_never_becomes_live_tag_and_math_survives() {
        let input = "Escaped &lt;b&gt;bold&lt;/b&gt; and &lt;angry&gt;stay safe&lt;/angry&gt; &#60;angry&#62;num&#60;/angry&#62; &#x3C;sad&#x3E;hex&#x3C;/sad&#x3E;; check if a<b and b>z, vector<int> v, a || b, ZWJ \u{200D} ZWNJ \u{200C}, and quote [sic].";
        let out = sanitize_for_bulbul(input, &SanitizeOptions::default());
        assert!(!out.text.contains("<b>"));
        assert!(!out.text.contains("</b>"));
        assert!(!out.text.contains("<angry>"));
        assert!(!out.text.contains("<sad>"));
        assert!(out.text.contains("if a<b and b>z"));
        assert!(out.text.contains("vector<int> v"));
        assert!(out.text.contains("a || b"));
        assert!(out.text.contains('\u{200D}'));
        assert!(out.text.contains('\u{200C}'));
        assert!(out.text.contains("[sic]"));
    }

    #[test]
    fn handles_html_scripts_code_fences_and_tag_only_input() {
        let html = "<style>body{color:red}</style><script>alert(1)</script><p>Read &amp; learn&mdash;now.</p>\n```rust\nfn main(){}\n```\n```inline()```\n| Col A | Col B |\n| --- | --- |\n| 1 | 2 |";
        let out = sanitize_for_bulbul(html, &SanitizeOptions::default());
        assert!(!out.text.contains("color:red"));
        assert!(!out.text.contains("alert(1)"));
        assert!(out.text.contains("Read and learn"));
        assert!(out.text.contains("code block omitted"));
        assert!(!out.text.contains("|"));

        let tag_only =
            sanitize_for_bulbul("<happy>   </happy> [LAUGH]", &SanitizeOptions::default());
        assert!(!tag_only.has_speakable_text);
    }

    #[test]
    fn strips_comments_doctype_hex_entities_and_preserves_adjectives() {
        let input = "<!DOCTYPE html><!-- hidden -->Water boils at 100&deg;C &amp; x &ge; 5 &le; 10, &#xA9; &#x2019; (soft) cloth.";
        let out = sanitize_for_bulbul(input, &SanitizeOptions::default());
        assert!(!out.text.contains("DOCTYPE"));
        assert!(!out.text.contains("hidden"));
        assert!(out.text.contains("100 degrees Celsius"));
        assert!(out.text.contains("greater than or equal to 5"));
        assert!(out.text.contains("less than or equal to 10"));
        assert!(out.text.contains("©"));
        assert!(out.text.contains("(soft) cloth"));
        assert!(!out.text.contains("<whisper>"));
    }

    #[test]
    fn blocks_escaped_alias_injection_and_handles_boolean_attrs_and_math() {
        let escaped = sanitize_for_bulbul(
            "&lt;angry &gt;hi&lt;/angry &gt; &lt;furious&gt;yo&lt;/furious&gt; &lt;giggle&gt;ha &#60angry&#62ok",
            &SanitizeOptions::default(),
        );
        assert!(!escaped.text.contains("<angry>"), "{}", escaped.text);
        assert!(!escaped.text.contains("[LAUGH]"), "{}", escaped.text);

        let html = sanitize_for_bulbul(
            "<input disabled>hi <script>var x=1;",
            &SanitizeOptions::default(),
        );
        assert!(!html.text.contains("<input"), "{}", html.text);
        assert!(!html.text.contains("var x=1"), "{}", html.text);

        let math = sanitize_for_bulbul("if x<b and y=1> ok", &SanitizeOptions::default());
        assert!(math.text.contains("x<b and y=1>"), "{}", math.text);

        let abbrev = sanitize_for_bulbul("Dr. Mehta 112 mg/dl", &SanitizeOptions::default());
        let ev = abbrev
            .events
            .iter()
            .find(|e| e.rule_id == "expand_abbreviation")
            .expect("expand_abbreviation event missing");
        assert_eq!(ev.count, 2, "{:?}", abbrev.events);

        let deg = sanitize_for_bulbul("Water boils at 100&deg;C.", &SanitizeOptions::default());
        assert_eq!(deg.text, "Water boils at 100 degrees Celsius.");

        let url_amp = sanitize_for_bulbul(
            "Check https://example.com/pay?a=1&amp;b=2. Also [NCERT] &amp; [UPI] stay.",
            &SanitizeOptions::default(),
        );
        assert!(
            url_amp.text.contains("example dot com."),
            "{}",
            url_amp.text
        );
        assert!(!url_amp.text.contains("b=2"), "{}", url_amp.text);
        assert!(
            url_amp.text.contains("[NCERT] and [UPI]"),
            "{}",
            url_amp.text
        );
    }

    #[test]
    fn blocks_escaped_sound_tags_preserves_mul_dunder_and_strips_attr_emotion() {
        let snd = sanitize_for_bulbul(
            "Hello &#91;LAUGH&#93; and &#x5b;CRY&#x5d; and &lbrack;SIGH&rbrack; world.",
            &SanitizeOptions::default(),
        );
        assert!(!snd.text.contains("[LAUGH]"), "{}", snd.text);
        assert!(!snd.text.contains("[CRY]"), "{}", snd.text);
        assert!(!snd.text.contains("[SIGH]"), "{}", snd.text);

        let upper_ent = sanitize_for_bulbul(
            "&LT;b&GT;hi&LT;/b&GT; &AMP; 2 * 3 * 4 in __init__",
            &SanitizeOptions::default(),
        );
        assert!(!upper_ent.text.contains("<b>"), "{}", upper_ent.text);
        assert!(upper_ent.text.contains("2 * 3 * 4"), "{}", upper_ent.text);
        assert!(upper_ent.text.contains("__init__"), "{}", upper_ent.text);

        let attr_emo = sanitize_for_bulbul(
            "<whisper rate=\"slow\">secret</whisper>",
            &SanitizeOptions::default(),
        );
        assert!(!attr_emo.text.contains("<whisper"), "{}", attr_emo.text);

        let ta = sanitize_for_bulbul(
            "வெப்பநிலை 100°C, விலை ₹500.",
            &SanitizeOptions {
                language_code: Some("ta-IN".into()),
                ..Default::default()
            },
        );
        assert!(!ta.text.contains("Celsius"), "{}", ta.text);
        assert!(!ta.text.contains("rupees"), "{}", ta.text);

        let hi = sanitize_for_bulbul(
            "तापमान 100°C, कीमत ₹500.",
            &SanitizeOptions {
                language_code: Some("hi-IN".into()),
                ..Default::default()
            },
        );
        assert!(hi.text.contains("डिग्री सेल्सियस"), "{}", hi.text);
        assert!(hi.text.contains("रुपये"), "{}", hi.text);
        assert!(!hi.text.contains("Celsius"), "{}", hi.text);
        assert!(!hi.text.contains("rupees"), "{}", hi.text);
    }

    #[test]
    fn neutralizes_inline_backtick_tags_html5_bool_attrs_and_control_entities() {
        let bt = sanitize_for_bulbul(
            "Use `<angry>` or `[LAUGH]` or `(whispering)` in prompts.",
            &SanitizeOptions::default(),
        );
        assert!(!bt.text.contains("<angry>"), "{}", bt.text);
        assert!(!bt.text.contains("[LAUGH]"), "{}", bt.text);
        assert!(!bt.text.contains("<whisper>"), "{}", bt.text);

        let html5 = sanitize_for_bulbul(
            "<div data-foo><span aria-hidden contenteditable>Hello</span></div>",
            &SanitizeOptions::default(),
        );
        assert!(!html5.text.contains("<div"), "{}", html5.text);
        assert!(!html5.text.contains("<span"), "{}", html5.text);
        assert!(html5.text.contains("Hello"), "{}", html5.text);

        let ctrl = sanitize_for_bulbul("Hello&#00;World&#x07;!", &SanitizeOptions::default());
        assert!(!ctrl.text.contains('\0'));
        assert!(!ctrl.text.contains('\x07'));
        assert!(ctrl.text.contains("Hello World"), "{}", ctrl.text);
    }
}
