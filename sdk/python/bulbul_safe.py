"""Zero-dependency Python companion SDK for Sarvam AI `bulbul:v4-pro` TTS.

Mirrors the core reliability guards of the `bulbul-safe` Rust crate using only
the Python standard library (`asyncio`, `urllib`, `wave`, `struct`, `re`):
- Verified 224-speaker Pro catalog + 12 languages (English + 11 Indian languages)
- HTML/comment/DOCTYPE/Markdown/unknown-[BRACKET] sanitizer & STEM expansion
- Unicode-safe Indic sentence/clause chunker (`<= 440` chars, `|`/`।`/`॥`, emotion carry-over)
- `asyncio.Semaphore(4)` concurrency cap + `429`/`503`/`504` exponential backoff (`Retry-After` capped at 10s)
- Automatic `as-IN` -> `bn-IN` routing (selecting `kangkana_as_conversational` before rewrite)
- Loudness clamping (`<= 1.5`), `dict_id` validation, OPUS/Stream sample-rate guards
- Pure-stdlib 16-bit PCM WAV stitching and honest pre/post-ceiling clipping telemetry
"""

from __future__ import annotations

import asyncio
import base64
import html
import io
import json
import math
import os
import re
import struct
import time
import urllib.error
import urllib.request
import wave
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Sequence, Tuple

DEFAULT_BASE_URL = "https://api.sarvam.ai"

VALID_EMOTION_TAGS = (
    "happy",
    "sad",
    "angry",
    "fear",
    "confused",
    "lust",
    "whisper",
    "shout",
)

VALID_SOUND_TAGS = ("LAUGH", "CRY", "SIGH", "COUGH")

SUPPORTED_LANGUAGES: List[Dict[str, object]] = [
    {"code": "en-IN", "tag": "en", "name": "English (India)", "native": "English", "native_pro_voices": True, "note": None},
    {"code": "hi-IN", "tag": "hi", "name": "Hindi", "native": "हिन्दी", "native_pro_voices": True, "note": None},
    {"code": "mr-IN", "tag": "mr", "name": "Marathi", "native": "मराठी", "native_pro_voices": True, "note": None},
    {"code": "ta-IN", "tag": "ta", "name": "Tamil", "native": "தமிழ்", "native_pro_voices": True, "note": None},
    {"code": "te-IN", "tag": "te", "name": "Telugu", "native": "తెలుగు", "native_pro_voices": True, "note": None},
    {"code": "kn-IN", "tag": "kn", "name": "Kannada", "native": "ಕನ್ನಡ", "native_pro_voices": True, "note": None},
    {"code": "bn-IN", "tag": "bn", "name": "Bengali", "native": "বাংলা", "native_pro_voices": True, "note": None},
    {"code": "as-IN", "tag": "as", "name": "Assamese", "native": "অসমীয়া", "native_pro_voices": True, "note": "Auto-routed via bn-IN for bulbul:v4-pro"},
    {"code": "gu-IN", "tag": "gu", "name": "Gujarati", "native": "ગુજરાતી", "native_pro_voices": True, "note": None},
    {"code": "pa-IN", "tag": "pa", "name": "Punjabi", "native": "ਪੰਜਾਬੀ", "native_pro_voices": True, "note": None},
    {"code": "ml-IN", "tag": "ml", "name": "Malayalam", "native": "മലയാളം", "native_pro_voices": False, "note": "Cross-voice fallback on bulbul:v4-pro"},
    {"code": "od-IN", "tag": "od", "name": "Odia", "native": "ଓଡ଼ିଆ", "native_pro_voices": False, "note": "Cross-voice fallback on bulbul:v4-pro"},
]

