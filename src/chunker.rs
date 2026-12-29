//! Unicode-safe smart sentence chunker for `bulbul:v4-pro` (500-char limit)
//! and `bulbul:v4-flash` (2500-char limit).
//!
//! Features:
//! - Preserves paragraph vs sentence vs clause boundary metadata (`BoundaryKind`)
//! - Guards common abbreviations (`Dr.`, `Rs.`, `Fig.`), decimals (`3.14`), and list numbers
//! - Handles Indic danda (`।`, `॥`) and Urdu full stop (`۔`) plus quoted endings
//! - Never bisects `<tag>` or `[TAG]` tokens when splitting long runs
//! - Uses an emotion tag stack to re-inject active emotion on continuations and
//!   suppresses empty/tag-only chunks left by orphan closing tags

use crate::sanitizer::{VALID_EMOTION_TAGS, strip_bulbul_tags};
use regex::Regex;
use serde::Serialize;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BoundaryKind {
    Clause,
    Sentence,
    Paragraph,
    End,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TextChunk {
    pub index: usize,
    pub text: String,
    pub chars: usize,
    pub emotion: String,
    pub boundary: BoundaryKind,
}

#[derive(Debug, Clone)]
pub struct ChunkOptions {
    /// Maximum Unicode characters per chunk (default 440 for `bulbul:v4-pro`).
    pub max_chars: usize,
    /// Re-inject active emotion tag on continuation chunks to counter decay.
    pub carry_emotion: bool,
}

impl Default for ChunkOptions {
    fn default() -> Self {
        Self {
            max_chars: 440,
            carry_emotion: true,
        }
    }
}

fn re_emotion_tag() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"<(/?)([a-zA-Z]+)>").unwrap())
}

fn re_embedded_tag() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"</?(?:happy|sad|angry|fear|confused|lust|whisper|shout)>|\[(?:LAUGH|CRY|SIGH|COUGH)\]",
        )
        .unwrap()
    })
}

fn re_token() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"</?(?:happy|sad|angry|fear|confused|lust|whisper|shout)>|\[(?:LAUGH|CRY|SIGH|COUGH)\]|\S+",
        )
        .unwrap()
    })
}

fn is_grapheme_extender(c: char) -> bool {
    matches!(
        c,
        '\u{0300}'..='\u{036F}'
            | '\u{0900}'..='\u{0903}'
            | '\u{093A}'..='\u{094F}'
            | '\u{0951}'..='\u{0957}'
            | '\u{0962}'..='\u{0963}'
            | '\u{0981}'..='\u{0983}'
            | '\u{09BC}'
            | '\u{09BE}'..='\u{09CD}'
            | '\u{09D7}'
            | '\u{09E2}'..='\u{09E3}'
            | '\u{0A01}'..='\u{0A03}'
            | '\u{0A3C}'
            | '\u{0A3E}'..='\u{0A4D}'
            | '\u{0A70}'..='\u{0A71}'
            | '\u{0A81}'..='\u{0A83}'
            | '\u{0ABC}'
            | '\u{0ABE}'..='\u{0ACD}'
            | '\u{0AE2}'..='\u{0AE3}'
            | '\u{0B01}'..='\u{0B03}'
            | '\u{0B3C}'
            | '\u{0B3E}'..='\u{0B4D}'
            | '\u{0B55}'..='\u{0B57}'
            | '\u{0B62}'..='\u{0B63}'
            | '\u{0B82}'
            | '\u{0BBE}'..='\u{0BCD}'
            | '\u{0BD7}'
            | '\u{0C00}'..='\u{0C04}'
            | '\u{0C3E}'..='\u{0C56}'
            | '\u{0C62}'..='\u{0C63}'
            | '\u{0C81}'..='\u{0C83}'
            | '\u{0CBC}'
            | '\u{0CBE}'..='\u{0CCD}'
            | '\u{0CD5}'..='\u{0CD6}'
            | '\u{0CE2}'..='\u{0CE3}'
            | '\u{0D00}'..='\u{0D03}'
            | '\u{0D3B}'..='\u{0D4D}'
            | '\u{0D57}'
            | '\u{0D62}'..='\u{0D63}'
            | '\u{200C}'..='\u{200D}'
            | '\u{FE0E}'..='\u{FE0F}'
    )
}

