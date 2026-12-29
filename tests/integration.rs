#[cfg(feature = "companion")]
use axum::routing::get;
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
};
use base64::Engine;
#[cfg(feature = "companion")]
use bulbul_safe::SarvamCompanionClient;
use bulbul_safe::{
    ApiMode, BulbulError, BulbulSafeClient, ChunkOptions, CircuitState, ClientConfig,
    SanitizeOptions, SpeakOptions, chunk_text, compute_wer_cer, sanitize_for_bulbul,
};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;
use tokio::net::TcpListener;

fn make_wav_bytes(samples: &[i16], sr: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

async fn spawn_mock(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

#[derive(Clone)]
struct ConcurrencyState {
    in_flight: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    wav_b64: String,
}

#[tokio::test]
async fn aimd_caps_concurrency_at_four() {
    let st = ConcurrencyState {
        in_flight: Arc::new(AtomicUsize::new(0)),
        peak: Arc::new(AtomicUsize::new(0)),
        wav_b64: base64::engine::general_purpose::STANDARD
            .encode(make_wav_bytes(&[1000i16; 1200], 22050)),
    };
    let app = Router::new()
        .route(
            "/text-to-speech",
            post(|State(s): State<ConcurrencyState>| async move {
                let cur = s.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                s.peak.fetch_max(cur, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(60)).await;
                s.in_flight.fetch_sub(1, Ordering::SeqCst);
                Json(json!({
                    "request_id": "mock_req_conc",
                    "audios": [s.wav_b64],
                    "warnings": []
                }))
            }),
        )
        .with_state(st.clone());

    let base_url = spawn_mock(app).await;
    let mut cfg = ClientConfig::new("mock_key");
    cfg.base_url = base_url;
    cfg.max_in_flight = 4;
    let client = BulbulSafeClient::new(cfg).unwrap();

    let mut handles = Vec::new();
    for i in 0..8 {
        let c = client.clone();
        handles.push(tokio::spawn(async move {
            c.synthesize_chunk(&format!("chunk {i}"), &SpeakOptions::default())
                .await
        }));
    }
    for h in handles {
        h.await.unwrap().unwrap();
    }
    assert!(st.peak.load(Ordering::SeqCst) <= 4);
    assert!(st.peak.load(Ordering::SeqCst) >= 2);
}

#[tokio::test]
async fn retries_429_and_reduces_aimd_limit_without_starving_slot() {
    let calls = Arc::new(AtomicUsize::new(0));
    let wav_b64 =
        base64::engine::general_purpose::STANDARD.encode(make_wav_bytes(&[2000i16; 1200], 22050));

    let calls_c = calls.clone();
    let app = Router::new().route(
        "/text-to-speech",
        post(move || {
            let calls_inner = calls_c.clone();
            let b64 = wav_b64.clone();
            async move {
                let n = calls_inner.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    return (
                        StatusCode::TOO_MANY_REQUESTS,
                        [("retry-after", "0")],
                        "rate limited",
                    )
                        .into_response();
                }
                if n == 1 {
                    return (StatusCode::SERVICE_UNAVAILABLE, "transient").into_response();
                }
                Json(json!({
                    "request_id": "mock_retry_ok",
                    "audios": [b64],
                    "warnings": []
                }))
                .into_response()
            }
        }),
    );

    let base_url = spawn_mock(app).await;
    let mut cfg = ClientConfig::new("mock_key");
    cfg.base_url = base_url;
    cfg.max_in_flight = 4;
    cfg.max_retries = 3;
    let client = BulbulSafeClient::new(cfg).unwrap();

    let (_, report, _) = client
        .synthesize_chunk("retry me", &SpeakOptions::default())
        .await
        .unwrap();
    assert_eq!(report.retries, 2);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert!(client.aimd_limit().await < 4);
}

#[tokio::test]
async fn circuit_breaker_opens_on_503_storm_and_recovers_via_half_open() {
    let fail = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let wav_b64 =
        base64::engine::general_purpose::STANDARD.encode(make_wav_bytes(&[1000i16; 800], 22050));
    let fail_c = fail.clone();
    let app = Router::new().route(
        "/text-to-speech",
        post(move || {
            let f = fail_c.clone();
            let b64 = wav_b64.clone();
            async move {
                if f.load(Ordering::SeqCst) {
                    (StatusCode::SERVICE_UNAVAILABLE, "down").into_response()
                } else {
                    Json(json!({ "request_id": "mock_cb_ok", "audios": [b64] })).into_response()
                }
            }
        }),
    );

    let base_url = spawn_mock(app).await;
    let mut cfg = ClientConfig::new("mock_key");
    cfg.base_url = base_url;
    cfg.max_retries = 0;
    cfg.circuit_window = 8;
    cfg.circuit_failure_rate = 0.5;
    cfg.circuit_cooldown = Duration::from_millis(120);
    let client = BulbulSafeClient::new(cfg).unwrap();

    for _ in 0..4 {
        let _ = client
            .synthesize_chunk("hi", &SpeakOptions::default())
            .await;
    }
    assert_eq!(client.circuit_state().await, CircuitState::Open);

    let open_err = client
        .synthesize_chunk("hi", &SpeakOptions::default())
        .await;
    assert!(matches!(open_err, Err(BulbulError::CircuitOpen { .. })));

    fail.store(false, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(160)).await;
    client
        .synthesize_chunk("hi", &SpeakOptions::default())
        .await
        .unwrap();
    client
        .synthesize_chunk("hi", &SpeakOptions::default())
        .await
        .unwrap();
    assert_eq!(client.circuit_state().await, CircuitState::Closed);
}

#[tokio::test]
async fn streaming_callback_receives_chunks_and_parses_warnings_header() {
    let app = Router::new().route(
        "/text-to-speech/stream",
        post(|| async move {
            let mut headers = HeaderMap::new();
            headers.insert("x-request-id", "mock_stream_id".parse().unwrap());
            headers.insert("x-tts-warnings", "[\"test_warning\"]".parse().unwrap());
            (headers, vec![1u8, 2, 3, 4, 5])
        }),
    );
    let base_url = spawn_mock(app).await;
    let mut cfg = ClientConfig::new("mock_key");
    cfg.base_url = base_url;
    let client = BulbulSafeClient::new(cfg).unwrap();

    let mut received = Vec::new();
    let (report, _) = client
        .synthesize_stream_with_callback(
            "stream test",
            &SpeakOptions {
                mode: ApiMode::Stream,
                ..Default::default()
            },
            |chunk| received.extend_from_slice(chunk),
        )
        .await
        .unwrap();
    assert_eq!(received, vec![1, 2, 3, 4, 5]);
    assert_eq!(report.request_id.as_deref(), Some("mock_stream_id"));
    assert_eq!(report.warnings, vec!["test_warning".to_string()]);
}

#[tokio::test]
async fn headroom_ceiling_reports_raw_clipping_and_attenuates_output() {
    let clipped_wav = make_wav_bytes(&[0, 18000, 32767, -32768, 12000], 22050);
    let wav_b64 = base64::engine::general_purpose::STANDARD.encode(clipped_wav);
    let app = Router::new().route(
        "/text-to-speech",
        post(move || {
            let b64 = wav_b64.clone();
            async move { Json(json!({ "request_id": "mock_clip", "audios": [b64] })) }
        }),
    );
    let base_url = spawn_mock(app).await;
    let mut cfg = ClientConfig::new("mock_key");
    cfg.base_url = base_url;
    let client = BulbulSafeClient::new(cfg).unwrap();

    let res = client
        .speak(
            "clip test",
            &SpeakOptions {
                use_crossfade: false,
                normalize_headroom: true,
                headroom_ceiling_dbfs: -0.8,
                ..Default::default()
            },
            false,
        )
        .await
        .unwrap();
    let clip = res.clipping.unwrap();
    assert_eq!(clip.raw_clipped_samples, 2);
    assert_eq!(clip.clipped_samples, 0);
    assert!(res.telemetry.headroom_applied);
}

#[cfg(feature = "companion")]
#[tokio::test]
async fn document_ai_parse_submits_polls_and_skips_page_chrome() {
    let polls = Arc::new(AtomicUsize::new(0));
    let polls_c = polls.clone();
    let app = Router::new()
        .route(
            "/doc-ai/v1/job/parse",
            post(|| async move { Json(json!({ "job_id": "job_mock_1" })) }),
        )
        .route(
            "/doc-ai/v1/job/{id}/status",
            get(move || {
                let p = polls_c.clone();
                async move {
                    let n = p.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        (StatusCode::SERVICE_UNAVAILABLE, "poll hiccup").into_response()
                    } else if n == 1 {
                        Json(json!({ "status": "processing" })).into_response()
                    } else {
                        Json(json!({ "status": "completed" })).into_response()
                    }
                }
            }),
        )
        .route(
            "/doc-ai/v1/job/{id}/results",
            get(|| async move {
                Json(json!({
                    "usage": { "pages_processed": 1 },
                    "documents": [{
                        "warnings": [],
                        "pages": [{
                            "page_num": 1,
                            "blocks": [
                                { "reading_order": 0, "type": "header", "text": "NCERT Running Header" },
                                { "reading_order": 2, "type": "paragraph", "text": "Second line." },
                                { "reading_order": 1, "type": "paragraph", "text": "First line." }
                            ]
                        }]
                    }]
                }))
            }),
        );

    let base_url = spawn_mock(app).await;
    let client = SarvamCompanionClient::with_base_url("mock_key", base_url).unwrap();
    let parsed = client
        .parse_document_with_poll(
            b"%PDF-mock".to_vec(),
            "ch.pdf",
            "application/pdf",
            "en-IN",
            5,
            5,
        )
        .await
        .unwrap();
    assert_eq!(parsed.blocks_count, 2);
    assert_eq!(parsed.text, "First line.\n\nSecond line.");
}