PRO_SPEAKERS: Tuple[str, ...] = (
    "aayan_hi_conversational",
    "amit_hi_conversational",
    "ashutosh_hi_conversational",
    "kabir_hi_conversational",
    "kavya_hi_conversational",
    "manan_hi_conversational",
    "rahul_hi_conversational",
    "sumit_hi_conversational",
    "kangkana_as_conversational",
    "mouchumi_as_conversational",
    "arnab_bn_conversation",
    "roopa_bn_conversational",
    "aditi_en_stories",
    "aparna_en_companion",
    "aparna_en_edtech",
    "ashwin_en_sports",
    "ashwin_en_sports_energetic",
    "chandrika_en_stories",
    "dev_en_recovery",
    "dev_en_conversational",
    "deven_en_conversation",
    "ishita_en_customer",
    "ishita_en_medical",
    "ishita_en_numbers",
    "ishita_en_social",
    "ishita_en_stories",
    "kalpit_en_edtech",
    "nachiket_en_ads",
    "neha_en_customer",
    "neha_en_latenight",
    "nupur_en_kids",
    "ojas_en_social",
    "ritu_en_edtech",
    "ritu_en_latenight",
    "ritu_en_medical",
    "ritu_en_reels",
    "rohan_en_recovery",
    "roopa_en_conversational",
    "rustom_en_suspense",
    "sanchita_en_companion",
    "sanchita_en_insurance",
    "sanchita_en_recovery",
    "sanchita_en_market",
    "sanchita_en_social",
    "shabana_en_edtech",
    "shalini_en_companion",
    "shalini_en_customer",
    "shubh_en_narration",
    "shubh_en_numbers",
    "shubh_en_ads",
    "shubh_en_recovery",
    "shubh_en_audiobook",
    "shubh_en_narration_gentle",
    "shubh_en_sports",
    "simran_en_narration",
    "simran_en_automobile",
    "simran_en_conversation",
    "simran_en_customer",
    "simran_en_edtech",
    "simran_en_edtech_bot",
    "simran_en_sales",
    "simran_en_recovery",
    "simran_en_ads",
    "simran_en_therapist",
    "sunny_en_social",
    "varun_en_ads",
    "varun_en_suspense",
    "zarina_en_conversation",
    "ishita_enhi_companion",
    "ishita_enhi_customer",
    "ishita_enhi_customer_expressive",
    "sanchita_enhi_companion",
    "shalini_enhi_companion",
    "shalini_enhi_customer",
    "shubh_enhi_companion",
    "shubh_enhi_ads",
    "shubh_enhi_banking",
    "simran_enhi_companion",
    "simran_enhi_customer",
    "simran_enhi_banking_expressive",
    "sunny_enhi_customer",
    "bhavik_gu_conversation",
    "pooja_gu_conversational",
    "pooja_gu_customer",
    "aditya_hi_conversational",
    "aditya_hi_sales",
    "anand_hi_documentary",
    "anand_hi_news",
    "aparna_hi_customer",
    "aparna_hi_kyc",
    "ashok_hi_character",
    "ashok_hi_news",
    "chhavi_hi_kids",
    "ishita_hi_ads",
    "ishita_hi_edtech",
    "ishita_hi_banking",
    "ishita_hi_ads_informal",
    "ishita_hi_devotional",
    "ishita_hi_numbers",
    "ishita_hi_social",
    "kunal_hi_kids",
    "mahesh_hi_documentary",
    "mani_hi_devotional",
    "mani_hi_conversational",
    "mohit_hi_conversational",
    "nachiket_hi_devotional",
    "priya_hi_recovery",
    "ratan_hi_latenight",
    "ratan_hi_customer_expressive",
    "ratan_hi_documentary",
    "ratan_hi_devotional",
    "ratan_hi_recovery",
    "ratan_hi_social",
    "ratan_hi_sports",
    "ratan_hi_latenight_warm",
    "rehan_hi_social",
    "ritu_hi_customer_utility",
    "ritu_hi_kids",
    "ritu_hi_conversation",
    "ritu_hi_customer",
    "ritu_hi_edtech",
    "ritu_hi_ads_formal",
    "ritu_hi_banking",
    "ritu_hi_ads_informal",
    "ritu_hi_insurance",
    "ritu_hi_edtech_bot",
    "ritu_hi_medical",
    "ritu_hi_sales",
    "ritu_hi_reels",
    "ritu_hi_social",
    "ritu_hi_customer_warm",
    "ritu_hi_social_lively",
    "roopa_hi_companion",
    "roopa_hi_narration",
    "roopa_hi_recovery",
    "roopa_hi_market",
    "roopa_hi_conversational",
    "sanchita_hi_assistant",
    "sanchita_hi_edtech",
    "sanchita_hi_banking",
    "sanchita_hi_feedback",
    "sanchita_hi_ads_formal",
    "sanchita_hi_ads_informal",
    "sanchita_hi_interview",
    "sanchita_hi_romantic",
    "sanchita_hi_market",
    "sanchita_hi_social",
    "sanchita_hi_kyc",
    "sarika_hi_conversation",
    "shalini_hi_companion",
    "shalini_hi_social",
    "shreya_hi_conversational",
    "shreya_hi_news",
    "shruti_hi_edtech",
    "shubh_hi_customer",
    "shubh_hi_ecomm",
    "shubh_hi_stories_mixed",
    "shubh_hi_devotional",
    "shubh_hi_ads",
    "shubh_hi_recovery",
    "shubh_hi_stories_dramatic",
    "simran_hi_assistant",
    "simran_hi_narration",
    "simran_hi_automobile",
    "simran_hi_conversation",
    "simran_hi_news_breaking",
    "simran_hi_social_energetic",
    "simran_hi_social_excited",
    "simran_hi_latenight",
    "simran_hi_news",
    "simran_hi_recovery",
    "simran_hi_sales",
    "suchitra_hi_ecomm",
    "suhani_hi_social",
    "sunny_hi_ads",
    "sunny_hi_reels",
    "tarun_hi_conversational",
    "tarun_hi_sales",
    "chaitra_hi_customer",
    "shilpa_hi_narration",
    "tanya_hi_narration",
    "chaitra_kn_conversation",
    "chaitra_kn_narration",
    "chetan_kn_conversation",
    "suchitra_kn_narration",
    "ishita_mr_conversational",
    "mrunal_mr_narration",
    "neha_mr_narration",
    "nilesh_mr_conversation",
    "ritu_mr_insurance",
    "ritu_mr_narration",
    "rupali_mr_stories",
    "soham_mr_narration",
    "anand_pa_conversation",
    "anand_pa_customer",
    "harpreet_pa_narration",
    "jaspal_pa_banking",
    "gokul_ta_narration",
    "aravind_ta_ads",
    "aravind_ta_suspense",
    "vijay_ta_narration",
    "kavitha_te_conversation",
    "kavitha_te_narration",
    "pooja_te_conversation",
    "tarun_te_narration",
    "amelia_en_conversational",
    "sophia_en_conversational",
    "bimal_bn_suspense",
    "girish_en_documentary",
    "girish_en_devotional",
    "payal_en_edtech",
    "sarang_en_narration",
    "aarti_hi_customer",
    "advait_hi_character",
    "aryaman_hi_ads",
    "chirag_hi_social",
    "girish_hi_devotional",
    "mukul_hi_ads",
    "mukul_hi_suspense",
    "suman_hi_companion",
    "vaibhav_hi_social",
    "vandana_hi_ecomm",
    "vipul_hi_social",
    "mukul_mr_stories",
)