fn split_grapheme_clusters(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for ch in s.chars() {
        if let Some(last) = out.last_mut()
            && (is_grapheme_extender(ch)
                || last.ends_with([
                    '\u{094D}', '\u{09CD}', '\u{0A4D}', '\u{0ACD}', '\u{0B4D}', '\u{0BCD}',
                    '\u{0C4D}', '\u{0CCD}', '\u{0D4D}', '\u{200D}',
                ]))
        {
            last.push(ch);
            continue;
        }
        out.push(ch.to_string());
    }
    out
}

fn is_abbreviation_before_dot(buf: &str) -> bool {
    let trimmed = buf
        .trim_end_matches(['"', '\'', '\u{201D}', '\u{2019}', ')'])
        .trim_end_matches('.');
    let last_word = trimmed
        .split_whitespace()
        .last()
        .unwrap_or("")
        .trim_start_matches(['(', '"', '\'']);
    if last_word.is_empty() {
        return false;
    }
    if last_word.chars().all(|c| c.is_ascii_digit()) && last_word.len() <= 2 {
        return true; // Numbered list prefix like "1."
    }
    if last_word.len() == 1 && last_word.chars().all(|c| c.is_ascii_uppercase()) {
        return true; // Single-letter initials like "A.", "P.", "J." in "Dr. A. P. J. Abdul Kalam"
    }
    let lower = last_word.to_lowercase();
    matches!(
        lower.as_str(),
        "dr" | "mr"
            | "mrs"
            | "ms"
            | "prof"
            | "rs"
            | "st"
            | "fig"
            | "no"
            | "vs"
            | "jr"
            | "sr"
            | "e.g"
            | "i.e"
            | "etc"
            | "vol"
            | "ch"
            | "sec"
            | "approx"
    )
}

#[derive(Debug, Clone)]
struct Unit {
    text: String,
    boundary: BoundaryKind,
}

fn split_sentences(text: &str) -> Vec<Unit> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut units = Vec::new();
    // Split true paragraphs only on blank lines (`\n\n`); join single `\n` soft wraps with `' '`.
    let paragraphs: Vec<String> = normalized
        .split("\n\n")
        .map(|block| {
            block
                .split('\n')
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|p| !p.is_empty())
        .collect();

    for (p_idx, para) in paragraphs.iter().enumerate() {
        let mut buf = String::new();
        let chars: Vec<char> = para.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            buf.push(c);
            let is_terminal = matches!(c, '.' | '!' | '?' | '।' | '॥' | '۔');
            if is_terminal {
                let dot_idx = i;
                // Compute abbreviation check before absorbing trailing closing quotes/tags.
                let is_abbrev = c == '.' && is_abbreviation_before_dot(&buf);
                // Include immediately following closing quotes/parens/emotion-closing tags in the same sentence.
                loop {
                    let mut advanced = false;
                    if let Some(&q) = chars.get(i + 1)
                        && matches!(q, '"' | '\'' | '\u{201D}' | '\u{2019}' | ')')
                    {
                        buf.push(q);
                        i += 1;
                        advanced = true;
                    } else if chars.get(i + 1) == Some(&'<') && chars.get(i + 2) == Some(&'/') {
                        let rem: String = chars[i + 1..].iter().collect();
                        if let Some(m) = re_emotion_tag().find(&rem)
                            && m.start() == 0
                            && m.as_str().starts_with("</")
                        {
                            let tag_str = m.as_str();
                            let tag_len = tag_str.chars().count();
                            buf.push_str(tag_str);
                            i += tag_len;
                            advanced = true;
                        }
                    }
                    if !advanced {
                        break;
                    }
                }
                let next_is_space_or_end = chars.get(i + 1).is_none_or(|n| n.is_whitespace());
                let prev_is_digit = dot_idx > 0
                    && chars
                        .get(dot_idx.saturating_sub(1))
                        .is_some_and(|ch| ch.is_ascii_digit());
                let next_is_digit = chars.get(i + 1).is_some_and(|ch| ch.is_ascii_digit());
                let is_decimal = c == '.' && prev_is_digit && next_is_digit;

                if next_is_space_or_end && !is_decimal && !is_abbrev {
                    let trimmed = buf.trim();
                    if !trimmed.is_empty() {
                        units.push(Unit {
                            text: trimmed.to_string(),
                            boundary: BoundaryKind::Sentence,
                        });
                    }
                    buf.clear();
                }
            }
            i += 1;
        }
        let rem = buf.trim();
        if !rem.is_empty() {
            units.push(Unit {
                text: rem.to_string(),
                boundary: BoundaryKind::Sentence,
            });
        }
        if p_idx + 1 < paragraphs.len()
            && let Some(last) = units.last_mut()
        {
            last.boundary = BoundaryKind::Paragraph;
        }
    }
    units
}