#[test]
fn shared_parity_fixture_passes_in_rust() {
    let raw = std::fs::read_to_string("fixtures/parity.json").unwrap();
    let fixture: serde_json::Value = serde_json::from_str(&raw).unwrap();

    for case in fixture["sanitize_cases"].as_array().unwrap() {
        let lang = case
            .get("lang")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let out = sanitize_for_bulbul(
            case["input"].as_str().unwrap(),
            &SanitizeOptions {
                language_code: lang,
                ..Default::default()
            },
        );
        for needle in case["must_contain"].as_array().unwrap() {
            assert!(
                out.text.contains(needle.as_str().unwrap()),
                "case {} missing {:?} in {:?}",
                case["id"],
                needle,
                out.text
            );
        }
        for bad in case["must_not_contain"].as_array().unwrap() {
            assert!(
                !out.text.contains(bad.as_str().unwrap()),
                "case {} unexpectedly contained {:?} in {:?}",
                case["id"],
                bad,
                out.text
            );
        }
    }

    for case in fixture["chunk_cases"].as_array().unwrap() {
        let max_chars = case["max_chars"].as_u64().unwrap() as usize;
        let chunks = chunk_text(
            case["text"].as_str().unwrap(),
            &ChunkOptions {
                max_chars,
                carry_emotion: true,
            },
        );
        assert!(chunks.len() >= case["min_chunks"].as_u64().unwrap() as usize);
        if let Some(mx) = case["max_chunks"].as_u64() {
            assert!(chunks.len() <= mx as usize);
        }
        for c in chunks {
            assert!(c.chars <= max_chars);
        }
    }

    for case in fixture["wer_cases"].as_array().unwrap() {
        let m = compute_wer_cer(
            case["reference"].as_str().unwrap(),
            case["hypothesis"].as_str().unwrap(),
        );
        assert_eq!(m.wer, case["expected_wer"].as_f64().unwrap());
        assert_eq!(m.cer, case["expected_cer"].as_f64().unwrap());
    }

    for case in fixture["refine_cases"].as_array().unwrap() {
        let opts = bulbul_safe::RefineOptions {
            mode: bulbul_safe::RefineMode::parse(case["mode"].as_str().unwrap()),
            language_code: "en-IN".into(),
            strict_numbers: true,
        };
        let got: Vec<String> = bulbul_safe::verify_refinement(
            case["original"].as_str().unwrap(),
            case["candidate"].as_str().unwrap(),
            &opts,
        )
        .into_iter()
        .map(|v| v.rule_id)
        .collect();
        let expected: Vec<String> = case["expected_violations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert_eq!(got, expected, "refine_case {}", case["id"]);
    }

    for case in fixture["repetition_cases"].as_array().unwrap() {
        let got = bulbul_safe::detect_repetition_loops(
            case["reference"].as_str().unwrap(),
            case["hypothesis"].as_str().unwrap(),
        );
        let expected: Vec<String> = case["expected_flags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert_eq!(got, expected, "repetition_case {}", case["id"]);
    }
}

#[test]
fn upgraded_indian_domain_scenarios_sanitize_and_chunk_cleanly() {
    // 1. Hindi IRCTC announcement
    let hi = sanitize_for_bulbul(
        "यात्रीगण कृपया ध्यान दें | दिल्ली-मुंबई राजधानी एक्सप्रेस का किराया ₹2,450 है और ऑनलाइन बुकिंग पर 5% छूट मिलती है। तापमान 38°C है। Dr. शर्मा ने अपील की।",
        &SanitizeOptions {
            language_code: Some("hi-IN".into()),
            ..Default::default()
        },
    );
    assert!(hi.text.contains('।'), "{}", hi.text);
    assert!(hi.text.contains("2,450 रुपये"), "{}", hi.text);
    assert!(hi.text.contains("5 प्रतिशत"), "{}", hi.text);
    assert!(hi.text.contains("38 डिग्री सेल्सियस"), "{}", hi.text);
    assert!(hi.text.contains("डॉक्टर"), "{}", hi.text);
    assert!(!hi.text.contains("rupees"), "{}", hi.text);

    // 2. Varanasi dawn whisper carry across chunks
    let story = "<whisper>सुबह के पाँच बजे दशाश्वमेध घाट पर कोहरा धीरे-धीरे गंगा की लहरों से उठ रहा था। दूर मंदिर की घंटियाँ और नाव के चप्पुओं की आहट पुराने शहर को जगा रही थीं।</whisper> तभी सूरज की पहली किरण फूट पड़ी!";
    let chunks = chunk_text(
        story,
        &ChunkOptions {
            max_chars: 140,
            carry_emotion: true,
        },
    );
    assert!(chunks.len() >= 2);
    for c in &chunks {
        assert!(c.chars <= 140, "chunk overflow: {}", c.chars);
        assert!(!c.text.contains("<whisper> </whisper>"));
    }

    // 3. Tamil passthrough
    let ta = sanitize_for_bulbul(
        "<b>அறிவிப்பு:</b> வெப்பநிலை 100°C, விலை ₹500 &amp; 12% தள்ளுபடி. [YAWN]",
        &SanitizeOptions {
            language_code: Some("ta-IN".into()),
            ..Default::default()
        },
    );
    assert!(ta.text.contains("100°C"), "{}", ta.text);
    assert!(ta.text.contains("₹500 & 12%"), "{}", ta.text);
    assert!(!ta.text.contains("<b>") && !ta.text.contains("[YAWN]"));
    assert!(
        !ta.text.contains("rupees") && !ta.text.contains("Celsius") && !ta.text.contains(" and ")
    );

    // 4. Messy OCR Markdown table
    let ocr = sanitize_for_bulbul(
        "## [NCERT] Metals\n| Element | Temp | Cost |\n| --- | --- | --- |\n| Copper | 2562°C | ₹840 |",
        &SanitizeOptions {
            language_code: Some("en-IN".into()),
            ..Default::default()
        },
    );
    assert!(ocr.text.contains("[NCERT]"), "{}", ocr.text);
    assert!(ocr.text.contains("2562 degrees Celsius"), "{}", ocr.text);
    assert!(
        ocr.text.contains("eight hundred forty rupees"),
        "{}",
        ocr.text
    );

    // 5. Malayalam cross-voice fallback
    let client = BulbulSafeClient::new(ClientConfig::new("mock")).unwrap();
    let prep = client.prepare_request(
        "നമസ്കാരം!",
        &SpeakOptions {
            language_code: "ml-IN".into(),
            ..Default::default()
        },
    );
    assert_eq!(prep.payload.speaker, "roopa_hi_narration");

    // 6. ModelSpec::effective_chunk_chars for v4-flash
    let flash_spec = bulbul_safe::ModelSpec::for_model("bulbul:v4-flash");
    assert_eq!(flash_spec.effective_chunk_chars(440), 1800);
    assert_eq!(flash_spec.effective_chunk_chars(900), 900);
}

#[cfg(feature = "companion")]
#[tokio::test]
async fn embeddings_sort_by_index_and_refiner_falls_back_on_violation() {
    use bulbul_safe::{RefineMode, RefineOptions, SanitizeOptions, SarvamCompanionClient};

    let calls = Arc::new(AtomicUsize::new(0));
    let calls_ref = calls.clone();
    let app = Router::new()
        .route(
            "/v2/embeddings",
            post(|| async move {
                Json(json!({
                    "data": [
                        { "index": 2, "embedding": [0.0, 1.0] },
                        { "index": 0, "embedding": [1.0, 0.0] },
                        { "index": 1, "embedding": [0.9, 0.1] }
                    ]
                }))
            }),
        )
        .route(
            "/v2/chat/completions",
            post(move || {
                let c = calls_ref.clone();
                async move {
                    let n = c.fetch_add(1, Ordering::SeqCst);
                    let content = if n == 0 {
                        // Valid refinement keeping numeric tokens verbatim
                        "The transformation near Saint Xavier's cost rupees 1,25,000 on 14/08/2026."
                    } else {
                        // Hallucinated number + injected emotion tag -> MUST trigger fallback
                        "<angry>The transformation near Saint Xavier's cost rupees 9,99,999 on 14/08/2026.</angry>"
                    };
                    Json(json!({
                        "choices": [{ "message": { "content": content } }]
                    }))
                }
            }),
        );

    let base_url = spawn_mock(app).await;
    let client = SarvamCompanionClient::with_base_url("mock_key", base_url).unwrap();

    // 1. Out-of-order embeddings must be sorted by `index` so index 0 is returned first
    let vecs = client
        .embed(&["q".into(), "p1".into(), "p2".into()])
        .await
        .unwrap();
    assert_eq!(vecs.len(), 3);
    assert_eq!(vecs[0], vec![1.0, 0.0]);
    assert_eq!(vecs[1], vec![0.9, 0.1]);
    assert_eq!(vecs[2], vec![0.0, 1.0]);

    // 2. Valid LLM refinement accepted
    let input = "The trans-formation near St. Xavier's cost Rs. 1,25,000 on 14/08/2026.";
    let ok = client
        .refine_for_tts(
            input,
            &RefineOptions {
                mode: RefineMode::Spoken,
                language_code: "en-IN".into(),
                strict_numbers: true,
            },
            &SanitizeOptions::default(),
        )
        .await;
    assert!(ok.used_llm, "{ok:?}");
    assert!(ok.violations.is_empty());
    assert!(ok.text.contains("Saint Xavier's"));

    // 3. Altered number + injected tag triggers deterministic fallback
    let bad = client
        .refine_for_tts(
            input,
            &RefineOptions {
                mode: RefineMode::Spoken,
                language_code: "en-IN".into(),
                strict_numbers: true,
            },
            &SanitizeOptions::default(),
        )
        .await;
    assert!(!bad.used_llm, "{bad:?}");
    assert!(bad.fallback_reason.is_some());
    assert!(!bad.violations.is_empty());
    assert!(bad.text.contains("one lakh twenty-five thousand rupees"));
    assert!(!bad.text.contains("<angry>"));
}

#[cfg(feature = "companion")]
#[tokio::test]
async fn prism_ranked_fallback_and_saaras_mode_wiring() {
    let captured_mode = Arc::new(tokio::sync::Mutex::new(String::new()));
    let mode_ref = captured_mode.clone();

    let app = Router::new()
        .route(
            "/v2/systemone",
            post(|| async {
                Json(json!({
                    "answers": {
                        "domain": { "choice": "conversational", "confidence": 0.91, "probabilities": { "conversational": 0.91 } },
                        "has_stem": { "noul": 0.12 },
                        "tts_hazard": { "score": 0.4 }
                    },
                    "usage": { "input_tokens": 22 }
                }))
            }),
        )
        .route(
            "/speech-to-text",
            post(move |body: axum::body::Bytes| {
                let m = mode_ref.clone();
                async move {
                    let s = String::from_utf8_lossy(&body).to_string();
                    *m.lock().await = s;
                    Json(json!({ "transcript": "hello world" }))
                }
            }),
        );

    let base_url = spawn_mock(app).await;
    let client = SarvamCompanionClient::with_base_url("mock_key", base_url).unwrap();

    // Bengali has *_bn_conversation (not *_conversational); ranked fallback must pick it cleanly.
    let prism = client
        .prism_analyze_tts("নমস্কার বন্ধু", "bn-IN")
        .await
        .unwrap();
    assert!(
        prism.recommended_speaker.contains("_bn_"),
        "expected native bn voice, got {}",
        prism.recommended_speaker
    );

    // transcribe_with_mode must send mode field in multipart form
    let tx = client
        .transcribe_with_mode(
            make_wav_bytes(&[1000; 200], 22050),
            "test.wav",
            "audio/wav",
            Some("en-IN"),
            Some("verbatim"),
        )
        .await
        .unwrap();
    assert_eq!(tx.transcript, "hello world");
    let raw = captured_mode.lock().await;
    assert!(
        raw.contains("verbatim"),
        "missing mode field in multipart: {raw}"
    );
}

#[cfg(feature = "companion")]
#[tokio::test]
async fn dictate_and_translate_sticky_fallback_work() {
    use bulbul_safe::TranslateStyle;
    let translate_models = Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
    let tm_ref = translate_models.clone();

    let app = Router::new()
        .route(
            "/v2/dictate",
            post(|| async {
                Json(json!({
                    "text": "Today we study physics.",
                    "transcript": "uh today we study physics",
                    "language_code": "en-IN",
                    "model": "dictate-v1",
                    "request_id": "dict_mock_1",
                    "corrections": [{"from": "uh ", "to": ""}]
                }))
            }),
        )
        .route(
            "/translate",
            post(move |Json(body): Json<serde_json::Value>| {
                let tm = tm_ref.clone();
                async move {
                    let model = body["model"].as_str().unwrap_or("").to_string();
                    tm.lock().await.push(model.clone());
                    if model == "mayura:v1" {
                        (StatusCode::BAD_REQUEST, "language not supported").into_response()
                    } else {
                        Json(json!({ "translated_text": "नमस्कार दोस्त" })).into_response()
                    }
                }
            }),
        );

    let base_url = spawn_mock(app).await;
    let client = SarvamCompanionClient::with_base_url("mock_key", base_url).unwrap();

    let dict = client
        .dictate(
            b"fake-audio".to_vec(),
            "d.webm",
            "audio/webm",
            Some("en-IN"),
            None,
        )
        .await
        .unwrap();
    assert_eq!(dict.text, "Today we study physics.");
    assert_eq!(dict.corrections.len(), 1);

    // Use two paragraphs whose combined length exceeds the 850-char mayura:v1 chunk cap
    // so sticky fallback is exercised across separate /translate requests.
    let long_first = "Hello friend. ".repeat(60);
    let t1 = client
        .translate_with_style(
            &format!("{long_first}\n\nHello again"),
            "en-IN",
            "as-IN",
            TranslateStyle::CodeMixed,
        )
        .await
        .unwrap();
    assert_eq!(t1, "नमस्कार दोस्त\n\nनमस्कार दोस्त");
    // Sticky fallback across paragraphs within a call: mayura:v1 -> sarvam-translate:v1, then straight to sarvam-translate:v1.
    let seen = translate_models.lock().await.clone();
    assert_eq!(
        seen,
        vec!["mayura:v1", "sarvam-translate:v1", "sarvam-translate:v1"]
    );
}
