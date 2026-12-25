//! Embedded 224-speaker catalog for Sarvam AI `bulbul:v4-pro`,
//! extracted from live API validation output (2026-12-25).

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct LanguageInfo {
    pub code: &'static str,
    pub tag: &'static str,
    pub name: &'static str,
    pub native: &'static str,
    pub native_pro_voices: bool,
    pub note: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct VoiceInfo {
    pub id: String,
    pub name: String,
    pub lang_tag: String,
    pub style: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routed_via: Option<&'static str>,
}

pub const SUPPORTED_LANGUAGES: &[LanguageInfo] = &[
    LanguageInfo {
        code: "en-IN",
        tag: "en",
        name: "English (India)",
        native: "English",
        native_pro_voices: true,
        note: None,
    },
    LanguageInfo {
        code: "hi-IN",
        tag: "hi",
        name: "Hindi",
        native: "हिन्दी",
        native_pro_voices: true,
        note: None,
    },
    LanguageInfo {
        code: "mr-IN",
        tag: "mr",
        name: "Marathi",
        native: "मराठी",
        native_pro_voices: true,
        note: None,
    },
    LanguageInfo {
        code: "ta-IN",
        tag: "ta",
        name: "Tamil",
        native: "தமிழ்",
        native_pro_voices: true,
        note: None,
    },
    LanguageInfo {
        code: "te-IN",
        tag: "te",
        name: "Telugu",
        native: "తెలుగు",
        native_pro_voices: true,
        note: None,
    },
    LanguageInfo {
        code: "kn-IN",
        tag: "kn",
        name: "Kannada",
        native: "ಕನ್ನಡ",
        native_pro_voices: true,
        note: None,
    },
    LanguageInfo {
        code: "bn-IN",
        tag: "bn",
        name: "Bengali",
        native: "বাংলা",
        native_pro_voices: true,
        note: None,
    },
    LanguageInfo {
        code: "as-IN",
        tag: "as",
        name: "Assamese",
        native: "অসমীয়া",
        native_pro_voices: true,
        note: Some("Auto-routed via bn-IN for bulbul:v4-pro"),
    },
    LanguageInfo {
        code: "gu-IN",
        tag: "gu",
        name: "Gujarati",
        native: "ગુજરાતી",
        native_pro_voices: true,
        note: None,
    },
    LanguageInfo {
        code: "pa-IN",
        tag: "pa",
        name: "Punjabi",
        native: "ਪੰਜਾਬੀ",
        native_pro_voices: true,
        note: None,
    },
    LanguageInfo {
        code: "ml-IN",
        tag: "ml",
        name: "Malayalam",
        native: "മലയാളം",
        native_pro_voices: false,
        note: Some("Cross-voice fallback on bulbul:v4-pro"),
    },
    LanguageInfo {
        code: "od-IN",
        tag: "od",
        name: "Odia",
        native: "ଓଡ଼ିଆ",
        native_pro_voices: false,
        note: Some("Cross-voice fallback on bulbul:v4-pro"),
    },
];

pub const PRO_SPEAKERS: &[&str] = &[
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
];

pub fn parse_speaker(id: &str) -> VoiceInfo {
    let parts: Vec<&str> = id.split('_').collect();
    let lang_tag = parts.get(1).copied().unwrap_or("unknown");
    let routed_via = if lang_tag == "as" {
        Some("bn-IN")
    } else {
        None
    };
    VoiceInfo {
        id: id.to_string(),
        name: parts.first().copied().unwrap_or(id).to_string(),
        lang_tag: lang_tag.to_string(),
        style: if parts.len() > 2 {
            parts[2..].join("_")
        } else {
            "general".to_string()
        },
        routed_via,
    }
}

pub fn is_valid_pro_speaker(speaker: &str) -> bool {
    PRO_SPEAKERS.contains(&speaker)
}

fn normalize_lang_filter(raw: &str) -> String {
    let s = raw.trim().to_lowercase().replace('_', "-");
    let stripped = s.split('-').next().unwrap_or(s.as_str());
    match stripped {
        "english" => "en".to_string(),
        "hindi" => "hi".to_string(),
        "hinglish" => "enhi".to_string(),
        "marathi" => "mr".to_string(),
        "tamil" => "ta".to_string(),
        "telugu" => "te".to_string(),
        "kannada" => "kn".to_string(),
        "bengali" | "bangla" => "bn".to_string(),
        "gujarati" => "gu".to_string(),
        "punjabi" => "pa".to_string(),
        "assamese" => "as".to_string(),
        other => other.to_string(),
    }
}

pub fn list_voices(
    language: Option<&str>,
    domain: Option<&str>,
    query: Option<&str>,
) -> Vec<VoiceInfo> {
    let lang_norm = language.map(normalize_lang_filter);
    let dom_norm = domain.map(|d| d.to_lowercase());
    let q_norm = query.map(|q| q.to_lowercase());

    PRO_SPEAKERS
        .iter()
        .map(|s| parse_speaker(s))
        .filter(|v| {
            if let Some(ref lang) = lang_norm
                && !lang.is_empty()
                && v.lang_tag != *lang
                && !(lang == "hi" && v.lang_tag == "enhi")
                && !(lang == "en" && v.lang_tag == "enhi")
            {
                return false;
            }
            if let Some(ref dom) = dom_norm
                && !dom.is_empty()
                && !v.style.contains(dom.as_str())
            {
                return false;
            }
            if let Some(ref q) = q_norm
                && !q.is_empty()
                && !v.id.to_lowercase().contains(q.as_str())
            {
                return false;
            }
            true
        })
        .collect()
}

/// Default narration/edtech speaker per language (Hindi fallback `roopa_hi_narration`
/// for `ml-IN` and `od-IN`, which have no native Pro voices yet).
pub fn recommended_reader(language_code: &str) -> &'static str {
    match language_code {
        "en-IN" => "shubh_en_audiobook",
        "hi-IN" => "shruti_hi_edtech",
        "mr-IN" => "mrunal_mr_narration",
        "ta-IN" => "gokul_ta_narration",
        "te-IN" => "kavitha_te_narration",
        "kn-IN" => "suchitra_kn_narration",
        "bn-IN" => "arnab_bn_conversation",
        "as-IN" => "kangkana_as_conversational",
        "gu-IN" => "pooja_gu_conversational",
        "pa-IN" => "harpreet_pa_narration",
        "ml-IN" | "od-IN" => "roopa_hi_narration",
        _ => "shubh_en_audiobook",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_all_224_verified_pro_speakers() {
        assert_eq!(PRO_SPEAKERS.len(), 224);
        assert!(is_valid_pro_speaker("shubh_en_audiobook"));
        assert!(is_valid_pro_speaker("pooja_gu_conversational"));
        assert!(is_valid_pro_speaker("kangkana_as_conversational"));
        assert!(!is_valid_pro_speaker("nonexistent_voice"));
    }

    #[test]
    fn filtering_by_language_and_domain_works() {
        let gu = list_voices(Some("gu-IN"), None, None);
        assert_eq!(gu.len(), 3);
        let audiobooks = list_voices(None, Some("audiobook"), None);
        assert_eq!(audiobooks.len(), 1);
        assert_eq!(audiobooks[0].id, "shubh_en_audiobook");
    }

    #[test]
    fn every_supported_language_maps_to_valid_pro_reader() {
        assert_eq!(SUPPORTED_LANGUAGES.len(), 12);
        assert_eq!(recommended_reader("as-IN"), "kangkana_as_conversational");
        for lang in SUPPORTED_LANGUAGES {
            let reader = recommended_reader(lang.code);
            assert!(
                is_valid_pro_speaker(reader),
                "reader {reader} for {} must be valid",
                lang.code
            );
        }
    }
}