fn split_clauses(unit: &str) -> Vec<Unit> {
    let mut clauses = Vec::new();
    let mut buf = String::new();
    let chars: Vec<char> = unit.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        buf.push(c);
        let is_clause = matches!(c, ',' | ';' | ':' | '—');
        let next_is_space = chars.get(i + 1).is_some_and(|n| n.is_whitespace());
        if is_clause && next_is_space {
            let t = buf.trim();
            if !t.is_empty() {
                clauses.push(Unit {
                    text: t.to_string(),
                    boundary: BoundaryKind::Clause,
                });
            }
            buf.clear();
        }
    }
    let rem = buf.trim();
    if !rem.is_empty() {
        clauses.push(Unit {
            text: rem.to_string(),
            boundary: BoundaryKind::Sentence,
        });
    }
    clauses
}

/// Token-aware split that never bisects `<emotion>` or `[SOUND]` tags.
fn split_by_tokens(unit: &str, limit: usize, final_boundary: BoundaryKind) -> Vec<Unit> {
    if unit.chars().count() <= limit {
        return vec![Unit {
            text: unit.to_string(),
            boundary: final_boundary,
        }];
    }
    let mut out = Vec::new();
    let mut cur = String::new();

    for m in re_token().find_iter(unit) {
        let tok = m.as_str();
        let is_tag = re_embedded_tag()
            .find(tok)
            .is_some_and(|tm| tm.start() == 0 && tm.end() == tok.len());
        let tok_len = tok.chars().count();
        let candidate_len = if cur.is_empty() {
            tok_len
        } else {
            cur.chars().count() + 1 + tok_len
        };

        if candidate_len <= limit {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(tok);
        } else {
            if !cur.is_empty() {
                out.push(Unit {
                    text: std::mem::take(&mut cur),
                    boundary: BoundaryKind::Clause,
                });
            }
            if tok_len <= limit || is_tag {
                cur.push_str(tok);
            } else {
                // Split unbroken word while keeping any embedded `<tag>` or `[TAG]` intact.
                let mut pos = 0usize;
                for tm in re_embedded_tag().find_iter(tok) {
                    if tm.start() > pos {
                        for cluster in split_grapheme_clusters(&tok[pos..tm.start()]) {
                            let clen = cluster.chars().count();
                            if !cur.is_empty() && cur.chars().count() + clen > limit {
                                out.push(Unit {
                                    text: std::mem::take(&mut cur),
                                    boundary: BoundaryKind::Clause,
                                });
                            }
                            cur.push_str(&cluster);
                        }
                    }
                    let tag_str = tm.as_str();
                    if !cur.is_empty() && cur.chars().count() + tag_str.chars().count() > limit {
                        out.push(Unit {
                            text: std::mem::take(&mut cur),
                            boundary: BoundaryKind::Clause,
                        });
                    }
                    cur.push_str(tag_str);
                    pos = tm.end();
                }
                if pos < tok.len() {
                    for cluster in split_grapheme_clusters(&tok[pos..]) {
                        let clen = cluster.chars().count();
                        if !cur.is_empty() && cur.chars().count() + clen > limit {
                            out.push(Unit {
                                text: std::mem::take(&mut cur),
                                boundary: BoundaryKind::Clause,
                            });
                        }
                        cur.push_str(&cluster);
                    }
                }
            }
        }
    }
    if !cur.is_empty() {
        out.push(Unit {
            text: cur,
            boundary: final_boundary,
        });
    } else if let Some(last) = out.last_mut() {
        last.boundary = final_boundary;
    }
    out
}