_PRO_SPEAKER_SET = frozenset(PRO_SPEAKERS)
_DICT_ID_RE = re.compile(r"^p_[A-Za-z0-9]{4,}$")
_CODE_FENCE_RE = re.compile(r"```[a-zA-Z0-9_-]*\r?\n.*?```", re.DOTALL)
_COMMENT_RE = re.compile(r"<!--.*?-->", re.DOTALL)
_DOCTYPE_RE = re.compile(r"<!DOCTYPE[^>]*>", re.IGNORECASE)
_SCRIPT_STYLE_RE = re.compile(r"<(script|style)[^>]*>.*?</(script|style)>", re.IGNORECASE | re.DOTALL)
_MD_TABLE_SEP_RE = re.compile(r"^\s*\|?[\s:-]+\|[\s|:-]*$", re.MULTILINE)
_MD_LINK_RE = re.compile(r"\[([^\]]+)\]\(https?://[^)]+\)")
_MD_HEADING_RE = re.compile(r"^#{1,6}\s+", re.MULTILINE)
_MD_BOLD_RE = re.compile(r"\*\*([^*]+)\*\*|__([^_]+)__|`([^`]+)`")
_MD_BULLET_RE = re.compile(r"^\s*[-*•]\s+", re.MULTILINE)
_PAREN_DIR_RE = re.compile(r"\(([A-Za-z][A-Za-z\s]{1,22})\)")
_ANGLE_TAG_RE = re.compile(r"<(/?)([A-Za-z][A-Za-z0-9_-]*)([^>]*)>")
_BRACKET_TAG_RE = re.compile(r"\[(/?)([A-Za-z][A-Za-z\s_-]{0,24})\]")
_POWER_RE = re.compile(r"\b([A-Za-z0-9]+)\^([0-9]+)\b")
_SPACES_RE = re.compile(r"[ \t]+")
_NEWLINES_RE = re.compile(r"\n{3,}")

_EMOTION_ALIASES = {
    "excited": "happy",
    "joy": "happy",
    "joyful": "happy",
    "cheerful": "happy",
    "nervous": "fear",
    "scared": "fear",
    "afraid": "fear",
    "furious": "angry",
    "mad": "angry",
    "soft": "whisper",
    "whispering": "whisper",
    "hushed": "whisper",
    "yell": "shout",
    "scream": "shout",
    "screaming": "shout",
    "shouting": "shout",
    "grief": "sad",
    "crying": "sad",
    "puzzled": "confused",
}

_SOUND_ALIASES = {
    "giggle": "LAUGH",
    "giggles": "LAUGH",
    "chuckle": "LAUGH",
    "chuckles": "LAUGH",
    "laughs": "LAUGH",
    "laughing": "LAUGH",
    "laugh": "LAUGH",
    "sob": "CRY",
    "sobs": "CRY",
    "weep": "CRY",
    "weeps": "CRY",
    "cries": "CRY",
    "cry": "CRY",
    "sighs": "SIGH",
    "sighing": "SIGH",
    "sigh": "SIGH",
    "coughs": "COUGH",
    "coughing": "COUGH",
    "cough": "COUGH",
}

_PAREN_DIRECTIONS = {
    "whispering": ("whisper", False),
    "hushed": ("whisper", False),
    "shouting": ("shout", False),
    "screaming": ("shout", False),
    "crying": ("sad", False),
    "laugh": ("LAUGH", True),
    "laughs": ("LAUGH", True),
    "laughing": ("LAUGH", True),
    "giggle": ("LAUGH", True),
    "giggles": ("LAUGH", True),
    "chuckle": ("LAUGH", True),
    "chuckles": ("LAUGH", True),
    "sob": ("CRY", True),
    "sobs": ("CRY", True),
    "weep": ("CRY", True),
    "weeps": ("CRY", True),
    "cry": ("CRY", True),
    "cries": ("CRY", True),
    "sigh": ("SIGH", True),
    "sighs": ("SIGH", True),
    "sighing": ("SIGH", True),
    "cough": ("COUGH", True),
    "coughs": ("COUGH", True),
    "coughing": ("COUGH", True),
}

