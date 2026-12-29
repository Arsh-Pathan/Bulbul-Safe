"""Stdlib-only Python SDK and evaluation helpers for Sarvam AI bulbul:v4-pro TTS.

Matches the Rust `bulbul-safe` v0.4.1 core using only the Python standard library:
- 224 verified Pro speaker IDs across English + 11 Indian languages
- Entity-before-strip HTML/SSML/Markdown sanitizer (preserves math `<`/`>`, `||`, `[sic]`)
- Language-aware Indian numbering, INR currency, DD/MM/YYYY date, OTP, URL, and danda normalizer
- Unicode-safe sentence/clause/token chunker with tag-reserve, abbreviation guards, and tag stack
- `/text-to-speech/stream` incremental streaming (`synthesize_stream_with_callback`) and persistent HTTP/HTTPS connection pooling
- AIMD adaptive concurrency limiter, shared cooldown outside slot, RFC 9110 Retry-After,
  3-state circuit breaker, and sibling task cancellation on error
- Pure-stdlib ungated K-weighted LUFS estimate and Hann crossfade stitching (full BS.1770-4 gated LUFS, 4x dBTP, edge-silence trim, zero-crossing alignment, and TPDF dither run in Rust)
- Wagner-Fischer WER/CER and Modified Z-score duration anomaly checks
"""

from __future__ import annotations

import asyncio
import base64
import email.utils
import html
import http.client
import io
import json
import math
import os
import random
import re
import struct
import threading
import time
import urllib.parse
import wave
from collections import deque
from dataclasses import dataclass, field
from typing import Callable, Deque, Dict, List, Optional, Sequence, Tuple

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

_HTML_SSML_TAGS = frozenset({
    "b", "i", "u", "s", "em", "strong", "small", "sub", "sup", "p", "br", "hr", "div", "span",
    "h1", "h2", "h3", "h4", "h5", "h6", "a", "img", "ul", "ol", "li", "dl", "dt", "dd", "table",
    "thead", "tbody", "tfoot", "tr", "th", "td", "code", "pre", "blockquote", "section", "article",
    "header", "footer", "nav", "main", "aside", "figure", "figcaption", "script", "style", "meta",
    "link", "head", "body", "html", "title", "label", "input", "button", "select", "option",
    "textarea", "form", "mark", "kbd", "samp", "var", "abbr", "cite", "q", "del", "ins",
    "speak", "break", "prosody", "emphasis", "say-as", "audio", "phoneme", "voice", "mstts",
    "lexicon", "lookup", "amazon",
})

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
    {"code": "ml-IN", "tag": "ml", "name": "Malayalam", "native": "മലയാളം", "native_pro_voices": False, "note": "Hindi fallback roopa_hi_narration"},
    {"code": "od-IN", "tag": "od", "name": "Odia", "native": "ଓଡ଼ିଆ", "native_pro_voices": False, "note": "Hindi fallback roopa_hi_narration"},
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
_CODE_FENCE_RE = re.compile(r"```[a-zA-Z0-9_-]*\r?\n.*?```|```[^`\n]+```", re.DOTALL)
_COMMENT_RE = re.compile(r"<!--.*?-->", re.DOTALL)
_DOCTYPE_RE = re.compile(r"<!DOCTYPE[^>]*>", re.IGNORECASE)
_SCRIPT_STYLE_RE = re.compile(r"<(script|style)(?:\s[^>]*)?>.*?(?:</(?:script|style)>|$)", re.IGNORECASE | re.DOTALL)
_MD_TABLE_SEP_RE = re.compile(r"^[ \t]*(?:\|[ \t:-]+\|[ \t:|-]*|[:-][ \t:-]*\|[ \t:|-]*)$", re.MULTILINE)
_MD_IMAGE_RE = re.compile(r"!\[([^\]]*)\]\([^)]+\)")
_MD_LINK_RE = re.compile(r"\[([^\]]+)\]\([^)]+\)")
_MD_HEADING_RE = re.compile(r"^#{1,6}\s+", re.MULTILINE)
_MD_BLOCKQUOTE_RE = re.compile(r"^>\s+", re.MULTILINE)
_MD_BOLD_RE = re.compile(r"\*\*([^*]+)\*\*|~~([^~]+)~~|`([^`]+)`")
_MD_DUNDER_BOLD_RE = re.compile(r"(^|[^\w_])__([^_\n]*\s[^_\n]*|[^_\n]{2,})__([^\w_]|$)")
_MD_ITALIC_RE = re.compile(r"(^|[^\w*])\*([^\s*](?:[^*\n]*[^\s*])?)\*([^\w*]|$)")
_MD_BULLET_RE = re.compile(r"^\s*[-*•]\s+", re.MULTILINE)
_PAREN_DIR_RE = re.compile(r"\(([A-Za-z][A-Za-z\s]{1,22})\)")
_ANGLE_TAG_RE = re.compile(r"<(/?)([A-Za-z][A-Za-z0-9_:-]*)([^>]*)>")
_VALID_ANGLE_RE = re.compile(r"</?(?:happy|sad|angry|fear|confused|lust|whisper|shout)>", re.IGNORECASE)
_VALID_BRACKET_RE = re.compile(r"\[(?:LAUGH|CRY|SIGH|COUGH)\]", re.IGNORECASE)
_BRACKET_TAG_RE = re.compile(r"\[(/?)([A-Za-z0-9][A-Za-z0-9\s_-]{0,24})\]")
_POWER_RE = re.compile(r"([A-Za-z0-9]+)\^(-?[A-Za-z0-9]+)")
_SPACES_RE = re.compile(r"[ \t]+")
_NEWLINES_RE = re.compile(r"\n{3,}")
_VALID_BULBUL_TAG_SRC = r"</?(?:happy|sad|angry|fear|confused|lust|whisper|shout)>|\[(?:LAUGH|CRY|SIGH|COUGH)\]"
_EMBEDDED_TAG_RE = re.compile(_VALID_BULBUL_TAG_SRC)
_TOKEN_RE = re.compile(rf"{_VALID_BULBUL_TAG_SRC}|\S+")

_URL_RE = re.compile(r"""https?://([A-Za-z0-9.-]+)(?::\d+)?(?:[/?#][^\s)"'<>]*)?""")
_EMAIL_RE = re.compile(r"\b([A-Za-z0-9._%+-]+)@([A-Za-z0-9.-]+\.[A-Za-z]{2,})\b")
_OTP_RE = re.compile(r"(?i)\b(OTP|PIN|code)\s*(is\s+)?(?::|-)?\s*([0-9]{4,8})\b")
_IFSC_RE = re.compile(r"(?i)\b(IFSC(?:\s*code)?)\s*(is\s+)?(?::|-)?\s*([A-Z]{4}0[A-Z0-9]{6})\b")
_CURRENCY_RE = re.compile(r"(?i)(?:₹\s*|\bRs\.\s*|\bRs\s+|\bINR\s+)([0-9]+(?:,[0-9]+)*(?:\.[0-9]+)?)(?:\s*(Cr|crore|crores|L|lakh|lakhs|K)\b)?")
_DATE_RE = re.compile(r"\b([0-9]{1,2})[/-]([0-9]{1,2})[/-]([0-9]{4})\b")
_PERCENT_RE = re.compile(r"([0-9]+(?:\.[0-9]+)?)\s*%")
_ABBREV_RE = re.compile(r"\b(Dr|Mr|Mrs|Ms|Prof)\.(?:(\s+)|([!?]|$))|(\bkm/hr\b|\bmg/dl\b|\be\.g\.|\bi\.e\.)")
_REPEATED_PUNCT_RE = re.compile(r"([!?।]){2,}|[!?]{2,}")

