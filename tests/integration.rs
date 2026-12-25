//! Deterministic mock-HTTP integration tests for `bulbul-safe`.
//! Verifies concurrency semaphore capping, 429/503 retry backoff,
//! headroom clipping attenuation, and incremental HTTP streaming callbacks
//! without making any external network calls.

use axum::{
    Json, Router,
    body::Body,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::Engine;
use bulbul_safe::{
    BulbulSafeClient, ClientConfig, SarvamCompanionClient, SpeakOptions, inspect_wav_clipping,
};
use futures_util::stream;
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;
use tokio::net::TcpListener;

fn make_pcm_wav(samples: &[i16], sr: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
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

#[tokio::test]
async fn semaphore_caps_concurrency_at_four() {
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let wav_b64 =
        base64::engine::general_purpose::STANDARD.encode(make_pcm_wav(&[1200; 2200], 22050));

    let a_cl = active.clone();
    let p_cl = peak.clone();
    let app = Router::new().route(
        "/text-to-speech",
        post(move || {
            let a = a_cl.clone();
            let p = p_cl.clone();
            let b64 = wav_b64.clone();
            async move {
                let cur = a.fetch_add(1, Ordering::SeqCst) + 1;
                p.fetch_max(cur, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(60)).await;
                a.fetch_sub(1, Ordering::SeqCst);
                Json(json!({
                    "request_id": "req_sem",
                    "audios": [b64],
                    "warnings": null
                }))
            }
        }),
    );

    let base_url = spawn_mock(app).await;
    let mut cfg = ClientConfig::new("mock_key");
    cfg.base_url = base_url;
    cfg.max_in_flight = 4;
    let client = BulbulSafeClient::new(cfg).unwrap();

    // Generate enough sentences to force 10 separate chunks at max_chars=80
    let text = (1..=10)
        .map(|i| {
            format!("Sentence number {i} contains enough words to stay in its own chunk cleanly.")
        })
        .collect::<Vec<_>>()
        .join(" ");

    let res = client
        .speak(
            &text,
            &SpeakOptions {
                max_chars: 80,
                ..Default::default()
            },
            false,
        )
        .await
        .unwrap();

    assert!(
        res.chunks.len() >= 10,
        "expected >=10 chunks, got {}",
        res.chunks.len()
    );
    assert!(
        peak.load(Ordering::SeqCst) <= 4,
        "peak concurrency exceeded 4: {}",
        peak.load(Ordering::SeqCst)
    );
    assert_eq!(res.telemetry.total_chunks, res.chunks.len());
    assert_eq!(res.telemetry.max_in_flight, 4);
    assert!(res.clipping.is_some());
}

#[tokio::test]
async fn retries_429_and_503_with_backoff_and_succeeds() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let wav_b64 =
        base64::engine::general_purpose::STANDARD.encode(make_pcm_wav(&[800; 1000], 22050));

    let att = attempts.clone();
    let app = Router::new().route(
        "/text-to-speech",
        post(move || {
            let a = att.clone();
            let b64 = wav_b64.clone();
            async move {
                let n = a.fetch_add(1, Ordering::SeqCst) + 1;
                if n == 1 {
                    let mut headers = HeaderMap::new();
                    headers.insert("retry-after", "0".parse().unwrap());
                    return (
                        StatusCode::TOO_MANY_REQUESTS,
                        headers,
                        Json(json!({ "error": { "message": "too many requests" } })),
                    )
                        .into_response();
                }
                if n == 2 {
                    return (
                        StatusCode::SERVICE_UNAVAILABLE,
                        Json(json!({ "error": { "message": "busy" } })),
                    )
                        .into_response();
                }
                (
                    StatusCode::OK,
                    Json(json!({
                        "request_id": "req_retry_ok",
                        "audios": [b64],
                        "warnings": ["test warning"]
                    })),
                )
                    .into_response()
            }
        }),
    );

    let base_url = spawn_mock(app).await;
    let mut cfg = ClientConfig::new("mock_key");
    cfg.base_url = base_url;
    cfg.max_retries = 3;
    let client = BulbulSafeClient::new(cfg).unwrap();

    let res = client
        .speak(
            "Simple retry test sentence.",
            &SpeakOptions::default(),
            false,
        )
        .await
        .unwrap();

    assert_eq!(attempts.load(Ordering::SeqCst), 3);
    assert_eq!(res.telemetry.total_retries, 2);
    assert_eq!(res.request_ids, vec!["req_retry_ok"]);
    assert_eq!(res.warnings, vec!["test warning"]);
}

#[tokio::test]
async fn headroom_ceiling_reports_raw_clipping_and_attenuates_output() {
    let clipped = make_pcm_wav(&[0, 15000, 32767, -32768, 32766, -12000], 22050);
    let b64 = base64::engine::general_purpose::STANDARD.encode(clipped);

    let app = Router::new().route(
        "/text-to-speech",
        post(move || {
            let payload = b64.clone();
            async move {
                Json(json!({
                    "request_id": "req_clip",
                    "audios": [payload],
                    "warnings": null
                }))
            }
        }),
    );

    let base_url = spawn_mock(app).await;
    let mut cfg = ClientConfig::new("mock_key");
    cfg.base_url = base_url;
    let client = BulbulSafeClient::new(cfg).unwrap();

    let res = client
        .speak(
            "Loud shout test!",
            &SpeakOptions {
                normalize_headroom: true,
                headroom_ceiling_dbfs: -0.8,
                ..Default::default()
            },
            false,
        )
        .await
        .unwrap();

    assert!(res.telemetry.headroom_applied);
    let clip_meta = res.clipping.expect("expected clipping report");
    assert_eq!(clip_meta.raw_clipped_samples, 3);
    assert!(clip_meta.raw_peak >= 0.999);
    assert_eq!(clip_meta.clipped_samples, 0);
    assert!(clip_meta.peak < 0.92);
    let report = inspect_wav_clipping(&res.audio).unwrap();
    assert_eq!(report.clipped_samples, 0);
    assert!(report.peak < 0.92);
    assert!(res.repairs.iter().any(|r| r.contains("headroom ceiling")));
    assert!(
        res.repairs
            .iter()
            .any(|r| r.contains("raw source clipped samples: 3"))
    );
}

#[tokio::test]
async fn document_ai_parse_submits_polls_and_orders_blocks() {
    let status_polls = Arc::new(AtomicUsize::new(0));
    let polls_cl = status_polls.clone();

    let app = Router::new()
        .route(
            "/doc-ai/v1/job/parse",
            post(|| async {
                (
                    StatusCode::CREATED,
                    Json(json!({
                        "job_id": "job_doc_1",
                        "status": "pending",
                        "run_id": "run_1"
                    })),
                )
            }),
        )
        .route(
            "/doc-ai/v1/job/job_doc_1/status",
            get(move || {
                let polls = polls_cl.clone();
                async move {
                    let n = polls.fetch_add(1, Ordering::SeqCst) + 1;
                    let st = if n < 2 { "pending" } else { "completed" };
                    Json(json!({ "job_id": "job_doc_1", "status": st }))
                }
            }),
        )
        .route(
            "/doc-ai/v1/job/job_doc_1/results",
            get(|| async {
                Json(json!({
                    "job_id": "job_doc_1",
                    "type": "digitise",
                    "status": "completed",
                    "usage": { "pages_processed": 2 },
                    "documents": [{
                        "warnings": ["minor skew"],
                        "pages": [
                            {
                                "page_num": 2,
                                "blocks": [
                                    { "reading_order": 2, "text": "Second on page 2." },
                                    { "reading_order": 1, "text": "First on page 2." }
                                ]
                            },
                            {
                                "page_num": 1,
                                "blocks": [
                                    { "reading_order": 2, "text": "   " },
                                    { "reading_order": 1, "text": "Chapter 1 Heading." }
                                ]
                            }
                        ]
                    }]
                }))
            }),
        );

    let base_url = spawn_mock(app).await;
    let client = SarvamCompanionClient::with_base_url("mock_key", base_url).unwrap();
    let out = client
        .parse_document_with_poll(
            b"%PDF-1.4 fake".to_vec(),
            "chapter.pdf",
            "application/pdf",
            "en-IN",
            0,
            5,
        )
        .await
        .unwrap();

    assert_eq!(out.job_id, "job_doc_1");
    assert_eq!(out.pages_processed, 2);
    assert_eq!(out.blocks_count, 3);
    assert_eq!(
        out.text,
        "Chapter 1 Heading.\n\nFirst on page 2.\n\nSecond on page 2."
    );
    assert_eq!(out.warnings, vec!["minor skew"]);
    assert_eq!(status_polls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn streaming_callback_receives_chunks_and_parses_warnings_header() {
    let app = Router::new().route(
        "/text-to-speech/stream",
        post(|| async {
            let parts = vec![
                Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"chunk1-")),
                Ok(axum::body::Bytes::from_static(b"chunk2-")),
                Ok(axum::body::Bytes::from_static(b"chunk3")),
            ];
            Response::builder()
                .status(StatusCode::OK)
                .header("content-type", "audio/mpeg")
                .header("x-request-id", "req_stream_1")
                .header("x-tts-warnings", r#"["mapped tag"]"#)
                .body(Body::from_stream(stream::iter(parts)))
                .unwrap()
        }),
    );

    let base_url = spawn_mock(app).await;
    let mut cfg = ClientConfig::new("mock_key");
    cfg.base_url = base_url;
    let client = BulbulSafeClient::new(cfg).unwrap();

    let mut received = Vec::new();
    let mut chunk_count = 0usize;
    let (report, _guards) = client
        .synthesize_stream_with_callback("Stream test.", &SpeakOptions::default(), |bytes| {
            chunk_count += 1;
            received.extend_from_slice(bytes);
        })
        .await
        .unwrap();

    assert!(chunk_count >= 1);
    assert_eq!(received, b"chunk1-chunk2-chunk3");
    assert_eq!(report.request_id.as_deref(), Some("req_stream_1"));
    assert_eq!(report.warnings, vec!["mapped tag"]);
}