_STEM_REPLACEMENTS = (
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
)


@dataclass
class VoiceInfo:
    id: str
    name: str
    lang_tag: str
    style: str


@dataclass
class SanitizedText:
    text: str
    repairs: List[str]
    char_count: int
    has_speakable_text: bool


@dataclass
class TextChunk:
    index: int
    text: str
    emotion: str = "neutral"


@dataclass
class ClippingReport:
    sample_rate: int
    num_channels: int
    duration_sec: float
    peak: float
    rms_db: float
    clipped_samples: int
    clip_pct: float
    raw_peak: float
    raw_clipped_samples: int


@dataclass
class SpeakOptions:
    model: str = "bulbul:v4-pro"
    mode: str = "rest"
    language_code: str = "en-IN"
    speaker: Optional[str] = None
    pace: float = 1.0
    pitch: float = 0.0
    loudness: float = 1.0
    speech_sample_rate: int = 22050
    output_audio_codec: str = "wav"
    dict_id: Optional[str] = None
    pause_sec: float = 0.25
    max_chars: int = 440
    map_aliases: bool = True
    normalize_textbook: bool = True
    carry_emotion: bool = True
    normalize_headroom: bool = True
    headroom_ceiling_dbfs: float = -0.8


@dataclass
class SpeakResult:
    audio: bytes
    mime_type: str
    sanitized_text: str
    repairs: List[str]
    warnings: List[str]
    request_ids: List[str]
    clipping: Optional[ClippingReport]
    total_ms: int
    chunks: int
    retries: int
    headroom_applied: bool


def parse_speaker(speaker_id: str) -> VoiceInfo:
    parts = speaker_id.split("_")
    return VoiceInfo(
        id=speaker_id,
        name=parts[0] if parts else speaker_id,
        lang_tag=parts[1] if len(parts) > 1 else "unknown",
        style="_".join(parts[2:]) if len(parts) > 2 else "general",
    )


def is_valid_pro_speaker(speaker: str) -> bool:
    return speaker in _PRO_SPEAKER_SET


def list_voices(
    language: Optional[str] = None,
    domain: Optional[str] = None,
    query: Optional[str] = None,
) -> List[VoiceInfo]:
    lang_norm = language.lower().replace("-in", "") if language else None
    dom_norm = domain.lower() if domain else None
    q_norm = query.lower() if query else None
    results: List[VoiceInfo] = []
    for spk in PRO_SPEAKERS:
        v = parse_speaker(spk)
        if lang_norm and v.lang_tag != lang_norm:
            if not (lang_norm in ("hi", "en") and v.lang_tag == "enhi"):
                continue
        if dom_norm and dom_norm not in v.style:
            continue
        if q_norm and q_norm not in v.id.lower():
            continue
        results.append(v)
    return results


def recommended_reader(language_code: str) -> str:
    return {
        "en-IN": "shubh_en_audiobook",
        "hi-IN": "shruti_hi_edtech",
        "mr-IN": "mrunal_mr_narration",
        "ta-IN": "gokul_ta_narration",
        "te-IN": "kavitha_te_narration",
        "kn-IN": "suchitra_kn_narration",
        "bn-IN": "arnab_bn_conversation",
        "as-IN": "kangkana_as_conversational",
        "gu-IN": "pooja_gu_conversational",
        "pa-IN": "harpreet_pa_narration",
        "ml-IN": "roopa_hi_narration",
        "od-IN": "roopa_hi_narration",
    }.get(language_code, "shubh_en_audiobook")


def strip_bulbul_tags(text: str) -> str:
    no_angle = _ANGLE_TAG_RE.sub(" ", text)
    no_bracket = _BRACKET_TAG_RE.sub(" ", no_angle)
    return _SPACES_RE.sub(" ", no_bracket).strip()