fn split_oversized(unit: &Unit, limit: usize) -> Vec<Unit> {
    if unit.text.chars().count() <= limit {
        return vec![unit.clone()];
    }
    let clauses = split_clauses(&unit.text);
    if clauses.len() > 1 {
        let mut merged = Vec::new();
        let mut cur = String::new();
        let mut cur_boundary = BoundaryKind::Clause;
        for (idx, clause) in clauses.iter().enumerate() {
            let is_last = idx + 1 == clauses.len();
            let b = if is_last {
                unit.boundary
            } else {
                clause.boundary
            };
            if clause.text.chars().count() > limit {
                if !cur.is_empty() {
                    merged.push(Unit {
                        text: std::mem::take(&mut cur),
                        boundary: cur_boundary,
                    });
                }
                merged.extend(split_by_tokens(&clause.text, limit, b));
                cur_boundary = BoundaryKind::Clause;
                continue;
            }
            let next_len = if cur.is_empty() {
                clause.text.chars().count()
            } else {
                cur.chars().count() + 1 + clause.text.chars().count()
            };
            if next_len <= limit {
                if !cur.is_empty() {
                    cur.push(' ');
                }
                cur.push_str(&clause.text);
                cur_boundary = b;
            } else {
                if !cur.is_empty() {
                    merged.push(Unit {
                        text: cur,
                        boundary: cur_boundary,
                    });
                }
                cur = clause.text.clone();
                cur_boundary = b;
            }
        }
        if !cur.is_empty() {
            merged.push(Unit {
                text: cur,
                boundary: unit.boundary,
            });
        }
        return merged;
    }
    split_by_tokens(&unit.text, limit, unit.boundary)
}

fn update_emotion_stack(chunk: &str, stack: &mut Vec<String>) {
    for caps in re_emotion_tag().captures_iter(chunk) {
        let is_close = &caps[1] == "/";
        let tag = caps[2].to_lowercase();
        if !VALID_EMOTION_TAGS.contains(&tag.as_str()) {
            continue;
        }
        if is_close {
            if let Some(pos) = stack.iter().rposition(|t| t == &tag) {
                stack.remove(pos);
            }
        } else if stack.last().map(String::as_str) != Some(tag.as_str()) {
            stack.push(tag);
        }
    }
}

fn starts_with_emotion(chunk: &str) -> Option<String> {
    re_emotion_tag().captures(chunk).and_then(|c| {
        if c.get(0)?.start() == 0 && &c[1] != "/" {
            let tag = c[2].to_lowercase();
            VALID_EMOTION_TAGS.contains(&tag.as_str()).then_some(tag)
        } else {
            None
        }
    })
}

