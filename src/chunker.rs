//! Unicode-safe smart sentence chunker for `bulbul:v4-pro` (500-character limit).
//!
//! Splits Indic & English prose cleanly on paragraph, sentence (`.`, `!`, `?`,
//! Devanagari danda `।`, double danda `॥`), and clause (`,`, `;`, `:`, `—`)
//! boundaries, and re-injects active emotion tags onto continuation chunks to
//! counter documented emotion decay.

use crate::sanitizer::VALID_EMOTION_TAGS;
use regex::Regex;
use serde::Serialize;
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TextChunk {
    pub index: usize,
    pub text: String,
    pub chars: usize,
    pub emotion: String,
}

#[derive(Debug, Clone)]
pub struct ChunkOptions {
    /// Maximum Unicode characters per chunk (default 440, safely under 500).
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

fn split_sentences(text: &str) -> Vec<String> {
    let mut sentences = Vec::new();
    for para in text.split('\n').map(str::trim).filter(|p| !p.is_empty()) {
        let mut buf = String::new();
        let chars: Vec<char> = para.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            buf.push(c);
            let is_terminal = matches!(c, '.' | '!' | '?' | '।' | '॥');
            let next_is_space_or_end = chars.get(i + 1).is_none_or(|n| n.is_whitespace());
            if is_terminal && next_is_space_or_end {
                let trimmed = buf.trim();
                if !trimmed.is_empty() {
                    sentences.push(trimmed.to_string());
                }
                buf.clear();
            }
        }
        let rem = buf.trim();
        if !rem.is_empty() {
            sentences.push(rem.to_string());
        }
    }
    sentences
}

/// First attempt clause-level splits (`,`, `;`, `:`, `—`) before word splits so
/// long run-on textbook sentences still pause at natural breathing points.
fn split_clauses(unit: &str) -> Vec<String> {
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
                clauses.push(t.to_string());
            }
            buf.clear();
        }
    }
    let rem = buf.trim();
    if !rem.is_empty() {
        clauses.push(rem.to_string());
    }
    clauses
}

fn split_by_words(unit: &str, limit: usize) -> Vec<String> {
    if unit.chars().count() <= limit {
        return vec![unit.to_string()];
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in unit.split_whitespace() {
        let candidate_len = if cur.is_empty() {
            word.chars().count()
        } else {
            cur.chars().count() + 1 + word.chars().count()
        };
        if candidate_len <= limit {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(word);
        } else {
            if !cur.is_empty() {
                out.push(cur);
                cur = String::new();
            }
            if word.chars().count() <= limit {
                cur.push_str(word);
            } else {
                let mut slice = String::new();
                for ch in word.chars() {
                    slice.push(ch);
                    if slice.chars().count() >= limit {
                        out.push(slice);
                        slice = String::new();
                    }
                }
                if !slice.is_empty() {
                    cur = slice;
                }
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn split_oversized(unit: &str, limit: usize) -> Vec<String> {
    if unit.chars().count() <= limit {
        return vec![unit.to_string()];
    }
    let clauses = split_clauses(unit);
    if clauses.len() > 1 {
        let mut merged = Vec::new();
        let mut cur = String::new();
        for clause in clauses {
            if clause.chars().count() > limit {
                if !cur.is_empty() {
                    merged.push(std::mem::take(&mut cur));
                }
                merged.extend(split_by_words(&clause, limit));
                continue;
            }
            let next_len = if cur.is_empty() {
                clause.chars().count()
            } else {
                cur.chars().count() + 1 + clause.chars().count()
            };
            if next_len <= limit {
                if !cur.is_empty() {
                    cur.push(' ');
                }
                cur.push_str(&clause);
            } else {
                if !cur.is_empty() {
                    merged.push(cur);
                }
                cur = clause;
            }
        }
        if !cur.is_empty() {
            merged.push(cur);
        }
        return merged;
    }
    split_by_words(unit, limit)
}

fn track_emotion_after(chunk: &str, prev: Option<String>) -> Option<String> {
    let mut active = prev;
    for caps in re_emotion_tag().captures_iter(chunk) {
        let is_close = &caps[1] == "/";
        let tag = caps[2].to_lowercase();
        if !VALID_EMOTION_TAGS.contains(&tag.as_str()) {
            continue;
        }
        if is_close {
            if active.as_deref() == Some(tag.as_str()) {
                active = None;
            }
        } else {
            active = Some(tag);
        }
    }
    active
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

/// Split long text into Unicode-safe chunks guaranteed `<= max_chars`.
pub fn chunk_text(text: &str, opts: &ChunkOptions) -> Vec<TextChunk> {
    let max_chars = opts.max_chars.clamp(60, 485);
    let tag_reserve = 14;
    let effective_max = max_chars.saturating_sub(tag_reserve).max(40);

    let units: Vec<String> = split_sentences(text)
        .into_iter()
        .flat_map(|s| split_oversized(&s, effective_max))
        .collect();

    if units.is_empty() {
        return Vec::new();
    }

    let mut grouped = Vec::new();
    let mut cur = String::new();
    for unit in units {
        let next_len = if cur.is_empty() {
            unit.chars().count()
        } else {
            cur.chars().count() + 1 + unit.chars().count()
        };
        if next_len <= effective_max {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(&unit);
        } else {
            if !cur.is_empty() {
                grouped.push(cur);
            }
            cur = unit;
        }
    }
    if !cur.is_empty() {
        grouped.push(cur);
    }

    let mut active_emotion: Option<String> = None;
    let mut result = Vec::with_capacity(grouped.len());
    for (index, raw) in grouped.into_iter().enumerate() {
        let leading = starts_with_emotion(&raw);
        let chunk = if opts.carry_emotion && leading.is_none() {
            if let Some(ref emo) = active_emotion {
                format!("<{emo}> {raw}")
            } else {
                raw
            }
        } else {
            raw
        };
        let label_emotion = leading
            .or_else(|| active_emotion.clone())
            .unwrap_or_else(|| "neutral".to_string());
        active_emotion = track_emotion_after(&chunk, active_emotion);
        let chars = chunk.chars().count();
        result.push(TextChunk {
            index,
            text: chunk,
            chars,
            emotion: label_emotion,
        });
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
    fn carries_active_emotion_across_chunk_boundaries() {
        let s = format!(
            "<whisper>First quiet sentence here. {} Second quiet sentence continues.</whisper>",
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
    }
}