def sanitize_for_bulbul(
    raw_text: str,
    *,
    map_aliases: bool = True,
    normalize_textbook: bool = True,
    strip_all_tags: bool = False,
) -> SanitizedText:
    repairs: List[str] = []
    text = raw_text

    # 1. Zero-width characters
    cleaned_zw = "".join(c for c in text if c not in ("\u200b", "\u200c", "\u200d", "\ufeff"))
    if cleaned_zw != text:
        repairs.append("Removed zero-width Unicode characters")
        text = cleaned_zw

    # 2. Comments, DOCTYPE, script/style
    before = text
    text = _COMMENT_RE.sub(" ", text)
    text = _DOCTYPE_RE.sub(" ", text)
    text = _SCRIPT_STYLE_RE.sub(" ", text)
    if text != before:
        repairs.append("Removed HTML comments/DOCTYPE/<script>/<style> blocks")

    # 3. Fenced code blocks
    before = text
    text = _CODE_FENCE_RE.sub(" (code example omitted for audio) ", text)
    if text != before:
        repairs.append("Replaced Markdown code fences with spoken placeholder")

    # 4. Markdown cleanup (only replace '|' on table rows with >=2 pipes)
    before = text
    text = _MD_TABLE_SEP_RE.sub("", text)
    text = "\n".join(line.replace("|", ", ") if line.count("|") >= 2 else line for line in text.splitlines())
    text = _MD_LINK_RE.sub(r"\1", text)
    text = _MD_HEADING_RE.sub("", text)
    text = _MD_BOLD_RE.sub(lambda m: m.group(1) or m.group(2) or m.group(3) or "", text)
    text = _MD_BULLET_RE.sub("", text)
    if text != before:
        repairs.append("Stripped Markdown formatting")

    # 5. Unambiguous parenthetical stage directions
    if not strip_all_tags and map_aliases:
        def _replace_paren(m: re.Match[str]) -> str:
            key = m.group(1).strip().lower()
            entry = _PAREN_DIRECTIONS.get(key)
            if not entry:
                return m.group(0)
            target, is_sound = entry
            if is_sound:
                repairs.append(f"Mapped {m.group(0)} -> [{target}]")
                return f"[{target}]"
            repairs.append(f"Mapped {m.group(0)} -> <{target}>")
            return f"<{target}>"

        text = _PAREN_DIR_RE.sub(_replace_paren, text)

    # 6. Angle-bracket tags
    def _replace_angle(m: re.Match[str]) -> str:
        full, slash, name, attrs = m.group(0), m.group(1), m.group(2).lower(), m.group(3).strip()
        is_close = slash == "/"
        if strip_all_tags:
            repairs.append(f"Stripped tag {full}")
            return " "
        if not attrs and name in VALID_EMOTION_TAGS:
            return f"</{name}>" if is_close else f"<{name}>"
        if not attrs and map_aliases:
            if name in _EMOTION_ALIASES:
                emo = _EMOTION_ALIASES[name]
                mapped = f"</{emo}>" if is_close else f"<{emo}>"
                repairs.append(f"Mapped {full} -> {mapped}")
                return mapped
            if not is_close and name in _SOUND_ALIASES:
                snd = _SOUND_ALIASES[name]
                repairs.append(f"Mapped {full} -> [{snd}]")
                return f"[{snd}]"
        repairs.append(f"Removed unsupported HTML/SSML/tag {full}")
        return " "

    text = _ANGLE_TAG_RE.sub(_replace_angle, text)

    # 7. Bracket sound tags
    def _replace_bracket(m: re.Match[str]) -> str:
        full, slash, token = m.group(0), m.group(1), m.group(2).strip()
        upper, lower = token.upper(), token.lower()
        if strip_all_tags:
            repairs.append(f"Stripped sound tag {full}")
            return " "
        if slash == "/":
            repairs.append(f"Removed illegal closing sound tag {full}")
            return " "
        if upper in VALID_SOUND_TAGS:
            return f"[{upper}]"
        if map_aliases and lower in _SOUND_ALIASES:
            snd = _SOUND_ALIASES[lower]
            repairs.append(f"Mapped {full} -> [{snd}]")
            return f"[{snd}]"
        repairs.append(f"Removed unsupported bracket tag {full}")
        return " "

    text = _BRACKET_TAG_RE.sub(_replace_bracket, text)

    # 8. Math HTML entities before STEM normalization
    before = text
    text = text.replace("&deg;", "°").replace("&le;", "≤").replace("&ge;", "≥")
    if text != before:
        repairs.append("Decoded HTML math entities (&deg;/&le;/&ge;)")

    # 9. STEM symbol normalization
    if normalize_textbook:
        before = text
        for sym, spoken in _STEM_REPLACEMENTS:
            if sym in text:
                text = text.replace(sym, spoken)
        text = _POWER_RE.sub(
            lambda m: f"{m.group(1)} squared"
            if m.group(2) == "2"
            else (f"{m.group(1)} cubed" if m.group(2) == "3" else f"{m.group(1)} to the power {m.group(2)}"),
            text,
        )
        if text != before:
            repairs.append("Normalized textbook math/science symbols for speech")

    # 10. Remaining HTML entities (after tag stripping)
    before = text
    text = text.replace("&amp;", " and ").replace("&nbsp;", " ")
    text = html.unescape(text)
    if text != before:
        repairs.append("Decoded HTML entities for natural speech")

    # 11. Whitespace normalization
    text = text.replace("\r\n", "\n")
    text = _SPACES_RE.sub(" ", text)
    text = "\n".join(line.strip() for line in text.splitlines())
    text = _NEWLINES_RE.sub("\n\n", text).strip()

    speakable = strip_bulbul_tags(text)
    return SanitizedText(
        text=text,
        repairs=repairs,
        char_count=len(text),
        has_speakable_text=any(ch.isalnum() for ch in speakable),
    )