_EMOTION_ALIASES = {
    "excited": "happy", "joy": "happy", "joyful": "happy", "cheerful": "happy",
    "nervous": "fear", "scared": "fear", "afraid": "fear", "furious": "angry",
    "mad": "angry", "soft": "whisper", "whispering": "whisper", "hushed": "whisper",
    "yell": "shout", "scream": "shout", "screaming": "shout", "shouting": "shout",
    "grief": "sad", "crying": "sad", "puzzled": "confused",
}
_SOUND_ALIASES = {
    "giggle": "LAUGH", "giggles": "LAUGH", "chuckle": "LAUGH", "chuckles": "LAUGH",
    "laughs": "LAUGH", "laughing": "LAUGH", "laugh": "LAUGH",
    "sob": "CRY", "sobs": "CRY", "weep": "CRY", "weeps": "CRY", "cries": "CRY", "cry": "CRY",
    "sighs": "SIGH", "sighing": "SIGH", "sigh": "SIGH",
    "coughs": "COUGH", "coughing": "COUGH", "cough": "COUGH",
}
_PAREN_DIRECTIONS = {
    "whispering": ("whisper", False), "hushed": ("whisper", False),
    "shouting": ("shout", False), "screaming": ("shout", False), "crying": ("sad", False),
    "laugh": ("LAUGH", True), "laughs": ("LAUGH", True), "laughing": ("LAUGH", True),
    "giggle": ("LAUGH", True), "giggles": ("LAUGH", True), "chuckle": ("LAUGH", True), "chuckles": ("LAUGH", True),
    "sob": ("CRY", True), "sobs": ("CRY", True), "weep": ("CRY", True), "weeps": ("CRY", True), "cry": ("CRY", True), "cries": ("CRY", True),
    "sigh": ("SIGH", True), "sighs": ("SIGH", True), "sighing": ("SIGH", True),
    "cough": ("COUGH", True), "coughs": ("COUGH", True), "coughing": ("COUGH", True),
}
_ABBREV_WORDS = frozenset({
    "dr", "mr", "mrs", "ms", "prof", "rs", "st", "fig", "no", "vs", "jr", "sr",
    "e.g", "i.e", "etc", "vol", "ch", "sec", "approx",
})
_PROSE_BRACKETS = frozenset({"sic", "note", "ref", "refs", "citation needed", "ed", "eds", "sic.", "a", "b", "c", "d"})
_VOCAL_BRACKETS = frozenset({
    "yawn", "yawns", "yawning", "sneeze", "sneezes", "sneezing", "cough",
    "applause", "clapping", "music", "pause", "silence", "beat", "gasp",
    "gasps", "snort", "chuckle", "giggle", "groan", "grunt", "cheering",
    "laughter", "whisper", "whispering", "shout", "shouting", "inhale",
    "exhale", "clear throat", "clears throat", "snicker", "hmm", "sfx", "bgm",
})
_STEM_REPLACEMENTS = (
    ("≤", " less than or equal to "), ("≥", " greater than or equal to "),
    ("≠", " not equal to "), ("≈", " approximately equal to "),
    ("±", " plus or minus "), ("×", " times "), ("÷", " divided by "),
    ("→", " gives "), ("⇒", " implies "), ("²", " squared "), ("³", " cubed "),
    ("√", " square root of "), ("∞", " infinity "),
    ("°C", " degrees Celsius "), ("°F", " degrees Fahrenheit "),
)
_STEM_HI_REPLACEMENTS = (
    ("≤", " छोटा या बराबर "), ("≥", " बड़ा या बराबर "),
    ("≠", " बराबर नहीं "), ("≈", " लगभग "),
    ("±", " प्लस या माइनस "), ("×", " गुना "), ("÷", " भाग "),
    ("°C", " डिग्री सेल्सियस "), ("°F", " डिग्री फ़ारेनहाइट "),
)
_LANG_MAP = {
    "english": "en", "hindi": "hi", "hinglish": "enhi", "marathi": "mr",
    "tamil": "ta", "telugu": "te", "kannada": "kn", "bengali": "bn",
    "bangla": "bn", "gujarati": "gu", "punjabi": "pa", "assamese": "as",
}
_ONES = (
    "", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen",
    "seventeen", "eighteen", "nineteen",
)
_TENS = ("", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety")
_MONTHS = ("January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December")


class BulbulError(RuntimeError):
    """Base error raised by bulbul-safe."""


class BulbulAPIError(BulbulError):
    def __init__(self, status: int, message: str) -> None:
        super().__init__(f"HTTP {status}: {message}")
        self.status = status
        self.message = message


class CircuitOpenError(BulbulError):
    def __init__(self, retry_after_ms: int) -> None:
        super().__init__(f"Circuit breaker open; retry after {retry_after_ms} ms")
        self.retry_after_ms = retry_after_ms


@dataclass
class VoiceInfo:
    id: str
    name: str
    lang_tag: str
    style: str
    routed_via: Optional[str] = None


@dataclass
class SanitizeEvent:
    rule_id: str
    count: int
    sample: str


@dataclass
class SanitizedText:
    text: str
    events: List[SanitizeEvent]
    repairs: List[str]
    char_count: int
    has_speakable_text: bool


@dataclass
class TextChunk:
    index: int
    text: str
    chars: int
    emotion: str = "neutral"
    boundary: str = "sentence"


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
    lufs: float = -70.0


@dataclass
class WerCerMetrics:
    ref_words: int
    hyp_words: int
    word_errors: int
    wer: float
    ref_chars: int
    char_errors: int
    cer: float


@dataclass
class DurationAnomaly:
    speakable_chars: int
    duration_ms: float
    ms_per_char_adj: float
    modified_z: float
    status: str
    flagged: bool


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
    output_audio_bitrate: Optional[str] = None
    dict_id: Optional[str] = None
    pause_sec: float = 0.0
    pause_override_sec: Optional[float] = None
    max_chars: int = 440
    map_aliases: bool = True
    normalize_textbook: bool = True
    normalize_indic: bool = True
    carry_emotion: bool = True
    use_crossfade: bool = True
    target_lufs: Optional[float] = None
    normalize_headroom: bool = True
    headroom_ceiling_dbfs: float = -0.8
    enable_preprocessing: Optional[bool] = None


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
    aimd_final_limit: int = 4
    circuit_state: str = "closed"


def _push_event(events: List[SanitizeEvent], rule_id: str, sample: str, count: int = 1) -> None:
    for ev in events:
        if ev.rule_id == rule_id:
            ev.count += count
            return
    events.append(SanitizeEvent(rule_id=rule_id, count=count, sample=sample))


def number_to_indian_words(n: int) -> str:
    def _below_100(v: int) -> str:
        if v < 20:
            return _ONES[v]
        t, o = _TENS[v // 10], v % 10
        return t if o == 0 else f"{t}-{_ONES[o]}"

    def _below_1000(v: int) -> str:
        h, r = v // 100, v % 100
        if h == 0:
            return _below_100(r)
        return f"{_below_100(h)} hundred" if r == 0 else f"{_below_100(h)} hundred {_below_100(r)}"

    if n == 0:
        return "zero"
    if n > 999_99_99_999:
        return str(n)
    parts: List[str] = []
    crore = n // 1_00_00_000
    lakh = (n % 1_00_00_000) // 1_00_000
    thousand = (n % 1_00_000) // 1_000
    rest = n % 1_000
    if crore:
        parts.append(f"{number_to_indian_words(crore)} crore")
    if lakh:
        parts.append(f"{_below_100(lakh)} lakh")
    if thousand:
        parts.append(f"{_below_100(thousand)} thousand")
    if rest:
        parts.append(_below_1000(rest))
    return " ".join(parts)


def _ordinal_day(d: int) -> str:
    if 11 <= (d % 100) <= 13:
        return f"{d}th"
    return f"{d}{ {1: 'st', 2: 'nd', 3: 'rd'}.get(d % 10, 'th') }"


def _is_danda_script(ch: str) -> bool:
    cp = ord(ch)
    return (
        (0x0900 <= cp <= 0x097F)
        or (0x0980 <= cp <= 0x09FF)
        or (0x0A00 <= cp <= 0x0A7F)
        or (0x0B00 <= cp <= 0x0B7F)
    )


def _classify_norm_lang(language_code: Optional[str]) -> str:
    if not language_code:
        return "en"
    lc = language_code.strip().lower()
    if not lc or lc.startswith("en"):
        return "en"
    if lc.startswith("hi"):
        return "hi"
    return "other"


def normalize_indic_text(text: str, language_code: Optional[str] = None) -> Tuple[str, List[SanitizeEvent]]:
    lang = _classify_norm_lang(language_code)
    events: List[SanitizeEvent] = []
    masks: List[str] = []

    def _mask(m: re.Match[str]) -> str:
        idx = len(masks)
        masks.append(m.group(0))
        return f"\uE000{idx}\uE001"

    out = _VALID_ANGLE_RE.sub(_mask, text)
    out = _VALID_BRACKET_RE.sub(_mask, out)

    before = out
    out = out.replace("\u2018", "'").replace("\u2019", "'").replace("\u201C", '"').replace("\u201D", '"')
    if out != before:
        _push_event(events, "normalize_smart_quotes", "smart quotes")

    # ASCII pipe next to danda-script letters (nearest non-whitespace char, matching Rust)
    chars = list(out)
    changed_pipe = False
    for i, c in enumerate(chars):
        if c == "|":
            prev_ch = next((chars[j] for j in range(i - 1, max(-1, i - 4), -1) if not chars[j].isspace()), None)
            next_ch = next((chars[j] for j in range(i + 1, min(len(chars), i + 4)) if not chars[j].isspace()), None)
            if (prev_ch is not None and _is_danda_script(prev_ch)) or (next_ch is not None and _is_danda_script(next_ch)):
                chars[i] = "।"
                changed_pipe = True
    if changed_pipe:
        out = "".join(chars)
        _push_event(events, "indic_danda_pipe", "| -> ।")

    def _url_sub(m: re.Match[str]) -> str:
        full = m.group(0)
        trimmed_full = full.rstrip(".,;:!?")
        trailing = full[len(trimmed_full) :]
        raw_host = m.group(1).rstrip(".")
        host = raw_host.replace(".", " dot ") if lang == "en" else raw_host
        _push_event(events, "normalize_url", trimmed_full)
        return host + trailing

    out = _URL_RE.sub(_url_sub, out)

    if lang == "en":
        def _email_sub(m: re.Match[str]) -> str:
            _push_event(events, "normalize_email", m.group(0))
            return f"{m.group(1).replace('.', ' dot ')} at {m.group(2).replace('.', ' dot ')}"

        out = _EMAIL_RE.sub(_email_sub, out)

    def _otp_sub(m: re.Match[str]) -> str:
        _push_event(events, "normalize_otp_digits", m.group(0))
        is_part = m.group(2) or ""
        return f"{m.group(1)} {is_part}{' '.join(m.group(3))}"

    out = _OTP_RE.sub(_otp_sub, out)

    def _ifsc_sub(m: re.Match[str]) -> str:
        _push_event(events, "normalize_ifsc_code", m.group(0))
        is_part = m.group(2) or ""
        return f"{m.group(1)} {is_part}{' '.join(m.group(3).upper())}"

    out = _IFSC_RE.sub(_ifsc_sub, out)

    def _safe_words(num_str: str) -> str:
        if len(num_str) > 10:
            return num_str
        try:
            return number_to_indian_words(int(num_str))
        except ValueError:
            return num_str

    if lang != "other":
        def _curr_sub(m: re.Match[str]) -> str:
            raw_num = m.group(1).replace(",", "")
            if "." in raw_num and len(raw_num.split(".", 1)[1]) > 2:
                return m.group(0)
            unit = (m.group(2) or "").lower()
            _push_event(events, "normalize_inr_currency", m.group(0))
            if lang == "hi":
                num_disp = m.group(1)
                if unit:
                    uw = {"cr": "करोड़", "crore": "करोड़", "crores": "करोड़", "l": "लाख", "lakh": "लाख", "lakhs": "लाख", "k": "हज़ार"}.get(unit, unit)
                    return f"{num_disp} {uw} रुपये"
                if "." in num_disp:
                    whole, frac = num_disp.split(".", 1)
                    paise = int(frac) * 10 if len(frac) == 1 else int(frac)
                    return f"{whole} रुपये {paise} पैसे" if paise > 0 else f"{whole} रुपये"
                return f"{num_disp} रुपये"
            if unit:
                uw = {"cr": "crore", "crore": "crore", "crores": "crore", "l": "lakh", "lakh": "lakh", "lakhs": "lakh", "k": "thousand"}.get(unit, unit)
                if "." in raw_num:
                    whole, frac = raw_num.split(".", 1)
                    fw = " ".join(number_to_indian_words(int(d)) for d in frac)
                    return f"{_safe_words(whole)} point {fw} {uw} rupees"
                return f"{_safe_words(raw_num)} {uw} rupees"
            if "." in raw_num:
                whole, frac = raw_num.split(".", 1)
                paise = int(frac) * 10 if len(frac) == 1 else int(frac)
                if paise > 0:
                    return f"{_safe_words(whole)} rupees and {number_to_indian_words(paise)} paise"
                return f"{_safe_words(whole)} rupees"
            return f"{_safe_words(raw_num)} rupees"

        out = _CURRENCY_RE.sub(_curr_sub, out)

    def _is_valid_date(day: int, month: int, year: int) -> bool:
        if month < 1 or month > 12 or day < 1:
            return False
        leap = (year % 4 == 0 and year % 100 != 0) or (year % 400 == 0)
        max_day = (31, 29 if leap else 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31)[month - 1]
        return day <= max_day

    if lang == "en":
        def _date_sub(m: re.Match[str]) -> str:
            day, month, year = int(m.group(1)), int(m.group(2)), m.group(3)
            if _is_valid_date(day, month, int(year)):
                _push_event(events, "normalize_in_date", m.group(0))
                return f"{_ordinal_day(day)} {_MONTHS[month - 1]} {year}"
            return m.group(0)

        out = _DATE_RE.sub(_date_sub, out)

    if lang != "other":
        out = _PERCENT_RE.sub(
            lambda m: (_push_event(events, "normalize_percent", m.group(0)) or (f"{m.group(1)} प्रतिशत" if lang == "hi" else f"{m.group(1)} percent")),
            out,
        )

    if lang == "en":
        def _abbrev_sub(m: re.Match[str]) -> str:
            if m.group(1):
                word = {"Dr": "Doctor", "Mr": "Mister", "Mrs": "Missus", "Ms": "Miss", "Prof": "Professor"}.get(m.group(1))
                if word:
                    _push_event(events, "expand_abbreviation", m.group(0).strip())
                    if m.group(2) is not None:
                        return f"{word}{m.group(2)}"
                    return f"{word}{m.group(3) if m.group(3) else '.'}"
            if m.group(4):
                rep = {"km/hr": "kilometers per hour", "mg/dl": "milligrams per deciliter", "e.g.": "for example", "i.e.": "that is"}.get(m.group(4))
                if rep:
                    _push_event(events, "expand_abbreviation", m.group(0).strip())
                    return rep
            return m.group(0)

        out = _ABBREV_RE.sub(_abbrev_sub, out)
    elif lang == "hi":
        def _hi_abbrev_sub(m: re.Match[str]) -> str:
            if m.group(1) == "Dr":
                _push_event(events, "expand_abbreviation", "Dr.")
                if m.group(2) is not None:
                    return f"डॉक्टर{m.group(2)}"
                return f"डॉक्टर{m.group(3) if m.group(3) else '।'}"
            return m.group(0)

        out = _ABBREV_RE.sub(_hi_abbrev_sub, out)
    out = _REPEATED_PUNCT_RE.sub(lambda m: (_push_event(events, "collapse_punctuation", m.group(0)) or m.group(0)[0]), out)

    for idx, tag in enumerate(masks):
        out = out.replace(f"\uE000{idx}\uE001", tag)
    return out, events


def parse_speaker(speaker_id: str) -> VoiceInfo:
    parts = speaker_id.split("_")
    lang_tag = parts[1] if len(parts) > 1 else "unknown"
    return VoiceInfo(
        id=speaker_id,
        name=parts[0] if parts else speaker_id,
        lang_tag=lang_tag,
        style="_".join(parts[2:]) if len(parts) > 2 else "general",
        routed_via="bn-IN" if lang_tag == "as" else None,
    )


def is_valid_pro_speaker(speaker: str) -> bool:
    return speaker in _PRO_SPEAKER_SET


def list_voices(
    language: Optional[str] = None,
    domain: Optional[str] = None,
    query: Optional[str] = None,
) -> List[VoiceInfo]:
    lang_norm: Optional[str] = None
    if language:
        head = language.strip().lower().replace("_", "-").split("-")[0]
        lang_norm = _LANG_MAP.get(head, head)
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
        "en-IN": "shubh_en_audiobook", "hi-IN": "shruti_hi_edtech",
        "mr-IN": "mrunal_mr_narration", "ta-IN": "gokul_ta_narration",
        "te-IN": "kavitha_te_narration", "kn-IN": "suchitra_kn_narration",
        "bn-IN": "arnab_bn_conversation", "as-IN": "kangkana_as_conversational",
        "gu-IN": "pooja_gu_conversational", "pa-IN": "harpreet_pa_narration",
        "ml-IN": "roopa_hi_narration", "od-IN": "roopa_hi_narration",
    }.get(language_code, "shubh_en_audiobook")


def strip_bulbul_tags(text: str) -> str:
    no_angle = _VALID_ANGLE_RE.sub(" ", text)
    no_bracket = _VALID_BRACKET_RE.sub(" ", no_angle)
    return _SPACES_RE.sub(" ", no_bracket).strip()


def sanitize_for_bulbul(
    raw_text: str,
    *,
    map_aliases: bool = True,
    normalize_textbook: bool = True,
    normalize_indic: bool = True,
    strip_all_tags: bool = False,
    language_code: Optional[str] = None,
) -> SanitizedText:
    events: List[SanitizeEvent] = []
    text = raw_text.replace("\r\n", "\n").replace("\r", "\n")

    cleaned_zw = "".join(c for c in text if c not in ("\u200b", "\ufeff"))
    if cleaned_zw != text:
        _push_event(events, "strip_zero_width", "zero-width Unicode")
        text = cleaned_zw

    def _strip_md_chars(s: str) -> str:
        return "".join(ch for ch in s if ch not in "*_~`")

    # Neutralize escaped/mixed-delimiter/Markdown-obfuscated Bulbul emotion, sound, and paren-direction tags before unescaping.
    def _esc_emo_sub(m: re.Match[str]) -> str:
        name = _strip_md_chars(m.group(1) or m.group(2) or "").lower()
        if name in VALID_EMOTION_TAGS or name in _EMOTION_ALIASES or name in _SOUND_ALIASES:
            return " "
        return m.group(0)

    text_no_esc_emo = re.sub(
        r"(?i)(?:&lt;|&lt(?=\s|/)|&#0*60;?|&#x0*3c;?)\s*/?\s*([a-z*_~`][a-z0-9*_~`-]{0,40})\s*(?:&gt;|&gt(?![a-z0-9])|&#0*62;?|&#x0*3e;?|>)|<\s*/?\s*([a-z*_~`][a-z0-9*_~`-]{0,40})\s*(?:&gt;|&gt(?![a-z0-9])|&#0*62;?|&#x0*3e;?)",
        _esc_emo_sub,
        text,
    )
    if text_no_esc_emo != text:
        _push_event(events, "strip_escaped_emotion_tag", "&lt;emotion&gt;")
        text = text_no_esc_emo

    def _esc_snd_sub(m: re.Match[str]) -> str:
        raw_name = _strip_md_chars(m.group(1) or m.group(2) or "")
        name = raw_name.lower()
        upper = raw_name.upper()
        if upper in VALID_SOUND_TAGS or name in _SOUND_ALIASES or name in _VOCAL_BRACKETS:
            return " "
        return m.group(0)

    text_no_esc_snd = re.sub(
        r"(?i)(?:&lbrack;|&lsqb;|&#0*91;?|&#x0*5b;?)\s*/?\s*([a-z*_~`][a-z0-9*_~`-]{0,40})\s*(?:&rbrack;|&rsqb;|&#0*93;?|&#x0*5d;?|])|\[\s*/?\s*([a-z*_~`][a-z0-9*_~`-]{0,40})\s*(?:&rbrack;|&rsqb;|&#0*93;?|&#x0*5d;?)",
        _esc_snd_sub,
        text,
    )
    if text_no_esc_snd != text:
        _push_event(events, "strip_escaped_sound_tag", "&#91;SOUND&#93;")
        text = text_no_esc_snd

    def _esc_paren_sub(m: re.Match[str]) -> str:
        key = _strip_md_chars(m.group(1) or m.group(2) or "").strip().lower()
        if key in _PAREN_DIRECTIONS:
            return " "
        return m.group(0)

    text_no_esc_paren = re.sub(
        r"(?i)(?:&lpar;|&#0*40;?|&#x0*28;?)\s*([a-z*_~`][a-z0-9*_~`\s]{1,38})\s*(?:&rpar;|&#0*41;?|&#x0*29;?|\))|\(\s*([a-z*_~`][a-z0-9*_~`\s]{1,38})\s*(?:&rpar;|&#0*41;?|&#x0*29;?)",
        _esc_paren_sub,
        text,
    )
    if text_no_esc_paren != text:
        _push_event(events, "strip_escaped_paren_direction", "&#40;direction&#41;")
        text = text_no_esc_paren

    # Decode HTML entities BEFORE stripping tags so `&lt;b&gt;` never becomes live `<b>`.
    # Keep query-string `&amp;` as `&` inside URLs before converting prose `&amp;` language-aware.
    lang_kind_san = _classify_norm_lang(language_code)
    amp_word = " and " if lang_kind_san == "en" else (" और " if lang_kind_san == "hi" else " & ")
    before = text
    text = re.sub(
        r"""https?://[^\s<>"')]+""",
        lambda m: m.group(0).replace("&amp;", "&").replace("&AMP;", "&"),
        text,
    )
    text = re.sub(r"(?i)&amp;", amp_word, text)
    text = re.sub(r"(?i)&nbsp;", " ", text)
    text = html.unescape(text)
    text = re.sub(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]", " ", text)
    if text != before:
        _push_event(events, "decode_html_entities", "HTML entities")

    before = text
    text = _COMMENT_RE.sub(" ", text)
    text = _DOCTYPE_RE.sub(" ", text)
    text = _SCRIPT_STYLE_RE.sub(" ", text)
    if text != before:
        _push_event(events, "strip_html_blocks", "comment/DOCTYPE/script/style")

    before = text
    code_placeholder = " code block omitted. " if lang_kind_san == "en" else " "
    text = _CODE_FENCE_RE.sub(code_placeholder, text)
    if text != before:
        _push_event(events, "replace_code_fence", "code fence")

    # Neutralize raw Markdown-obfuscated Bulbul directives (`<an**gry**>`, `[LA**UGH**]`, `(whisper**ing**)`)
    # before stripping Markdown syntax so emphasis markers cannot reconstitute live tags.
    before_obf = text

    def _obf_angle_sub(m: re.Match[str]) -> str:
        raw = m.group(1)
        if not any(ch in raw for ch in "*_~`"):
            return m.group(0)
        name = _strip_md_chars(raw).lower()
        if name in VALID_EMOTION_TAGS or name in _EMOTION_ALIASES or name in _SOUND_ALIASES:
            return " "
        return m.group(0)

    def _obf_bracket_sub(m: re.Match[str]) -> str:
        raw = m.group(1)
        if not any(ch in raw for ch in "*_~`"):
            return m.group(0)
        cleaned = _strip_md_chars(raw)
        if cleaned.upper() in VALID_SOUND_TAGS or cleaned.lower() in _SOUND_ALIASES or cleaned.lower() in _VOCAL_BRACKETS:
            return " "
        return m.group(0)

    def _obf_paren_sub(m: re.Match[str]) -> str:
        raw = m.group(1)
        if not any(ch in raw for ch in "*_~`"):
            return m.group(0)
        if _strip_md_chars(raw).strip().lower() in _PAREN_DIRECTIONS:
            return " "
        return m.group(0)

    text = re.sub(r"(?i)</?\s*([a-z*_~`][a-z0-9*_~`-]{0,40})\s*>", _obf_angle_sub, text)
    text = re.sub(r"(?i)\[/?\s*([a-z*_~`][a-z0-9*_~`-]{0,40})\s*\]", _obf_bracket_sub, text)
    text = re.sub(r"(?i)\(\s*([a-z*_~`][a-z0-9*_~`\s]{1,38})\s*\)", _obf_paren_sub, text)
    if text != before_obf:
        _push_event(events, "strip_obfuscated_tag", "Markdown-obfuscated tag")

    before = text
    text = _MD_TABLE_SEP_RE.sub("", text)
    md_lines: List[str] = []
    for line in text.splitlines():
        t = line.strip()
        if "||" not in t and t.count("|") >= 2 and (t.startswith("|") or t.endswith("|")):
            md_lines.append(", ".join(p.strip() for p in t.strip("|").split("|") if p.strip()))
        else:
            md_lines.append(line)
    text = "\n".join(md_lines)
    text = _MD_IMAGE_RE.sub(r"\1", text)
    text = _MD_LINK_RE.sub(r"\1", text)
    text = _MD_HEADING_RE.sub("", text)
    text = _MD_BLOCKQUOTE_RE.sub("", text)
    def _md_bold_sub(m: re.Match[str]) -> str:
        code = m.group(3)
        if code is not None:
            def _strip_code_angle(tc: re.Match[str]) -> str:
                nm = tc.group(2).lower()
                if nm in VALID_EMOTION_TAGS or nm in _EMOTION_ALIASES or nm in _SOUND_ALIASES:
                    return " "
                return tc.group(0)

            def _strip_code_bracket(bc: re.Match[str]) -> str:
                raw = bc.group(2).strip()
                if raw.upper() in VALID_SOUND_TAGS or raw.lower() in _SOUND_ALIASES or raw.lower() in _VOCAL_BRACKETS:
                    return " "
                return bc.group(0)

            def _strip_code_paren(pc: re.Match[str]) -> str:
                if pc.group(1).strip().lower() in _PAREN_DIRECTIONS:
                    return " "
                return pc.group(0)

            inner = _ANGLE_TAG_RE.sub(_strip_code_angle, code)
            inner = _BRACKET_TAG_RE.sub(_strip_code_bracket, inner)
            inner = _PAREN_DIR_RE.sub(_strip_code_paren, inner)
            return inner
        return m.group(1) or m.group(2) or ""

    text = _MD_BOLD_RE.sub(_md_bold_sub, text)
    def _dunder_sub(m: re.Match[str]) -> str:
        inner = m.group(2)
        if " " not in inner and all(ch.islower() or ch.isdigit() for ch in inner):
            return m.group(0)
        return f"{m.group(1)}{inner}{m.group(3)}"
    text = _MD_DUNDER_BOLD_RE.sub(_dunder_sub, text)
    text = _MD_ITALIC_RE.sub(r"\1\2\3", text)
    text = _MD_BULLET_RE.sub("", text)
    if text != before:
        _push_event(events, "strip_markdown", "Markdown syntax")
    before_blocks2 = text
    text = _COMMENT_RE.sub(" ", text)
    text = _DOCTYPE_RE.sub(" ", text)
    text = _SCRIPT_STYLE_RE.sub(" ", text)
    if text != before_blocks2:
        _push_event(events, "strip_html_blocks", "reconstituted HTML block")

    if not strip_all_tags and map_aliases:
        def _replace_paren(m: re.Match[str]) -> str:
            entry = _PAREN_DIRECTIONS.get(m.group(1).strip().lower())
            if not entry:
                return m.group(0)
            target, is_sound = entry
            if is_sound:
                _push_event(events, "map_paren_sound", f"{m.group(0)} -> [{target}]")
                return f"[{target}]"
            _push_event(events, "map_paren_emotion", f"{m.group(0)} -> <{target}>")
            return f"<{target}>"
        text = _PAREN_DIR_RE.sub(_replace_paren, text)

    def _replace_angle(m: re.Match[str]) -> str:
        full, slash, name, attrs = m.group(0), m.group(1), m.group(2).lower(), m.group(3).strip()
        is_close = slash == "/"
        if not attrs and name in VALID_EMOTION_TAGS:
            if strip_all_tags:
                _push_event(events, "strip_emotion_tag", full)
                return " "
            return f"</{name}>" if is_close else f"<{name}>"
        if not attrs and map_aliases:
            if name in _EMOTION_ALIASES:
                if strip_all_tags:
                    _push_event(events, "strip_emotion_alias", full)
                    return " "
                emo = _EMOTION_ALIASES[name]
                mapped = f"</{emo}>" if is_close else f"<{emo}>"
                _push_event(events, "map_emotion_alias", f"{full} -> {mapped}")
                return mapped
            if not is_close and name in _SOUND_ALIASES:
                if strip_all_tags:
                    _push_event(events, "strip_sound_alias", full)
                    return " "
                snd = _SOUND_ALIASES[name]
                _push_event(events, "map_sound_alias", f"{full} -> [{snd}]")
                return f"[{snd}]"
        base_tag = name.split(":", 1)[0]
        bool_attrs = {
            "disabled", "hidden", "controls", "async", "defer", "readonly", "required",
            "checked", "selected", "multiple", "open", "autoplay", "loop", "muted",
            "playsinline", "novalidate", "autofocus", "crossorigin", "nomodule", "reversed",
            "ismap", "itemscope", "scoped", "seamless", "inert", "contenteditable",
            "draggable", "popover", "spellcheck", "translate", "allowfullscreen",
            "default", "formnovalidate", "truespeed", "/",
        }
        looks_like_markup = (not attrs) or (attrs == "/")
        if not looks_like_markup:
            clean_attrs = attrs.rstrip("/").strip() if attrs.endswith("/") else attrs
            looks_like_markup = bool(clean_attrs) and bool(re.fullmatch(
                r"""(?:[A-Za-z_:][A-Za-z0-9_.:-]*(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s"'=<>`]+))?(?:\s+|$))+""",
                clean_attrs,
            )) and all(
                "=" in part or part.lower() in bool_attrs or part.lower().startswith(("data-", "aria-"))
                for part in re.findall(r"""[A-Za-z_:][A-Za-z0-9_.:-]*(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s"'=<>`]+))?""", clean_attrs)
            )
        if looks_like_markup and (
            name in _HTML_SSML_TAGS
            or base_tag in _HTML_SSML_TAGS
            or (bool(attrs) and name in VALID_EMOTION_TAGS)
        ):
            _push_event(events, "strip_html_ssml_tag", full)
            return " "
        return full

    text = _ANGLE_TAG_RE.sub(_replace_angle, text)

    def _replace_bracket(m: re.Match[str]) -> str:
        full, slash, inner = m.group(0), m.group(1), m.group(2).strip()
        upper, lower = inner.upper(), inner.lower()
        if upper in VALID_SOUND_TAGS:
            if slash == "/":
                _push_event(events, "strip_closing_sound_tag", full)
                return " "
            if strip_all_tags:
                _push_event(events, "strip_sound_tag", full)
                return " "
            return f"[{upper}]"
        if inner.isdigit() or lower in _PROSE_BRACKETS:
            return full
        if map_aliases and lower in _SOUND_ALIASES:
            if strip_all_tags or slash == "/":
                _push_event(events, "strip_sound_alias", full)
                return " "
            snd = _SOUND_ALIASES[lower]
            _push_event(events, "map_sound_alias", f"{full} -> [{snd}]")
            return f"[{snd}]"
        # Explicit vocal allowlist so real acronyms like [NCERT], [UPI], [CBSE] survive.
        if lower in _VOCAL_BRACKETS or lower in _EMOTION_ALIASES:
            _push_event(events, "strip_unknown_bracket_tag", full)
            return " "
        return full

    text = _BRACKET_TAG_RE.sub(_replace_bracket, text)

    if normalize_indic:
        text, norm_events = normalize_indic_text(text, language_code=language_code)
        for ev in norm_events:
            _push_event(events, ev.rule_id, ev.sample, ev.count)

    if normalize_textbook:
        lang_kind = _classify_norm_lang(language_code)
        before = text
        if lang_kind == "en":
            for sym, spoken in _STEM_REPLACEMENTS:
                if sym in text:
                    text = text.replace(sym, spoken)
            text = _POWER_RE.sub(
                lambda m: f"{m.group(1)} squared"
                if m.group(2) == "2"
                else (f"{m.group(1)} cubed" if m.group(2) == "3" else f"{m.group(1)} to the power {m.group(2)}"),
                text,
            )
        elif lang_kind == "hi":
            for sym, spoken in _STEM_HI_REPLACEMENTS:
                if sym in text:
                    text = text.replace(sym, spoken)
        if text != before:
            _push_event(events, "normalize_stem_symbols", "STEM symbols")

    text = _SPACES_RE.sub(" ", text)
    text = re.sub(r" +([.,;:!?।])", r"\1", text)
    text = "\n".join(line.strip() for line in text.splitlines())
    text = _NEWLINES_RE.sub("\n\n", text).strip()
    repairs = [f"{e.rule_id} ({e.count}x: {e.sample})" for e in events]
    speakable = strip_bulbul_tags(text)
    return SanitizedText(
        text=text,
        events=events,
        repairs=repairs,
        char_count=len(text),
        has_speakable_text=any(ch.isalnum() for ch in speakable),
    )


def _is_abbrev_dot(buf: str) -> bool:
    stripped = buf.rstrip("\"'\u201D\u2019)").rstrip(".")
    last = stripped.split()[-1].lstrip("(\"'") if stripped.split() else ""
    if not last:
        return False
    if last.isdigit() and len(last) <= 2:
        return True
    if len(last) == 1 and last.isascii() and last.isupper():
        return True
    return last.lower() in _ABBREV_WORDS


def _is_grapheme_extender(ch: str) -> bool:
    o = ord(ch)
    return (
        0x0300 <= o <= 0x036F
        or 0x0900 <= o <= 0x0903
        or 0x093A <= o <= 0x094F
        or 0x0951 <= o <= 0x0957
        or 0x0962 <= o <= 0x0963
        or 0x0981 <= o <= 0x0983
        or o == 0x09BC
        or 0x09BE <= o <= 0x09CD
        or o == 0x09D7
        or 0x09E2 <= o <= 0x09E3
        or 0x0A01 <= o <= 0x0D7F and ch in "\u0A01\u0A02\u0A03\u0A3C\u0A3E\u0A3F\u0A40\u0A41\u0A42\u0A47\u0A48\u0A4B\u0A4C\u0A4D\u0A70\u0A71\u0A81\u0A82\u0A83\u0ABC\u0ABE\u0ABF\u0AC0\u0AC1\u0AC2\u0AC3\u0AC4\u0AC5\u0AC7\u0AC8\u0AC9\u0ACB\u0ACC\u0ACD\u0AE2\u0AE3\u0B01\u0B02\u0B03\u0B3C\u0B3E\u0B3F\u0B40\u0B41\u0B42\u0B43\u0B44\u0B47\u0B48\u0B4B\u0B4C\u0B4D\u0B55\u0B56\u0B57\u0B62\u0B63\u0B82\u0BBE\u0BBF\u0BC0\u0BC1\u0BC2\u0BC6\u0BC7\u0BC8\u0BCA\u0BCB\u0BCC\u0BCD\u0BD7\u0C00\u0C01\u0C02\u0C03\u0C04\u0C3E\u0C3F\u0C40\u0C41\u0C42\u0C43\u0C44\u0C46\u0C47\u0C48\u0C4A\u0C4B\u0C4C\u0C4D\u0C55\u0C56\u0C62\u0C63\u0C81\u0C82\u0C83\u0CBC\u0CBE\u0CBF\u0CC0\u0CC1\u0CC2\u0CC3\u0CC4\u0CC6\u0CC7\u0CC8\u0CCA\u0CCB\u0CCC\u0CCD\u0CD5\u0CD6\u0CE2\u0CE3\u0D00\u0D01\u0D02\u0D03\u0D3B\u0D3C\u0D3E\u0D3F\u0D40\u0D41\u0D42\u0D43\u0D44\u0D46\u0D47\u0D48\u0D4A\u0D4B\u0D4C\u0D4D\u0D57\u0D62\u0D63"
        or ch in "\u200C\u200D\uFE0E\uFE0F"
    )


def _split_grapheme_clusters(s: str) -> List[str]:
    out: List[str] = []
    viramas = "\u094D\u09CD\u0A4D\u0ACD\u0B4D\u0BCD\u0C4D\u0CCD\u0D4D\u200D"
    for ch in s:
        if out and (_is_grapheme_extender(ch) or out[-1][-1] in viramas):
            out[-1] += ch
        else:
            out.append(ch)
    return out


def _split_by_tokens(unit: str, limit: int, final_b: str) -> List[Tuple[str, str]]:
    if len(unit) <= limit:
        return [(unit, final_b)]
    out: List[Tuple[str, str]] = []
    cur = ""
    for m in _TOKEN_RE.finditer(unit):
        tok = m.group(0)
        is_tag = _EMBEDDED_TAG_RE.fullmatch(tok) is not None
        cand = len(tok) if not cur else len(cur) + 1 + len(tok)
        if cand <= limit:
            cur = f"{cur} {tok}" if cur else tok
        else:
            if cur:
                out.append((cur, "clause"))
                cur = ""
            if len(tok) <= limit or is_tag:
                cur = tok
            else:
                pos = 0
                for tm in _EMBEDDED_TAG_RE.finditer(tok):
                    if tm.start() > pos:
                        for cl in _split_grapheme_clusters(tok[pos : tm.start()]):
                            if cur and len(cur) + len(cl) > limit:
                                out.append((cur, "clause"))
                                cur = ""
                            cur += cl
                    tag_str = tm.group(0)
                    if cur and len(cur) + len(tag_str) > limit:
                        out.append((cur, "clause"))
                        cur = ""
                    cur += tag_str
                    pos = tm.end()
                for cl in _split_grapheme_clusters(tok[pos:]):
                    if cur and len(cur) + len(cl) > limit:
                        out.append((cur, "clause"))
                        cur = ""
                    cur += cl
    if cur:
        out.append((cur, final_b))
    elif out:
        out[-1] = (out[-1][0], final_b)
    return out


def chunk_text(text: str, *, max_chars: int = 440, carry_emotion: bool = True) -> List[TextChunk]:
    """Unicode-safe sentence/clause/token splitter with tag-reserve and emotion stack."""
    cap = max(60, min(2450, max_chars))
    tag_reserve = 28 if carry_emotion else 0
    eff = max(32, cap - tag_reserve)

    units: List[Tuple[str, str]] = []
    norm_text = text.replace("\r\n", "\n").replace("\r", "\n")
    paragraphs = [
        " ".join(ln.strip() for ln in block.split("\n") if ln.strip())
        for block in norm_text.split("\n\n")
    ]
    paragraphs = [p for p in paragraphs if p]
    for pi, para in enumerate(paragraphs):
        buf = ""
        i = 0
        while i < len(para):
            c = para[i]
            buf += c
            if c in ".!?।॥۔":
                dot_idx = i
                is_ab = c == "." and _is_abbrev_dot(buf)
                while i + 1 < len(para):
                    if para[i + 1] in "\"'\u201D\u2019)":
                        i += 1
                        buf += para[i]
                    elif para[i + 1] == "<" and i + 2 < len(para) and para[i + 2] == "/":
                        em = re.match(r"</(?:happy|sad|angry|fear|confused|lust|whisper|shout)>", para[i + 1 :], re.IGNORECASE)
                        if em:
                            buf += em.group(0)
                            i += len(em.group(0))
                        else:
                            break
                    else:
                        break
                next_ok = (i + 1 >= len(para)) or para[i + 1].isspace()
                is_dec = c == "." and dot_idx > 0 and i + 1 < len(para) and para[dot_idx - 1].isdigit() and para[i + 1].isdigit()
                if next_ok and not is_dec and not is_ab:
                    if buf.strip():
                        units.append((buf.strip(), "sentence"))
                    buf = ""
            i += 1
        if buf.strip():
            units.append((buf.strip(), "sentence"))
        if pi + 1 < len(paragraphs) and units:
            units[-1] = (units[-1][0], "paragraph")

    split_units: List[Tuple[str, str]] = []
    for u_txt, u_bnd in units:
        if len(u_txt) <= eff:
            split_units.append((u_txt, u_bnd))
            continue
        clauses = [p.strip() for p in re.split(r"(?<=[,;:—])\s+", u_txt) if p.strip()]
        if len(clauses) > 1:
            cur = ""
            cur_b = "clause"
            for ci, cl in enumerate(clauses):
                b = u_bnd if ci + 1 == len(clauses) else "clause"
                if len(cl) > eff:
                    if cur:
                        split_units.append((cur, cur_b))
                        cur = ""
                    split_units.extend(_split_by_tokens(cl, eff, b))
                    continue
                if not cur:
                    cur, cur_b = cl, b
                elif len(cur) + 1 + len(cl) <= eff:
                    cur = f"{cur} {cl}"
                    cur_b = b
                else:
                    split_units.append((cur, cur_b))
                    cur, cur_b = cl, b
            if cur:
                split_units.append((cur, u_bnd))
        else:
            split_units.extend(_split_by_tokens(u_txt, eff, u_bnd))

    grouped: List[Tuple[str, str]] = []
    cur = ""
    cur_b = "sentence"
    for ut, ub in split_units:
        if not cur:
            cur, cur_b = ut, ub
        elif cur_b != "paragraph" and len(cur) + 1 + len(ut) <= eff:
            cur = f"{cur} {ut}"
            cur_b = ub
        else:
            grouped.append((cur, cur_b))
            cur, cur_b = ut, ub
    if cur:
        grouped.append((cur, cur_b))

    stack: List[str] = []
    out: List[TextChunk] = []
    tag_re = re.compile(r"<(/?)([a-zA-Z]+)>")
    for raw, bnd in grouped:
        speakable = strip_bulbul_tags(raw)
        if not any(ch.isalnum() for ch in speakable):
            for m in tag_re.finditer(raw):
                tg = m.group(2).lower()
                if tg in VALID_EMOTION_TAGS:
                    if m.group(1) == "/":
                        if tg in stack:
                            stack.pop(len(stack) - 1 - stack[::-1].index(tg))
                    elif not stack or stack[-1] != tg:
                        stack.append(tg)
            if out and bnd == "paragraph":
                out[-1].boundary = "paragraph"
            continue

        working_raw = raw
        if carry_emotion:
            while True:
                stripped_raw = working_raw.lstrip()
                cm = tag_re.match(stripped_raw)
                if cm and cm.group(1) == "/" and cm.group(2).lower() in VALID_EMOTION_TAGS and cm.group(2).lower() in stack:
                    tg = cm.group(2).lower()
                    stack.pop(len(stack) - 1 - stack[::-1].index(tg))
                    working_raw = stripped_raw[cm.end():].lstrip()
                else:
                    break

        lead_m = tag_re.match(working_raw)
        leading = lead_m.group(2).lower() if (lead_m and lead_m.group(1) != "/" and lead_m.group(2).lower() in VALID_EMOTION_TAGS) else None
        chunk = (f"<{stack[-1]}>" + working_raw.lstrip()) if (carry_emotion and not leading and stack) else working_raw
        label_emo = leading or (stack[-1] if stack else "neutral")
        for m in tag_re.finditer(working_raw):
            tg = m.group(2).lower()
            if tg in VALID_EMOTION_TAGS:
                if m.group(1) == "/":
                    if tg in stack:
                        stack.pop(len(stack) - 1 - stack[::-1].index(tg))
                elif not stack or stack[-1] != tg:
                    stack.append(tg)
        if carry_emotion and stack and not chunk.rstrip().endswith(f"</{stack[-1]}>"):
            chunk = f"{chunk}</{stack[-1]}>"
        out.append(TextChunk(index=len(out), text=chunk, chars=len(chunk), emotion=label_emo, boundary=bnd))
    if out:
        out[-1].boundary = "end"
    return out


def _levenshtein(a: Sequence[object], b: Sequence[object]) -> int:
    m, n = len(a), len(b)
    if m == 0:
        return n
    if n == 0:
        return m
    prev = list(range(n + 1))
    for i, ai in enumerate(a, 1):
        curr = [i] + [0] * n
        for j, bj in enumerate(b, 1):
            curr[j] = min(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + (0 if ai == bj else 1))
        prev = curr
    return prev[n]


def _normalize_for_alignment(s: str) -> str:
    folded = _fold_indic_digits(s)
    no_html = re.sub(r"</?[A-Za-z][A-Za-z0-9_:-]*[^>]*>", " ", folded)
    t = re.sub(r"[.,!?;:\"'‘’“”()\[\]<>।॥۔\-—–]", " ", strip_bulbul_tags(no_html))
    return " ".join(w.lower() for w in t.split())


def compute_wer_cer(reference: str, hypothesis: str) -> WerCerMetrics:
    rn, hn = _normalize_for_alignment(reference), _normalize_for_alignment(hypothesis)
    rw, hw = rn.split(), hn.split()
    we = _levenshtein(rw, hw)
    rc, hc = list(rn.replace(" ", "")), list(hn.replace(" ", ""))
    ce = _levenshtein(rc, hc)
    return WerCerMetrics(
        ref_words=len(rw), hyp_words=len(hw), word_errors=we,
        wer=round(we / max(1, len(rw)), 4),
        ref_chars=len(rc), char_errors=ce,
        cer=round(ce / max(1, len(rc)), 4),
    )


def detect_repetition_loops(reference: str, hypothesis: str) -> List[str]:
    """Detect repeated 3-gram loops and word-inflation hallucinations (parity with Rust src/eval.rs)."""
    r_words = _normalize_for_alignment(reference).split()
    h_words = _normalize_for_alignment(hypothesis).split()
    flags: List[str] = []
    if len(h_words) >= 9:
        ref_counts: Dict[str, int] = {}
        for i in range(max(0, len(r_words) - 2)):
            g = " ".join(r_words[i : i + 3])
            ref_counts[g] = ref_counts.get(g, 0) + 1
        hyp_counts: Dict[str, int] = {}
        for i in range(len(h_words) - 2):
            g = " ".join(h_words[i : i + 3])
            hyp_counts[g] = hyp_counts.get(g, 0) + 1
        for gram, count in hyp_counts.items():
            if count >= 3 and count > ref_counts.get(gram, 0) + 1:
                flags.append(f'3-gram loop ({count}x): "{gram}"')
    if r_words and (len(h_words) / len(r_words)) > 1.40:
        flags.append(f"word inflation ({len(h_words)} hyp vs {len(r_words)} ref)")
    flags.sort()
    return flags


def check_duration_anomaly(text: str, duration_ms: float, pace: float = 1.0, is_indic: bool = False) -> DurationAnomaly:
    speakable = strip_bulbul_tags(text)
    c_speak = max(1, sum(1 for c in speakable if not c.isspace()))
    r_adj = (duration_ms / c_speak) * max(0.25, pace)
    mu, mad = (78.0, 20.0) if is_indic else (68.0, 16.0)
    mz = 0.6745 * (r_adj - mu) / mad
    if c_speak >= 5 and duration_ms < 250.0:
        status, flagged = "truncated_short", True
    elif r_adj < 22.0 or mz < -3.0:
        status, flagged = "truncated_fast", True
    elif r_adj > 220.0 or mz > 3.5:
        status, flagged = "runaway_duration", True
    else:
        status, flagged = "ok", False
    return DurationAnomaly(c_speak, round(duration_ms, 2), round(r_adj, 2), round(mz, 2), status, flagged)


def _parse_wav(buf: bytes) -> Tuple[int, int, int, bytes]:
    if len(buf) >= 12 and buf[0:4] == b"RIFF" and buf[8:12] == b"WAVE":
        pos = 12
        fmt_info: Optional[Tuple[int, int, int, int]] = None
        data_pos: Optional[int] = None
        data_len = 0
        while pos + 8 <= len(buf):
            cid = buf[pos : pos + 4]
            csize = struct.unpack_from("<I", buf, pos + 4)[0]
            if cid == b"fmt " and pos + 24 <= len(buf) and csize >= 16:
                ftag, ch, sr = struct.unpack_from("<HHI", buf, pos + 8)
                bps = struct.unpack_from("<H", buf, pos + 22)[0]
                fmt_info = (ftag, ch, sr, bps)
            elif cid == b"data":
                data_pos = pos + 8
                data_len = csize
                break
            pos += 8 + csize + (csize & 1)
        if fmt_info is not None and data_pos is not None:
            ftag, ch, sr, bps = fmt_info
            if ftag != 1:
                raise ValueError(f"Unsupported compressed WAV format tag: {ftag}")
            if not (4000 <= sr <= 384000) or not (1 <= ch <= 8):
                raise ValueError("Invalid WAV header")
            if bps != 16:
                raise ValueError(f"Unsupported WAV bit depth {bps}; only 16-bit PCM is supported")
            frame_align = ch * 2
            if data_len == 0 and data_pos < len(buf):
                avail = len(buf) - data_pos
                end = data_pos + avail - (avail % frame_align)
            else:
                end = min(len(buf), data_pos + data_len)
            pcm = buf[data_pos:end]
            if len(pcm) % frame_align != 0:
                raise ValueError("Non-frame-aligned PCM byte length")
            return sr, ch, bps, pcm
    with wave.open(io.BytesIO(buf), "rb") as wf:
        if wf.getcomptype() != "NONE":
            raise ValueError(f"Unsupported compressed WAV format: {wf.getcomptype()}")
        ch, sr, bps = wf.getnchannels(), wf.getframerate(), wf.getsampwidth() * 8
        pcm = wf.readframes(wf.getnframes())
    if not (4000 <= sr <= 384000) or not (1 <= ch <= 8):
        raise ValueError("Invalid WAV header")
    if bps != 16:
        raise ValueError(f"Unsupported WAV bit depth {bps}; only 16-bit PCM is supported")
    if len(pcm) % (ch * 2) != 0:
        raise ValueError("Non-frame-aligned PCM byte length")
    return sr, ch, bps, pcm


def _encode_wav_samples(sr: int, ch: int, samples: Sequence[float]) -> bytes:
    ints = [max(-32768, min(32767, round(s * 32768.0))) for s in samples]
    out_io = io.BytesIO()
    with wave.open(out_io, "wb") as wf:
        wf.setnchannels(ch)
        wf.setsampwidth(2)
        wf.setframerate(sr)
        wf.writeframes(struct.pack(f"<{len(ints)}h", *ints))
    return out_io.getvalue()


def _estimate_lufs(samples: Sequence[float], sr: int, ch: int) -> float:
    frames = len(samples) // max(1, ch)
    if frames == 0 or sr <= 0:
        return -70.0
    if sr < 4000:
        mean_sq = sum(x * x for x in samples) / frames
        return max(-70.0, round(-0.691 + 10.0 * math.log10(mean_sq), 2)) if mean_sq > 1e-12 else -70.0
    # Simplified K-weighting (BS.1770-4 shelf + RLB) at arbitrary sample rate
    k1 = math.tan(math.pi * 1681.974450955533 / sr)
    vh = 10.0 ** (3.999843853973323 / 20.0)
    vb = vh ** 0.4996667741545416
    q1 = 0.7071752369554196
    a0_1 = 1.0 + k1 / q1 + k1 * k1
    b0_1, b1_1, b2_1 = (vh + vb * k1 / q1 + k1 * k1) / a0_1, 2 * (k1 * k1 - vh) / a0_1, (vh - vb * k1 / q1 + k1 * k1) / a0_1
    a1_1, a2_1 = 2 * (k1 * k1 - 1.0) / a0_1, (1.0 - k1 / q1 + k1 * k1) / a0_1
    k2 = math.tan(math.pi * 38.13547087602444 / sr)
    q2 = 0.5003270373238773
    a0_2 = 1.0 + k2 / q2 + k2 * k2
    b0_2, b1_2, b2_2 = 1.0 / a0_2, -2.0 / a0_2, 1.0 / a0_2
    a1_2, a2_2 = 2 * (k2 * k2 - 1.0) / a0_2, (1.0 - k2 / q2 + k2 * k2) / a0_2

    kw_sq = [0.0] * frames
    for c in range(ch):
        w1 = w2 = u1 = u2 = 0.0
        for f in range(frames):
            x = samples[f * ch + c]
            y1 = b0_1 * x + w1
            w1 = b1_1 * x - a1_1 * y1 + w2
            w2 = b2_1 * x - a2_1 * y1
            y2 = b0_2 * y1 + u1
            u1 = b1_2 * y1 - a1_2 * y2 + u2
            u2 = b2_2 * y1 - a2_2 * y2
            kw_sq[f] += y2 * y2

    mean_sq = sum(kw_sq) / frames
    return max(-70.0, round(-0.691 + 10.0 * math.log10(mean_sq), 2)) if mean_sq > 1e-12 else -70.0


def inspect_wav_clipping(buf: bytes) -> ClippingReport:
    sr, ch, bps, pcm = _parse_wav(buf)
    count = len(pcm) // 2
    ints = struct.unpack(f"<{count}h", pcm) if count else ()
    samples = [s / 32768.0 for s in ints]
    max_abs = max((abs(s) for s in ints), default=0)
    clipped = sum(1 for s in ints if abs(s) >= 32760)
    rms = math.sqrt(sum(s * s for s in samples) / max(1, count))
    rms_db = round(20.0 * math.log10(rms), 2) if rms > 1e-6 else -60.0
    peak = round(max_abs / 32768.0, 4)
    lufs = _estimate_lufs(samples, sr, ch)
    dur = round(len(pcm) / max(1, sr * ch * (bps // 8)), 2)
    return ClippingReport(sr, ch, dur, peak, rms_db, clipped, round((clipped / max(1, count)) * 100.0, 3), peak, clipped, lufs)


def apply_headroom_ceiling(buf: bytes, ceiling_dbfs: float = -0.8, target_lufs: Optional[float] = None) -> Tuple[bytes, bool]:
    if not math.isfinite(ceiling_dbfs) or ceiling_dbfs <= -96.0:
        raise ValueError("ceiling_dbfs must be finite and > -96.0")
    if target_lufs is not None and not math.isfinite(target_lufs):
        raise ValueError("target_lufs must be finite")
    sr, ch, _, pcm = _parse_wav(buf)
    count = len(pcm) // 2
    samples = [s / 32768.0 for s in (struct.unpack(f"<{count}h", pcm) if count else ())]
    gain_db = 0.0
    if target_lufs is not None:
        lufs = _estimate_lufs(samples, sr, ch)
        if lufs > -60.0:
            gain_db = max(-12.0, min(12.0, target_lufs - lufs))
    max_abs = max((abs(s) for s in samples), default=0.0)
    if max_abs <= 1e-6:
        return buf, False
    ceiling_lin = 10.0 ** (min(-0.1, ceiling_dbfs) / 20.0)
    peak_db = 20.0 * math.log10(max_abs)
    if peak_db + gain_db > 20.0 * math.log10(ceiling_lin):
        gain_db = 20.0 * math.log10(ceiling_lin) - peak_db
    if abs(gain_db) < 0.05:
        return buf, False
    gain = 10.0 ** (gain_db / 20.0)
    scaled = [max(-32767 / 32768, min(32767 / 32768, s * gain)) for s in samples]
    return _encode_wav_samples(sr, ch, scaled), True


def stitch_wav_buffers(
    chunks: Sequence[bytes],
    pause_sec: float = 0.0,
    *,
    crossfade: bool = True,
    crossfade_ms: float = 15.0,
    boundaries: Optional[Sequence[str]] = None,
    pause_override_sec: Optional[float] = None,
) -> bytes:
    if not chunks:
        raise ValueError("No WAV chunks to stitch")
    parsed = [_parse_wav(c) for c in chunks]
    sr0, ch0, bps0, _ = parsed[0]
    for idx, (sr, ch, bps, _) in enumerate(parsed[1:], 1):
        if sr != sr0 or ch != ch0 or bps != bps0:
            raise ValueError(f"WAV format mismatch at chunk {idx}")
    if len(parsed) == 1:
        return chunks[0]

    max_stitch_samples = 100_000_000
    safe_xfade_ms = max(0.0, min(1000.0, crossfade_ms)) if math.isfinite(crossfade_ms) else 15.0

    def _gap_sec_after(idx: int) -> float:
        if pause_override_sec is not None:
            return max(0.0, min(60.0, pause_override_sec)) if math.isfinite(pause_override_sec) else 0.0
        if pause_sec > 0.0:
            return max(0.0, min(60.0, pause_sec)) if math.isfinite(pause_sec) else 0.0
        if boundaries and idx < len(boundaries):
            return {"clause": 0.12, "sentence": 0.26, "paragraph": 0.50, "end": 0.0}.get(boundaries[idx], 0.26)
        return 0.0

    float_chunks = [[s / 32768.0 for s in struct.unpack(f"<{len(pcm)//2}h", pcm)] for _, _, _, pcm in parsed]
    has_pauses = any(_gap_sec_after(i) > 0.0 for i in range(len(float_chunks) - 1))
    if not crossfade or has_pauses:
        fade_n = max(2, int(round(0.005 * sr0)))
        out: List[float] = []
        for idx, fc in enumerate(float_chunks):
            frames = len(fc) // ch0
            n = min(fade_n, frames // 2)
            prev_gap = _gap_sec_after(idx - 1) if idx > 0 else 0.0
            next_gap = _gap_sec_after(idx) if idx + 1 < len(float_chunks) else 0.0
            if crossfade and n >= 2:
                for i in range(n):
                    w_in = 0.5 * (1.0 - math.cos(math.pi * i / (n - 1)))
                    w_out = 1.0 - w_in
                    for c in range(ch0):
                        if idx > 0 and prev_gap > 0.0:
                            fc[i * ch0 + c] *= w_in
                        if idx + 1 < len(float_chunks) and next_gap > 0.0:
                            fc[(frames - n + i) * ch0 + c] *= w_out
            if len(out) + len(fc) > max_stitch_samples:
                raise ValueError("Stitched audio exceeds maximum sample limit")
            out.extend(fc)
            if idx + 1 < len(float_chunks) and next_gap > 0.0:
                gap_samples = int(round(sr0 * next_gap)) * ch0
                if len(out) + gap_samples > max_stitch_samples:
                    raise ValueError("Stitched audio exceeds maximum sample limit")
                out.extend([0.0] * gap_samples)
        return _encode_wav_samples(sr0, ch0, out)

    xfade_n = max(2, int(round((safe_xfade_ms / 1000.0) * sr0)))
    out = list(float_chunks[0])
    for nxt in float_chunks[1:]:
        n = min(xfade_n, len(out) // ch0, len(nxt) // ch0)
        if n >= 2:
            tail_start = len(out) - n * ch0
            for k in range(n):
                w_out = 0.5 * (1.0 + math.cos(math.pi * k / (n - 1)))
                w_in = 1.0 - w_out
                for c in range(ch0):
                    oi = tail_start + k * ch0 + c
                    out[oi] = out[oi] * w_out + nxt[k * ch0 + c] * w_in
            rem = nxt[n * ch0 :]
            if len(out) + len(rem) > max_stitch_samples:
                raise ValueError("Stitched audio exceeds maximum sample limit")
            out.extend(rem)
        else:
            if len(out) + len(nxt) > max_stitch_samples:
                raise ValueError("Stitched audio exceeds maximum sample limit")
            out.extend(nxt)
    return _encode_wav_samples(sr0, ch0, out)


def parse_retry_after(val: str) -> Optional[float]:
    s = (val or "").strip()
    if not s:
        return None
    try:
        secs = float(s)
        if math.isfinite(secs) and secs >= 0:
            return min(15.0, secs)
    except ValueError:
        pass
    try:
        dt = email.utils.parsedate_to_datetime(s)
        return min(15.0, max(0.0, dt.timestamp() - time.time()))
    except (TypeError, ValueError):
        return None


class _HttpPool:
    def __init__(self, base_url: str, timeout: float) -> None:
        parsed = urllib.parse.urlparse(base_url)
        self.scheme = parsed.scheme or "https"
        if self.scheme not in ("http", "https"):
            raise ValueError(f"Unsupported URL scheme: {self.scheme}")
        self.host = parsed.hostname or "api.sarvam.ai"
        self.port = parsed.port or (443 if self.scheme == "https" else 80)
        self.base_path = parsed.path.rstrip("/")
        self.timeout = timeout
        self._local = threading.local()
        self._conns_lock = threading.Lock()
        self._conns: List[http.client.HTTPConnection] = []

    def _conn(self) -> http.client.HTTPConnection:
        c = getattr(self._local, "conn", None)
        if c is None:
            cls = http.client.HTTPSConnection if self.scheme == "https" else http.client.HTTPConnection
            c = cls(self.host, self.port, timeout=self.timeout)
            self._local.conn = c
            with self._conns_lock:
                self._conns.append(c)
        return c

    def _reset(self) -> None:
        c = getattr(self._local, "conn", None)
        if c is not None:
            try:
                c.close()
            except Exception:
                pass
            with self._conns_lock:
                if c in self._conns:
                    self._conns.remove(c)
            self._local.conn = None

    def close(self) -> None:
        self._reset()
        with self._conns_lock:
            conns = list(self._conns)
            self._conns.clear()
        for c in conns:
            try:
                c.close()
            except Exception:
                pass

    def post_json(self, path: str, headers: Dict[str, str], body: bytes) -> Tuple[int, Dict[str, str], bytes]:
        full_path = f"{self.base_path}{path}"
        for attempt in range(2):
            conn = self._conn()
            try:
                conn.request("POST", full_path, body=body, headers=headers)
                resp = conn.getresponse()
                data = resp.read()
                hdrs = {k.lower(): v for k, v in resp.getheaders()}
                return resp.status, hdrs, data
            except (http.client.HTTPException, ConnectionResetError, BrokenPipeError):
                self._reset()
                if attempt == 1:
                    raise
        raise OSError("connection reset")

    def post_json_stream(
        self,
        path: str,
        headers: Dict[str, str],
        body: bytes,
        on_chunk: object,
    ) -> Tuple[int, Dict[str, str], bytes]:
        full_path = f"{self.base_path}{path}"
        for attempt in range(2):
            conn = self._conn()
            emitted = False
            try:
                conn.request("POST", full_path, body=body, headers=headers)
                resp = conn.getresponse()
                hdrs = {k.lower(): v for k, v in resp.getheaders()}
                chunks: List[bytes] = []
                if 200 <= resp.status < 300:
                    while True:
                        part = resp.read(4096)
                        if not part:
                            break
                        emitted = True
                        chunks.append(part)
                        if callable(on_chunk):
                            on_chunk(part)
                    return resp.status, hdrs, b"".join(chunks)
                return resp.status, hdrs, resp.read()
            except (http.client.HTTPException, ConnectionResetError, BrokenPipeError):
                self._reset()
                if attempt == 1 or emitted:
                    raise
        raise OSError("connection reset")


class BulbulSafeClient:
    """Async guarded client with AIMD concurrency, shared cooldown, circuit breaker, and incremental streaming."""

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
        aimd_target_rtt_ms: float = 2500.0,
        circuit_window: int = 20,
        circuit_failure_rate: float = 0.5,
        circuit_cooldown_sec: float = 15.0,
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
        self.aimd_target_rtt_ms = aimd_target_rtt_ms
        self._pool = _HttpPool(self.base_url, timeout)

        # Lazily initialize loop-bound asyncio primitives for Python 3.9 compatibility.
        self._lock: Optional[asyncio.Lock] = None
        self._cond: Optional[asyncio.Condition] = None
        self._cond_loop: Optional[asyncio.AbstractEventLoop] = None
        self._in_flight = 0
        self._limit = self.max_in_flight
        self._good_streak = 0
        self._cooldown_until = 0.0
        self._circuit_state = "closed"
        self._circuit_epoch = 0
        self._circuit_open_until = 0.0
        self._half_open_in_flight = False
        self._half_open_ok = 0
        self._outcomes: Deque[bool] = deque(maxlen=max(4, circuit_window))
        self._circuit_window = max(4, circuit_window)
        self._circuit_failure_rate = circuit_failure_rate
        self._circuit_cooldown = circuit_cooldown_sec

    def _get_cond(self) -> asyncio.Condition:
        loop = asyncio.get_running_loop()
        if self._cond is None or self._cond_loop is not loop:
            self._lock = asyncio.Lock()
            self._cond = asyncio.Condition(self._lock)
            self._cond_loop = loop
        return self._cond

    def close(self) -> None:
        self._pool.close()

    def __enter__(self) -> "BulbulSafeClient":
        return self

    def __exit__(self, exc_type: object, exc: object, tb: object) -> None:
        self.close()

    async def __aenter__(self) -> "BulbulSafeClient":
        return self

    async def __aexit__(self, exc_type: object, exc: object, tb: object) -> None:
        self.close()

    def prepare_request(self, text: str, opts: SpeakOptions) -> Tuple[Dict[str, object], List[str]]:
        guards: List[str] = []
        lang = opts.language_code
        speaker = (opts.speaker or "").strip() or recommended_reader(lang)
        sr = opts.speech_sample_rate
        codec = opts.output_audio_codec.lower()
        if codec not in ("wav", "mp3", "flac", "aac", "opus"):
            raise ValueError(f"Unsupported codec '{codec}'")
        if not (math.isfinite(opts.pace) and math.isfinite(opts.pitch) and math.isfinite(opts.loudness)):
            raise ValueError("pace, pitch, and loudness must be finite numbers")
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
            guards.append(f"Loudness {loudness:.2f} clamped to {self.max_safe_loudness:.2f}")
            loudness = self.max_safe_loudness

        dict_id: Optional[str] = None
        if opts.dict_id and opts.dict_id.strip():
            d = opts.dict_id.strip()
            if _DICT_ID_RE.match(d):
                dict_id = d
            else:
                guards.append(f"Dropped malformed dict_id '{d}'")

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
        if opts.mode == "stream" and opts.output_audio_bitrate:
            payload["output_audio_bitrate"] = opts.output_audio_bitrate
        if opts.enable_preprocessing is not None:
            payload["enable_preprocessing"] = bool(opts.enable_preprocessing)
        if dict_id:
            payload["dict_id"] = dict_id
        return payload, guards

    def _check_circuit_locked(self) -> None:
        now = time.monotonic()
        if self._circuit_state == "open":
            if now < self._circuit_open_until:
                raise CircuitOpenError(int((self._circuit_open_until - now) * 1000))
            self._circuit_state = "half_open"
            self._half_open_in_flight = False
            self._half_open_ok = 0
        elif self._circuit_state == "half_open" and self._half_open_in_flight:
            return

    async def _acquire(self) -> int:
        cond = self._get_cond()
        while True:
            async with cond:
                self._check_circuit_locked()
                now = time.monotonic()
                if now < self._cooldown_until:
                    wait = self._cooldown_until - now
                else:
                    can_enter = (self._in_flight == 0 and not self._half_open_in_flight) if self._circuit_state == "half_open" else (self._in_flight < self._limit)
                    if can_enter:
                        self._in_flight += 1
                        if self._circuit_state == "half_open":
                            self._half_open_in_flight = True
                        return self._circuit_epoch
                    await cond.wait()
                    continue
            await asyncio.sleep(wait)

    async def _release(self) -> None:
        cond = self._get_cond()
        async with cond:
            self._in_flight = max(0, self._in_flight - 1)
            if self._circuit_state == "half_open":
                self._half_open_in_flight = False
            cond.notify_all()

    async def _record_success(self, epoch: int, rtt_ms: float = 0.0) -> None:
        cond = self._get_cond()
        async with cond:
            if epoch != self._circuit_epoch:
                return
            self._outcomes.append(True)
            if self._circuit_state == "half_open":
                self._half_open_ok += 1
                if self._half_open_ok >= 2:
                    self._circuit_state = "closed"
                    self._outcomes.clear()
            if rtt_ms <= self.aimd_target_rtt_ms:
                self._good_streak += 1
                if self._good_streak >= self._limit:
                    self._good_streak = 0
                    self._limit = min(self.max_in_flight, self._limit + 1)
            else:
                self._good_streak = 0

    async def _record_rate_limit(self, wait_s: float) -> None:
        cond = self._get_cond()
        async with cond:
            self._good_streak = 0
            self._limit = max(1, int(math.floor(self._limit * 0.7)))
            self._cooldown_until = max(self._cooldown_until, time.monotonic() + wait_s)

    async def _record_failure(self, epoch: int) -> None:
        cond = self._get_cond()
        async with cond:
            if epoch != self._circuit_epoch:
                return
            self._good_streak = 0
            self._outcomes.append(False)
            if self._circuit_state == "half_open":
                self._circuit_epoch += 1
                self._circuit_state = "open"
                self._circuit_open_until = time.monotonic() + self._circuit_cooldown
            elif self._circuit_state == "closed" and len(self._outcomes) >= max(4, self._circuit_window // 2):
                fails = sum(1 for ok in self._outcomes if not ok)
                if (fails / len(self._outcomes)) >= self._circuit_failure_rate:
                    self._circuit_epoch += 1
                    self._circuit_state = "open"
                    self._circuit_open_until = time.monotonic() + self._circuit_cooldown

    async def _synthesize_chunk(
        self,
        text: str,
        opts: SpeakOptions,
        on_chunk: Optional[object] = None,
    ) -> Tuple[bytes, Optional[str], List[str], List[str], int]:
        payload, guards = self.prepare_request(text, opts)
        path = "/text-to-speech/stream" if opts.mode == "stream" else "/text-to-speech"
        headers = {"api-subscription-key": self.api_key, "Content-Type": "application/json"}
        body_bytes = json.dumps(payload).encode("utf-8")

        for attempt in range(self.max_retries + 1):
            epoch = await self._acquire()
            sleep_after = 0.0
            try:
                req_t0 = time.monotonic()
                try:
                    if opts.mode == "stream" and callable(on_chunk):
                        status, hdrs, raw_data = await asyncio.to_thread(
                            self._pool.post_json_stream, path, headers, body_bytes, on_chunk
                        )
                    else:
                        status, hdrs, raw_data = await asyncio.to_thread(
                            self._pool.post_json, path, headers, body_bytes
                        )
                except (TimeoutError, OSError, http.client.HTTPException):
                    await self._record_failure(epoch)
                    if attempt < self.max_retries:
                        sleep_after = random.uniform(0.15, min(8.0, 0.5 * (2**attempt)))
                    else:
                        raise
                else:
                    rtt_ms = (time.monotonic() - req_t0) * 1000.0
                    if status in (429, 502, 503, 504) and attempt < self.max_retries:
                        ra = parse_retry_after(hdrs.get("retry-after", ""))
                        wait_s = ra if ra is not None else random.uniform(0.2, min(10.0, 0.5 * (2**attempt)))
                        if status == 429:
                            await self._record_rate_limit(wait_s)
                        else:
                            await self._record_failure(epoch)
                        sleep_after = wait_s
                    elif status < 200 or status >= 300:
                        if status == 429:
                            await self._record_rate_limit(2.0)
                        elif status >= 500:
                            await self._record_failure(epoch)
                        raise BulbulAPIError(status, raw_data.decode("utf-8", errors="replace")[:260])
                    else:
                        if opts.mode == "stream":
                            if not raw_data:
                                raise BulbulError("Empty audio payload returned by API")
                            await self._record_success(epoch, rtt_ms)
                            rid = hdrs.get("x-request-id")
                            w_raw = hdrs.get("x-tts-warnings", "")
                            try:
                                warns = json.loads(w_raw) if w_raw.startswith("[") else []
                            except json.JSONDecodeError:
                                warns = []
                            return raw_data, rid, list(warns), guards, attempt
                        await self._record_success(epoch, rtt_ms)
                        parsed = json.loads(raw_data.decode("utf-8"))
                        audios = parsed.get("audios") or []
                        if not audios or not audios[0]:
                            raise BulbulError("Empty audio payload returned by API")
                        audio = base64.b64decode(audios[0])
                        if not audio:
                            raise BulbulError("Empty decoded audio payload returned by API")
                        rid = parsed.get("request_id") or hdrs.get("x-request-id")
                        return audio, rid, list(parsed.get("warnings") or []), guards, attempt
            finally:
                await asyncio.shield(self._release())
            if sleep_after > 0:
                await asyncio.sleep(sleep_after)
        raise BulbulAPIError(503, "exhausted retries")

    async def synthesize_stream_with_callback(
        self,
        text: str,
        opts: SpeakOptions,
        on_chunk: object,
    ) -> Tuple[bytes, Optional[str], List[str], List[str], int]:
        """Stream `/text-to-speech/stream` incrementally in 4 KiB chunks."""
        stream_opts = SpeakOptions(**{**opts.__dict__, "mode": "stream"})
        return await self._synthesize_chunk(text, stream_opts, on_chunk=on_chunk)

    async def speak(self, long_text: str, opts: Optional[SpeakOptions] = None) -> SpeakResult:
        opts = opts or SpeakOptions()
        if opts.target_lufs is not None and not math.isfinite(opts.target_lufs):
            raise ValueError("target_lufs must be a finite number")
        if not math.isfinite(opts.headroom_ceiling_dbfs) or opts.headroom_ceiling_dbfs <= -96.0:
            raise ValueError("headroom_ceiling_dbfs must be finite and > -96.0")
        t0 = time.monotonic()
        sanitized = sanitize_for_bulbul(
            long_text,
            map_aliases=opts.map_aliases,
            normalize_textbook=opts.normalize_textbook,
            normalize_indic=opts.normalize_indic,
            language_code=opts.language_code,
        )
        if not sanitized.text or not sanitized.has_speakable_text:
            raise ValueError("Input text is empty after sanitization")

        if opts.model == "bulbul:v4-flash":
            model_cap, rec_chars = 2485, 1800
        elif opts.model in ("bulbul:v3", "bulbul:v2"):
            model_cap, rec_chars = 1485, 1200
        else:
            model_cap, rec_chars = 485, 440
        base_max = rec_chars if opts.max_chars == 440 else opts.max_chars
        chunks = chunk_text(sanitized.text, max_chars=min(base_max, model_cap), carry_emotion=opts.carry_emotion)
        repairs = list(sanitized.repairs)
        codec = opts.output_audio_codec.lower()
        effective_opts = opts
        if len(chunks) > 1:
            if codec != "wav":
                repairs.append("Multi-chunk synthesis switched to WAV for PCM stitching")
                codec = "wav"
            if opts.mode == "stream":
                repairs.append("Multi-chunk synthesis switched from stream to REST for stitching")
            effective_opts = SpeakOptions(**{**opts.__dict__, "output_audio_codec": codec, "mode": "rest"})

        tasks = [asyncio.create_task(self._synthesize_chunk(ch.text, effective_opts)) for ch in chunks]
        try:
            results = await asyncio.gather(*tasks)
        except BaseException:
            for t in tasks:
                if not t.done():
                    t.cancel()
            await asyncio.gather(*tasks, return_exceptions=True)
            raise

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

        boundaries = [ch.boundary for ch in chunks]
        audio = (
            stitch_wav_buffers(
                audio_parts,
                effective_opts.pause_sec,
                crossfade=effective_opts.use_crossfade,
                boundaries=boundaries,
                pause_override_sec=effective_opts.pause_override_sec,
            )
            if codec == "wav"
            else b"".join(audio_parts)
        )
        raw_clipping = inspect_wav_clipping(audio) if codec == "wav" else None
        headroom_applied = False
        if codec == "wav" and (effective_opts.normalize_headroom or effective_opts.target_lufs is not None):
            scaled, applied = apply_headroom_ceiling(audio, effective_opts.headroom_ceiling_dbfs, effective_opts.target_lufs)
            if applied:
                headroom_applied = True
                audio = scaled

        clipping = raw_clipping
        if codec == "wav" and headroom_applied:
            post = inspect_wav_clipping(audio)
            if raw_clipping:
                post.raw_peak = raw_clipping.peak
                post.raw_clipped_samples = raw_clipping.clipped_samples
            clipping = post

        mime = {"mp3": "audio/mpeg", "flac": "audio/flac", "aac": "audio/aac", "opus": "audio/opus"}.get(codec, "audio/wav")
        return SpeakResult(
            audio=audio, mime_type=mime, sanitized_text=sanitized.text, repairs=repairs,
            warnings=warnings, request_ids=request_ids, clipping=clipping,
            total_ms=int((time.monotonic() - t0) * 1000), chunks=len(chunks),
            retries=retries, headroom_applied=headroom_applied,
            aimd_final_limit=self._limit, circuit_state=self._circuit_state,
        )


# ---------------------------------------------------------------------------
# Guarded LLM Refinement Verifier (Parity with Rust src/refiner.rs)
# ---------------------------------------------------------------------------

_REFINE_RATIO_BOUNDS: Dict[str, Tuple[float, float]] = {
    "clean-ocr": (0.70, 1.40),
    "spoken": (0.65, 1.75),
    "hinglish": (0.65, 1.75),
    "table-to-prose": (0.65, 2.60),
}

_REFINE_OCR_COMMA_RE = re.compile(r"(\d)\s+,\s+(\d{2,3}\b)")
_REFINE_NUM_RE = re.compile(r"-?\d+(?:,\d{2,3})*(?:\.\d+)?")


def _extract_refine_numbers(text: str) -> Dict[str, int]:
    folded = _fold_indic_digits(text)
    for _ in range(4):
        nxt = _REFINE_OCR_COMMA_RE.sub(r"\1,\2", folded)
        if nxt == folded:
            break
        folded = nxt
    counts: Dict[str, int] = {}
    for m in _REFINE_NUM_RE.finditer(folded):
        raw = m.group(0)
        if raw.startswith("-") and m.start() > 0 and folded[m.start() - 1].isascii() and folded[m.start() - 1].isdigit():
            raw = raw[1:]
        k = _canonicalize_num(raw)
        counts[k] = counts.get(k, 0) + 1
    return counts


def _canonicalize_num(raw: str) -> str:
    s = "".join(ch for ch in raw if not ch.isspace() and ch != ",")
    if "." in s:
        whole, frac = s.split(".", 1)
        trimmed = frac.rstrip("0")
        s = f"{whole}.{trimmed}" if trimmed else whole
    return s
_REFINE_TAG_RE = re.compile(
    r"(?i)</?(?:happy|sad|angry|fear|confused|lust|whisper|shout|excited|soft|joy|joyful|cheerful|nervous|scared|afraid|furious|mad|whispering|hushed|yell|scream|screaming|shouting|grief|crying|puzzled|b|i|em|strong|p|br|div|span|script|style|break|prosody|emphasis|say-as|audio|phoneme|voice)(?:\s[^>]*)?>"
    r"|\[/?(?:LAUGH|CRY|SIGH|COUGH|YAWN|SNEEZE|GASP|SHOUT|WHISPER|CHUCKLE|GIGGLE)\]"
    r"|(?:&lt;|&#0*60;?|&#x0*3c;?)\s*/?\s*(?:happy|sad|angry|fear|confused|lust|whisper|shout|excited|soft|joy|joyful|cheerful|nervous|scared|afraid|furious|mad|whispering|hushed|yell|scream|screaming|shouting|grief|crying|puzzled|laugh|cry|sigh|cough)\s*(?:&gt;|&#0*62;?|&#x0*3e;?|>)"
    r"|(?:&lbrack;|&lsqb;|&#0*91;?|&#x0*5b;?)\s*/?\s*(?:laugh|cry|sigh|cough|yawn|sneeze|gasp|chuckle|giggle)\s*(?:&rbrack;|&rsqb;|&#0*93;?|&#x0*5d;?|])"
    r"|(?:\(|&lpar;|&#0*40;?|&#x0*28;?)\s*(?:whispering|hushed|shouting|screaming|crying|laugh|laughs|laughing|giggle|giggles|chuckle|chuckles|sigh|sighs|sighing|cough|coughs|coughing|sob|sobs|weep|weeps|cries|cry)\s*(?:\)|&rpar;|&#0*41;?|&#x0*29;?)"
)
_REFINE_PREAMBLES = (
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
)


def _fold_indic_digits(text: str) -> str:
    out: List[str] = []
    for ch in text:
        cp = ord(ch)
        mapped = None
        for base in (0x0966, 0x09E6, 0x0A66, 0x0AE6, 0x0B66, 0x0BE6, 0x0C66, 0x0CE6, 0x0D66):
            if base <= cp <= base + 9:
                mapped = chr(ord("0") + (cp - base))
                break
        out.append(mapped if mapped is not None else ch)
    return "".join(out)


@dataclass
class RefinementViolation:
    rule_id: str
    detail: str


def verify_refinement(
    original: str,
    candidate: str,
    mode: str = "clean-ocr",
    strict_numbers: bool = True,
) -> List[RefinementViolation]:
    """Validate an LLM-refined TTS candidate against zero-hallucination and tag-injection guards."""
    violations: List[RefinementViolation] = []
    orig_trim = original.strip()
    cand_trim = candidate.strip()

    if not cand_trim:
        return [RefinementViolation("empty_output", "LLM returned empty output")]

    if "```" in cand_trim:
        violations.append(RefinementViolation("code_fence_leak", "LLM output contained a Markdown code fence"))

    low = cand_trim.lstrip().lower()
    if any(low.startswith(p) for p in _REFINE_PREAMBLES):
        violations.append(RefinementViolation("conversational_preamble", "LLM output started with conversational preamble"))

    if len(orig_trim) >= 20:
        min_r, max_r = _REFINE_RATIO_BOUNDS.get(mode, (0.70, 1.40))
        ratio = len(cand_trim) / len(orig_trim)
        if ratio < min_r or ratio > max_r:
            violations.append(
                RefinementViolation(
                    "length_ratio_out_of_bounds",
                    f"ratio={ratio:.2f} outside [{min_r:.2f}, {max_r:.2f}] ({len(orig_trim)} -> {len(cand_trim)} chars)",
                )
            )

    orig_tags: Dict[str, int] = {}
    for m in _REFINE_TAG_RE.finditer(orig_trim):
        k = m.group(0).lower()
        orig_tags[k] = orig_tags.get(k, 0) + 1
    cand_tags: Dict[str, int] = {}
    for m in _REFINE_TAG_RE.finditer(cand_trim):
        k = m.group(0).lower()
        cand_tags[k] = cand_tags.get(k, 0) + 1
    for tag, cc in cand_tags.items():
        oc = orig_tags.get(tag, 0)
        if cc > oc:
            violations.append(RefinementViolation("injected_control_tag", f"introduced tag '{tag}' ({oc} -> {cc})"))

    if strict_numbers:
        orig_nums = _extract_refine_numbers(orig_trim)
        cand_nums = _extract_refine_numbers(cand_trim)
        missing = sorted(f"{n} ({oc}->{cand_nums.get(n, 0)})" for n, oc in orig_nums.items() if cand_nums.get(n, 0) < oc)
        extra = sorted(f"{n} ({orig_nums.get(n, 0)}->{cc})" for n, cc in cand_nums.items() if cc > orig_nums.get(n, 0))
        if missing:
            violations.append(RefinementViolation("number_missing_or_altered", f"missing/altered numeric token(s): {', '.join(missing)}"))
        if extra:
            violations.append(RefinementViolation("number_hallucinated", f"unexpected numeric token(s): {', '.join(extra)}"))

    return violations