/// Split long text into Unicode-safe chunks guaranteed `<= max_chars` (capped at `2450`
/// for `bulbul:v4-flash`, default `440` for `bulbul:v4-pro`).
pub fn chunk_text(text: &str, opts: &ChunkOptions) -> Vec<TextChunk> {
    let max_chars = opts.max_chars.clamp(60, 2450);
    let tag_reserve = if opts.carry_emotion { 28 } else { 0 };
    let effective_max = max_chars.saturating_sub(tag_reserve).max(32);

    let units: Vec<Unit> = split_sentences(text)
        .into_iter()
        .flat_map(|s| split_oversized(&s, effective_max))
        .collect();

    if units.is_empty() {
        return Vec::new();
    }

    let mut grouped: Vec<Unit> = Vec::new();
    let mut cur = String::new();
    let mut cur_boundary = BoundaryKind::Sentence;
    for unit in units {
        let next_len = if cur.is_empty() {
            unit.text.chars().count()
        } else {
            cur.chars().count() + 1 + unit.text.chars().count()
        };
        if next_len <= effective_max && cur_boundary != BoundaryKind::Paragraph {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(&unit.text);
            cur_boundary = unit.boundary;
        } else if cur.is_empty() {
            cur = unit.text;
            cur_boundary = unit.boundary;
        } else {
            grouped.push(Unit {
                text: cur,
                boundary: cur_boundary,
            });
            cur = unit.text;
            cur_boundary = unit.boundary;
        }
    }
    if !cur.is_empty() {
        grouped.push(Unit {
            text: cur,
            boundary: cur_boundary,
        });
    }

    let mut stack: Vec<String> = Vec::new();
    let mut result: Vec<TextChunk> = Vec::with_capacity(grouped.len());
    for raw in grouped {
        // Track tag stack even if this unit turns out to be an orphan closing tag.
        let speakable = strip_bulbul_tags(&raw.text);
        if !speakable.chars().any(|c| c.is_alphanumeric()) {
            update_emotion_stack(&raw.text, &mut stack);
            if let Some(last) = result.last_mut()
                && raw.boundary == BoundaryKind::Paragraph
            {
                last.boundary = BoundaryKind::Paragraph;
            }
            continue;
        }

        let mut working_raw = raw.text.as_str();
        // If a continuation chunk begins with one or more unmatched closing tags matching active
        // emotions on the stack, pop and strip them so following text is labeled accurately.
        if opts.carry_emotion {
            loop {
                let trimmed_start = working_raw.trim_start();
                let mut matched_len: Option<(usize, usize)> = None;
                if let Some(caps) = re_emotion_tag().captures(trimmed_start)
                    && let Some(m) = caps.get(0)
                    && m.start() == 0
                    && &caps[1] == "/"
                {
                    let tag = caps[2].to_lowercase();
                    if let Some(pos) = stack.iter().rposition(|t| t == &tag) {
                        matched_len = Some((pos, m.end()));
                    }
                }
                if let Some((pos, end)) = matched_len {
                    stack.remove(pos);
                    working_raw = trimmed_start[end..].trim_start();
                } else {
                    break;
                }
            }
        }

        let leading = starts_with_emotion(working_raw);
        let mut chunk = if opts.carry_emotion
            && leading.is_none()
            && let Some(active) = stack.last()
        {
            format!("<{active}>{}", working_raw.trim_start())
        } else {
            working_raw.to_string()
        };
        let label_emotion = leading
            .or_else(|| stack.last().cloned())
            .unwrap_or_else(|| "neutral".to_string());
        update_emotion_stack(working_raw, &mut stack);
        if opts.carry_emotion
            && let Some(active) = stack.last()
            && !chunk.trim_end().ends_with(&format!("</{active}>"))
        {
            chunk.push_str(&format!("</{active}>"));
        }
        let chars = chunk.chars().count();
        result.push(TextChunk {
            index: result.len(),
            text: chunk,
            chars,
            emotion: label_emotion,
            boundary: raw.boundary,
        });
    }

    if let Some(last) = result.last_mut() {
        last.boundary = BoundaryKind::End;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_indic_unicode_char_limit_and_splits_on_danda() {
        let hindi = "नमस्ते भारत। यह एक लंबा अध्याय है। ".repeat(25);
        let chunks = chunk_text(
            &hindi,
            &ChunkOptions {
                max_chars: 300,
                carry_emotion: true,
            },
        );
        assert!(chunks.len() >= 3);
        for c in &chunks {
            assert!(c.chars <= 300, "chunk exceeded 300 chars: {}", c.chars);
        }
    }

    #[test]
    fn splits_long_run_on_sentence_at_clause_boundaries() {
        let run_on = "First long clause with commas, second clause explaining thermodynamics in detail, third clause describing entropy and heat transfer, fourth clause wrapping up the chapter smoothly";
        let chunks = chunk_text(
            run_on,
            &ChunkOptions {
                max_chars: 95,
                carry_emotion: false,
            },
        );
        assert!(chunks.len() >= 2);
        assert!(chunks[0].text.ends_with(','));
        for c in &chunks {
            assert!(c.chars <= 95);
        }
    }

    #[test]
    fn carries_emotion_and_suppresses_orphan_closing_tag() {
        let s = format!(
            "<whisper>First quiet sentence here. {} Second quiet sentence.\n</whisper>",
            "More whispered words. ".repeat(12)
        );
        let chunks = chunk_text(
            &s,
            &ChunkOptions {
                max_chars: 140,
                carry_emotion: true,
            },
        );
        assert!(chunks.len() >= 2);
        assert!(chunks[1].text.starts_with("<whisper>"));
        assert_eq!(chunks[1].emotion, "whisper");
        for c in &chunks {
            assert!(
                strip_bulbul_tags(&c.text)
                    .chars()
                    .any(|ch| ch.is_alphanumeric()),
                "emitted empty tag-only chunk: {}",
                c.text
            );
        }
    }

    #[test]
    fn preserves_abbreviations_decimals_and_paragraph_boundaries() {
        let text = "Dr. Sharma measured 3.14 cm in Fig. 1.\n\nSecond paragraph starts cleanly.";
        let chunks = chunk_text(
            text,
            &ChunkOptions {
                max_chars: 440,
                carry_emotion: false,
            },
        );
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].boundary, BoundaryKind::Paragraph);
        assert_eq!(chunks[1].boundary, BoundaryKind::End);
    }

    #[test]
    fn supports_flash_limit_and_never_bisects_tags() {
        let text = format!("{}<whisper>hello</whisper>", "abcdefghij".repeat(6));
        let chunks = chunk_text(
            &text,
            &ChunkOptions {
                max_chars: 65,
                carry_emotion: true,
            },
        );
        for c in &chunks {
            let open = c.text.matches('<').count();
            let close = c.text.matches('>').count();
            assert_eq!(open, close, "bisected tag in chunk: {}", c.text);
        }

        let long = "Sentence for flash model. ".repeat(50);
        let flash_chunks = chunk_text(
            &long,
            &ChunkOptions {
                max_chars: 1800,
                carry_emotion: false,
            },
        );
        assert_eq!(flash_chunks.len(), 1);

        let nested = format!(
            "<confused><whisper><angry>Start here. {}",
            "word ".repeat(15)
        );
        for c in chunk_text(
            &nested,
            &ChunkOptions {
                max_chars: 60,
                carry_emotion: true,
            },
        ) {
            assert!(
                c.chars <= 60,
                "nested emotion chunk exceeded max_chars: {} ({})",
                c.chars,
                c.text
            );
        }

        let sound_tok = format!("{}[LAUGH]end", "x".repeat(45));
        for c in chunk_text(
            &sound_tok,
            &ChunkOptions {
                max_chars: 60,
                carry_emotion: true,
            },
        ) {
            assert_eq!(
                c.text.matches('[').count(),
                c.text.matches(']').count(),
                "bisected sound tag: {}",
                c.text
            );
        }
    }

    #[test]
    fn caps_oversized_unknown_angle_tokens_preserves_indic_graphemes_and_avoids_empty_close() {
        let huge = format!("<{}>", "a".repeat(600));
        let chunks = chunk_text(
            &huge,
            &ChunkOptions {
                max_chars: 440,
                carry_emotion: true,
            },
        );
        assert!(chunks.len() >= 2);
        for c in &chunks {
            assert!(c.chars <= 440, "chunk exceeded limit: {}", c.chars);
        }

        let indic = format!("क{}", "की".repeat(40));
        let ichunks = chunk_text(
            &indic,
            &ChunkOptions {
                max_chars: 60,
                carry_emotion: false,
            },
        );
        for c in ichunks.iter().skip(1) {
            assert!(
                !c.text.starts_with('\u{0940}'),
                "dangling Devanagari matra: {}",
                c.text
            );
        }

        let close_txt = format!("<whisper>{}\n</whisper> Normal.", "word ".repeat(30));
        for c in chunk_text(
            &close_txt,
            &ChunkOptions {
                max_chars: 100,
                carry_emotion: true,
            },
        ) {
            assert!(
                !c.text.contains("<whisper> </whisper>"),
                "empty emotion wrapper: {}",
                c.text
            );
        }
    }

    #[test]
    fn joins_soft_wrapped_lines_preserves_initials_and_respects_60_char_limit() {
        let wrapped = "This is line one\nof the same paragraph.\nAnd line three.";
        let chunks = chunk_text(
            wrapped,
            &ChunkOptions {
                max_chars: 440,
                carry_emotion: true,
            },
        );
        assert_eq!(chunks.len(), 1, "soft wraps must stay in one chunk");
        assert!(chunks[0].text.contains("one of the same"));

        let initials = "Dr. A. P. J. Abdul Kalam inspired millions. Next sentence here.";
        let ichunks = chunk_text(
            initials,
            &ChunkOptions {
                max_chars: 440,
                carry_emotion: false,
            },
        );
        assert_eq!(ichunks.len(), 1);

        let tight = "<confused>This is a slightly long sentence inside a confused emotion tag that must wrap tightly.</confused>";
        let tchunks = chunk_text(
            tight,
            &ChunkOptions {
                max_chars: 60,
                carry_emotion: true,
            },
        );
        assert!(tchunks.len() >= 2);
        for c in &tchunks {
            assert!(
                c.chars <= 60,
                "chunk exceeded max_chars=60: {} ({})",
                c.chars,
                c.text
            );
        }

        let close_lead = format!(
            "<whisper>{}</whisper> Normal sentence follows.",
            "word ".repeat(14)
        );
        let cchunks = chunk_text(
            &close_lead,
            &ChunkOptions {
                max_chars: 65,
                carry_emotion: true,
            },
        );
        if let Some(last) = cchunks.last() {
            assert!(!last.text.trim_start().starts_with("</whisper>"));
            if last.text.contains("Normal sentence") {
                assert_eq!(last.emotion, "neutral");
            }
        }
    }
}