def chunk_text(text: str, *, max_chars: int = 440, carry_emotion: bool = True) -> List[TextChunk]:
    """Unicode-safe Indic sentence/clause splitter (`<= max_chars`) with emotion carry-over."""
    cap = max(80, min(480, max_chars))
    sentence_re = re.compile(r"[^.!?।॥\n]+[.!?।॥\n]*")
    units: List[str] = []
    for seg in sentence_re.findall(text):
        seg = seg.strip()
        if not seg:
            continue
        if len(seg) <= cap:
            units.append(seg)
        else:
            words = seg.split()
            buf = ""
            for w in words:
                if len(w) > cap:
                    if buf:
                        units.append(buf)
                        buf = ""
                    for i in range(0, len(w), cap):
                        units.append(w[i : i + cap])
                elif not buf:
                    buf = w
                elif len(buf) + 1 + len(w) <= cap:
                    buf += " " + w
                else:
                    units.append(buf)
                    buf = w
            if buf:
                units.append(buf)

    chunks: List[TextChunk] = []
    buf = ""
    active_emotion: Optional[str] = None
    open_tag_re = re.compile(r"<(/?)([a-z]+)>")

    def _flush(raw: str, emo: Optional[str]) -> None:
        cleaned = raw.strip()
        if not cleaned:
            return
        chunks.append(TextChunk(index=len(chunks), text=cleaned, emotion=emo or "neutral"))

    for unit in units:
        prefix = f"<{active_emotion}>" if (carry_emotion and not buf and active_emotion and not unit.startswith(f"<{active_emotion}>")) else ""
        candidate = f"{buf} {unit}".strip() if buf else f"{prefix}{unit}"
        if buf and len(candidate) > cap:
            _flush(buf, active_emotion)
            prefix = f"<{active_emotion}>" if (carry_emotion and active_emotion and not unit.startswith(f"<{active_emotion}>")) else ""
            buf = f"{prefix}{unit}"
        else:
            buf = candidate

        for m in open_tag_re.finditer(unit):
            is_close, tag = m.group(1) == "/", m.group(2)
            if tag in VALID_EMOTION_TAGS:
                if is_close:
                    if active_emotion == tag:
                        active_emotion = None
                else:
                    active_emotion = tag

    if buf:
        _flush(buf, active_emotion)
    return chunks


def _parse_wav(buf: bytes) -> Tuple[int, int, int, bytes]:
    with wave.open(io.BytesIO(buf), "rb") as wf:
        ch = wf.getnchannels()
        sr = wf.getframerate()
        bps = wf.getsampwidth() * 8
        pcm = wf.readframes(wf.getnframes())
    if bps != 16:
        raise ValueError(f"Unsupported WAV bit depth {bps}; only 16-bit PCM is supported")
    return sr, ch, bps, pcm


def inspect_wav_clipping(buf: bytes) -> ClippingReport:
    sr, ch, bps, pcm = _parse_wav(buf)
    count = len(pcm) // 2
    samples = struct.unpack(f"<{count}h", pcm[: count * 2]) if count else ()
    max_abs = 0
    clipped = 0
    sum_sq = 0.0
    for s in samples:
        a = abs(s)
        if a > max_abs:
            max_abs = a
        if a >= 32760:
            clipped += 1
        norm = a / 32768.0
        sum_sq += norm * norm
    rms = math.sqrt(sum_sq / max(1, count))
    rms_db = round(20.0 * math.log10(rms), 2) if rms > 1e-6 else -60.0
    peak = round(max_abs / 32768.0, 4)
    bps_sec = max(1, sr * max(1, ch) * (bps // 8))
    dur = round(len(pcm) / bps_sec, 2)
    return ClippingReport(
        sample_rate=sr,
        num_channels=ch,
        duration_sec=dur,
        peak=peak,
        rms_db=rms_db,
        clipped_samples=clipped,
        clip_pct=round((clipped / max(1, count)) * 100.0, 3),
        raw_peak=peak,
        raw_clipped_samples=clipped,
    )


def apply_headroom_ceiling(buf: bytes, ceiling_dbfs: float = -0.8) -> Tuple[bytes, bool]:
    """Uniformly scale peaks down to `ceiling_dbfs` to protect downstream playback.
    Does not reconstruct waveforms already flat-topped by upstream synthesis."""
    sr, ch, bps, pcm = _parse_wav(buf)
    count = len(pcm) // 2
    samples = struct.unpack(f"<{count}h", pcm[: count * 2]) if count else ()
    ceiling_lin = 10.0 ** (min(-0.1, ceiling_dbfs) / 20.0)
    max_abs = max((abs(s) / 32768.0 for s in samples), default=0.0)
    if max_abs <= ceiling_lin or max_abs <= 1e-6:
        return buf, False
    gain = ceiling_lin / max_abs
    scaled = [max(-32767, min(32767, round(s * gain))) for s in samples]
    out_io = io.BytesIO()
    with wave.open(out_io, "wb") as wf:
        wf.setnchannels(ch)
        wf.setsampwidth(bps // 8)
        wf.setframerate(sr)
        wf.writeframes(struct.pack(f"<{len(scaled)}h", *scaled))
    return out_io.getvalue(), True


def stitch_wav_buffers(chunks: Sequence[bytes], pause_sec: float = 0.25) -> bytes:
    if not chunks:
        raise ValueError("No WAV chunks to stitch")
    if len(chunks) == 1:
        _parse_wav(chunks[0])
        return chunks[0]
    parsed = [_parse_wav(c) for c in chunks]
    sr0, ch0, bps0, _ = parsed[0]
    for idx, (sr, ch, bps, _) in enumerate(parsed[1:], start=1):
        if sr != sr0 or ch != ch0 or bps != bps0:
            raise ValueError(f"WAV format mismatch at chunk {idx}: {sr}Hz/{ch}ch vs {sr0}Hz/{ch0}ch")
    block_align = ch0 * (bps0 // 8)
    silence = b"\x00" * (int(sr0 * max(0.0, pause_sec)) * block_align)
    out_io = io.BytesIO()
    with wave.open(out_io, "wb") as wf:
        wf.setnchannels(ch0)
        wf.setsampwidth(bps0 // 8)
        wf.setframerate(sr0)
        for idx, (_, _, _, pcm) in enumerate(parsed):
            wf.writeframes(pcm)
            if idx + 1 < len(parsed) and silence:
                wf.writeframes(silence)
    return out_io.getvalue()


class BulbulSafeClient:
    """Async guarded client enforcing Semaphore(4), retry backoff, and verified API guards."""

    def __init__(
        self,
        api_key: Optional[str] = None,
        *,
        base_url: str = DEFAULT_BASE_URL,
        max_in_flight: int = 4,
        max_retries: int = 3,
        timeout: float = 90.0,
        max_safe_loudness: float = 1.5,
        clamp_loudness: bool = True,
    ) -> None:
        self.api_key = (api_key or os.environ.get("SARVAM_API_KEY") or "").strip()
        if not self.api_key:
            raise ValueError("Missing SARVAM_API_KEY")
        self.base_url = base_url.rstrip("/")
        self.max_in_flight = max(1, max_in_flight)
        self.max_retries = max_retries
        self.timeout = timeout
        self.max_safe_loudness = max_safe_loudness
        self.clamp_loudness = clamp_loudness
        self._sem = asyncio.Semaphore(self.max_in_flight)

    def prepare_request(self, text: str, opts: SpeakOptions) -> Tuple[Dict[str, object], List[str]]:
        guards: List[str] = []
        lang = opts.language_code
        speaker = (opts.speaker or "").strip() or recommended_reader(lang)
        sr = opts.speech_sample_rate
        codec = opts.output_audio_codec.lower()
        loudness = opts.loudness

        if opts.model == "bulbul:v4-pro":
            if lang == "as-IN":
                guards.append("Assamese 'as-IN' returns 400 on bulbul:v4-pro; routed via 'bn-IN'")
                lang = "bn-IN"
            if not is_valid_pro_speaker(speaker):
                fallback = recommended_reader(opts.language_code)
                guards.append(f"Unsupported Pro speaker '{speaker}' replaced with '{fallback}'")
                speaker = fallback

        valid_rest = (8000, 16000, 22050, 24000, 32000, 44100, 48000)
        valid_stream = (8000, 16000, 22050, 24000)
        valid_opus = (8000, 12000, 16000, 24000, 48000)

        if opts.mode == "stream" and sr not in valid_stream:
            guards.append(f"HTTP stream caps sample rate at 24000 Hz (clamped from {sr})")
            sr = 24000
        elif opts.mode != "stream" and sr not in valid_rest:
            guards.append(f"Invalid REST sample rate {sr}; reset to 22050 Hz")
            sr = 22050

        if codec == "opus" and sr not in valid_opus:
            guards.append(f"OPUS fails at {sr} Hz; upgraded sample rate to 24000 Hz")
            sr = 24000

        if self.clamp_loudness and loudness > self.max_safe_loudness:
            guards.append(f"Loudness {loudness:.2f} clamped to {self.max_safe_loudness:.2f} to prevent verified PCM clipping")
            loudness = self.max_safe_loudness

        dict_id: Optional[str] = None
        if opts.dict_id and opts.dict_id.strip():
            d = opts.dict_id.strip()
            if _DICT_ID_RE.match(d):
                dict_id = d
            else:
                guards.append(f"Dropped malformed dict_id '{d}' (must match ^p_[A-Za-z0-9]{{4,}}$)")

        payload: Dict[str, object] = {
            "text": text,
            "language_code": lang,
            "model": opts.model,
            "speaker": speaker,
            "pace": max(0.5, min(2.0, opts.pace)),
            "pitch": max(-0.5, min(0.5, opts.pitch)),
            "loudness": max(0.1, min(2.5, loudness)),
            "speech_sample_rate": sr,
            "output_audio_codec": codec,
        }
        if dict_id:
            payload["dict_id"] = dict_id
        return payload, guards

    def _post_json_sync(self, url: str, payload: Dict[str, object]) -> Tuple[int, Dict[str, str], str]:
        data = json.dumps(payload).encode("utf-8")
        req = urllib.request.Request(
            url,
            data=data,
            headers={
                "api-subscription-key": self.api_key,
                "Content-Type": "application/json",
            },
            method="POST",
        )
        try:
            with urllib.request.urlopen(req, timeout=self.timeout) as resp:
                hdrs = {k.lower(): v for k, v in resp.headers.items()}
                return resp.status, hdrs, resp.read().decode("utf-8", errors="replace")
        except urllib.error.HTTPError as err:
            hdrs = {k.lower(): v for k, v in err.headers.items()}
            return err.code, hdrs, err.read().decode("utf-8", errors="replace")

    async def _synthesize_chunk(
        self,
        text: str,
        opts: SpeakOptions,
    ) -> Tuple[bytes, Optional[str], List[str], List[str], int]:
        payload, guards = self.prepare_request(text, opts)
        url = f"{self.base_url}/text-to-speech"
        async with self._sem:
            for attempt in range(self.max_retries + 1):
                try:
                    status, hdrs, body = await asyncio.to_thread(self._post_json_sync, url, payload)
                except (urllib.error.URLError, TimeoutError, OSError):
                    if attempt < self.max_retries:
                        await asyncio.sleep(0.75 * (2**attempt))
                        continue
                    raise
                if status in (429, 503, 504) and attempt < self.max_retries:
                    ra = hdrs.get("retry-after", "")
                    wait_s = min(10, int(ra)) if ra.isdigit() else 0.75 * (2**attempt)
                    await asyncio.sleep(wait_s)
                    continue
                if status >= 400:
                    raise RuntimeError(f"HTTP {status}: {body[:260]}")
                parsed = json.loads(body)
                audio_b64 = (parsed.get("audios") or [""])[0]
                wav_bytes = base64.b64decode(audio_b64)
                rid = parsed.get("request_id") or hdrs.get("x-request-id")
                warnings = parsed.get("warnings") or []
                return wav_bytes, rid, list(warnings), guards, attempt
        raise RuntimeError("HTTP 503: exhausted retries")

    async def speak(self, long_text: str, opts: Optional[SpeakOptions] = None) -> SpeakResult:
        opts = opts or SpeakOptions()
        t0 = time.monotonic()
        sanitized = sanitize_for_bulbul(
            long_text,
            map_aliases=opts.map_aliases,
            normalize_textbook=opts.normalize_textbook,
        )
        if not sanitized.text or not sanitized.has_speakable_text:
            raise ValueError("Input text is empty after sanitization")

        chunks = chunk_text(sanitized.text, max_chars=opts.max_chars, carry_emotion=opts.carry_emotion)
        repairs = list(sanitized.repairs)
        codec = opts.output_audio_codec.lower()
        effective_opts = opts
        if len(chunks) > 1 and codec != "wav":
            repairs.append("Multi-chunk synthesis switched to WAV for clean PCM stitching")
            codec = "wav"
            effective_opts = SpeakOptions(**{**opts.__dict__, "output_audio_codec": "wav", "mode": "rest"})

        results = await asyncio.gather(*(self._synthesize_chunk(ch.text, effective_opts) for ch in chunks))
        audio_parts: List[bytes] = []
        request_ids: List[str] = []
        warnings: List[str] = []
        retries = 0
        for wav_bytes, rid, warns, guards, att in results:
            audio_parts.append(wav_bytes)
            if rid:
                request_ids.append(rid)
            warnings.extend(warns)
            for g in guards:
                if g not in repairs:
                    repairs.append(g)
            retries += att

        audio = stitch_wav_buffers(audio_parts, effective_opts.pause_sec) if codec == "wav" else b"".join(audio_parts)
        raw_clipping = inspect_wav_clipping(audio) if codec == "wav" else None
        headroom_applied = False
        if codec == "wav" and effective_opts.normalize_headroom:
            scaled, applied = apply_headroom_ceiling(audio, effective_opts.headroom_ceiling_dbfs)
            if applied:
                headroom_applied = True
                raw_clipped = raw_clipping.clipped_samples if raw_clipping else 0
                repairs.append(
                    f"Applied {effective_opts.headroom_ceiling_dbfs:.1f} dBFS output headroom ceiling (raw source clipped samples: {raw_clipped})"
                )
                audio = scaled

        clipping = raw_clipping
        if codec == "wav" and headroom_applied:
            post = inspect_wav_clipping(audio)
            if raw_clipping:
                post.raw_peak = raw_clipping.peak
                post.raw_clipped_samples = raw_clipping.clipped_samples
            clipping = post

        mime = {"mp3": "audio/mpeg", "flac": "audio/flac", "aac": "audio/aac", "opus": "audio/opus"}.get(
            codec, "audio/wav"
        )
        return SpeakResult(
            audio=audio,
            mime_type=mime,
            sanitized_text=sanitized.text,
            repairs=repairs,
            warnings=warnings,
            request_ids=request_ids,
            clipping=clipping,
            total_ms=int((time.monotonic() - t0) * 1000),
            chunks=len(chunks),
            retries=retries,
            headroom_applied=headroom_applied,
        )
