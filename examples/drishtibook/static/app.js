const STORAGE_KEY = "drishtibook_sarvam_key";
const STATE_KEY = "drishtibook_reader_state_v2";

const SAMPLES = [
  {
    label: "NCERT Science (Formulas + °C)",
    lang: "en-IN",
    text: "## Chapter 10: Light — Reflection and Refraction\n\nWhen a ray of light travels from air into glass, it bends toward the normal. The mirror formula connects object distance u, image distance v, and focal length f: 1/v + 1/u = 1/f.\n\n**Key Law:** The angle of incidence is always equal to the angle of reflection. For a spherical mirror, if the radius of curvature is 20 cm, then f = 10 cm. Notice also that water freezes at 0°C and boils at 100°C, and kinetic energy grows as v^2 (so doubling speed makes energy ≥ 4× higher).",
  },
  {
    label: "Indian History (1857)",
    lang: "en-IN",
    text: "On 10 May 1857, sepoys in Meerut rose in rebellion and marched overnight to Delhi. Within weeks, uprisings spread across Kanpur, Lucknow, Jhansi, and Arrah.\n\nRani Lakshmibai of Jhansi, Kunwar Singh of Bihar, and Begum Hazrat Mahal of Awadh became enduring symbols of courage. Although the revolt was eventually suppressed in 1858, it ended the rule of the East India Company and reshaped India's struggle for freedom.",
  },
  {
    label: "CS Notes (HTML + Tag Stress-Test)",
    lang: "en-IN",
    text: "<b>Concurrency &amp; Rate Limits:</b> When calling a production speech API with a limit of 4 in-flight requests, firing 5 requests in parallel causes HTTP 429 errors! [YAWN] (whispering) That is why a semaphore bounding concurrency to ≤ 4 with exponential backoff keeps audio pipelines reliable.\n\nAlways sanitize unsupported HTML tags like <break time='1s'/> before synthesis so screen readers never speak raw markup aloud.",
  },
  {
    label: "हिन्दी अध्याय (Devanagari)",
    lang: "hi-IN",
    text: "सुबह की हल्की धूप में जब हम वाराणसी के पुराने घाटों की ओर निकले, तो चारों तरफ़ मंदिरों की घंटियों और नदी की शांत लहरों की आवाज़ गूँज रही थी। किनारे पर बैठे नाविक अपनी नाव तैयार कर रहे थे।\n\nहमने गरम कुल्हड़ वाली चाय पी और दशाश्वमेध घाट की सीढ़ियों पर बैठकर सूरज को गंगा के पानी पर सुनहरी चमक बिखेरते देखा। उस पल शहर की सारी भागदौड़ थम सी गई थी।",
  },
];

const el = (id) => document.getElementById(id);

let envHasKey = false;
let allVoices = [];
let languages = [];
let scale = 1.0;
let activeChunks = [];
let activeChunkIndex = -1;
let masterAudioEl = null;
let chunkAudioEl = null;
let mediaRecorder = null;
let micChunks = [];
let lastNarration = null;
let lastStudyAid = null;

function announce(msg) {
  el("ariaLive").textContent = msg;
}

function escapeHtml(s) {
  return String(s ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function getHeaders() {
  const h = { "Content-Type": "application/json" };
  const k = sessionStorage.getItem(STORAGE_KEY) || "";
  if (k) h["x-sarvam-api-key"] = k;
  return h;
}

function b64ToBlobUrl(b64, mime) {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return URL.createObjectURL(new Blob([bytes], { type: mime }));
}

function loadSavedState() {
  try {
    return JSON.parse(localStorage.getItem(STATE_KEY) || "{}");
  } catch {
    return {};
  }
}

function saveState() {
  try {
    localStorage.setItem(
      STATE_KEY,
      JSON.stringify({
        chapter: el("chapterInput").value,
        sourceLang: el("sourceLang").value,
        targetLang: el("targetLang").value,
        scale,
        highContrast: document.body.classList.contains("high-contrast"),
        activeChunkIndex,
      })
    );
  } catch {
    // Ignore storage quota errors
  }
}

function updateKeyUI() {
  const pill = el("keyStatus");
  if (sessionStorage.getItem(STORAGE_KEY)) {
    pill.textContent = "Key ready (session)";
    pill.className = "key-pill ok";
  } else if (envHasKey) {
    pill.textContent = "Key ready (.env)";
    pill.className = "key-pill ok";
  } else {
    pill.textContent = "Key not set";
    pill.className = "key-pill missing";
  }
}

async function loadVoices(preferredLang, query = "") {
  const params = new URLSearchParams();
  if (query.trim()) {
    params.set("q", query.trim());
  } else if (preferredLang) {
    const langObj = languages.find((l) => l.code === preferredLang);
    if (langObj && langObj.native_pro_voices) {
      params.set("lang", preferredLang);
    }
  }
  const res = await fetch(`/api/voices?${params.toString()}`);
  const data = await res.json();
  allVoices = data.voices || [];
  el("voiceCount").textContent = String(data.count || 0);

  const sel = el("voiceSelect");
  sel.innerHTML = "";
  const rec = data.recommended_reader;
  allVoices.forEach((v) => {
    const opt = document.createElement("option");
    opt.value = v.id;
    opt.textContent = `${v.id} (${v.lang_tag} · ${v.style})`;
    if (rec && v.id === rec) opt.selected = true;
    sel.appendChild(opt);
  });
}

async function previewVoice() {
  const btn = el("previewVoiceBtn");
  const speaker = el("voiceSelect").value;
  const language_code = el("targetLang").value;
  if (!speaker) return;
  btn.disabled = true;
  const prevLabel = btn.textContent;
  btn.textContent = "Loading...";
  try {
    const res = await fetch("/api/preview-voice", {
      method: "POST",
      headers: getHeaders(),
      body: JSON.stringify({ speaker, language_code }),
    });
    const data = await res.json();
    if (!data.ok) {
      el("narrateStatus").textContent = `Preview failed: ${data.error}`;
      return;
    }
    const url = b64ToBlobUrl(data.audio_base64, data.mime_type);
    const p = el("previewAudio");
    p.src = url;
    p.play().catch(() => {});
    el("narrateStatus").textContent = `Previewed ${speaker} (${data.total_ms} ms)`;
    announce(`Previewing voice ${speaker}`);
  } catch (err) {
    el("narrateStatus").textContent = `Preview error: ${err.message}`;
  } finally {
    btn.disabled = false;
    btn.textContent = prevLabel;
  }
}

function playChunkAt(index) {
  if (!activeChunks.length) return;
  const clamped = Math.max(0, Math.min(activeChunks.length - 1, index));
  activeChunkIndex = clamped;
  saveState();
  const ch = activeChunks[clamped];

  if (masterAudioEl && !masterAudioEl.paused) masterAudioEl.pause();
  if (chunkAudioEl && ch.url) {
    chunkAudioEl.src = ch.url;
    chunkAudioEl.play().catch(() => {});
  }
  document.querySelectorAll(".chunk-btn").forEach((b, i) => {
    b.classList.toggle("active", i === clamped);
    if (i === clamped) b.scrollIntoView({ block: "nearest", behavior: "smooth" });
  });
  announce(`Playing section ${clamped + 1} of ${activeChunks.length}`);
}

function exportOfflineStudyPack() {
  if (!lastNarration) return;
  const aid = lastStudyAid || {};
  const bullets = Array.isArray(aid.summary) ? aid.summary : [];
  const cards = Array.isArray(aid.flashcards) ? aid.flashcards : [];
  const html = `<!doctype html>
<html lang="${escapeHtml(el("targetLang").value)}">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1.0" />
  <title>DrishtiBook Offline Study Pack</title>
  <style>
    body{font-family:system-ui,sans-serif;max-width:820px;margin:0 auto;padding:24px;line-height:1.6;background:#0e1017;color:#f1f3f9}
    h1,h2{color:#fbbf24}
    audio{width:100%;margin:12px 0}
    .card{background:#181c28;border:1px solid #2e344a;border-radius:10px;padding:16px;margin:14px 0}
    details{border-top:1px solid #2e344a;padding:8px 0}
    summary{cursor:pointer;font-weight:600}
  </style>
</head>
<body>
  <h1>DrishtiBook Offline Study Pack</h1>
  <p>Generated with <strong>bulbul-safe (Rust)</strong> · Language: ${escapeHtml(el("targetLang").value)} · Voice: ${escapeHtml(el("voiceSelect").value)}</p>
  <div class="card">
    <h2>Offline Audio</h2>
    <audio controls src="data:${escapeHtml(lastNarration.mime_type)};base64,${lastNarration.audio_base64}"></audio>
  </div>
  <div class="card">
    <h2>Chapter Text (Sanitized for Speech)</h2>
    <p>${escapeHtml(lastNarration.sanitized_text).replace(/\n/g, "<br>")}</p>
  </div>
  ${
    bullets.length || cards.length
      ? `<div class="card">
          <h2>Summary &amp; Active-Recall Flashcards</h2>
          <ul>${bullets.map((b) => `<li>${escapeHtml(b)}</li>`).join("")}</ul>
          ${cards.map((c) => `<details><summary>${escapeHtml(c.q)}</summary><p>${escapeHtml(c.a)}</p></details>`).join("")}
        </div>`
      : ""
  }
</body>
</html>`;
  const blob = new Blob([html], { type: "text/html;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = `drishtibook-study-pack-${el("targetLang").value}.html`;
  a.click();
  URL.revokeObjectURL(url);
  announce("Offline study pack exported.");
}

async function copyBugReport() {
  if (!lastNarration) return;
  const clip = lastNarration.clipping;
  const tel = lastNarration.telemetry;
  const md = [
    `### Bulbul v4 Pro Issue / QA Report (via bulbul-safe)`,
    `- **Language / Voice:** \`${el("targetLang").value}\` / \`${el("voiceSelect").value}\``,
    `- **Request IDs:** \`${(lastNarration.request_ids || []).join(", ") || "n/a"}\``,
    `- **Audio QA:** ${clip ? `duration=${clip.duration_sec}s, peak=${clip.peak}, rms=${clip.rms_db} dB, clipped=${clip.clipped_samples}` : "n/a"}`,
    `- **Telemetry:** ${tel ? `chars=${tel.total_chars}, chunks=${tel.total_chunks}, retries=${tel.total_retries}, headroom_applied=${tel.headroom_applied}` : "n/a"}`,
    `- **API Warnings:** ${JSON.stringify(lastNarration.warnings || [])}`,
    `- **bulbul-safe Repairs:** ${JSON.stringify(lastNarration.repairs || [])}`,
    `- **Observed Issue:** [describe what you heard]`,
  ].join("\n");
  await navigator.clipboard.writeText(md);
  el("narrateStatus").textContent = "Copied bug report Markdown to clipboard!";
}

async function narrateChapter() {
  const text = el("chapterInput").value.trim();
  if (!text) return;
  saveState();

  const btn = el("narrateBtn");
  const status = el("narrateStatus");
  btn.disabled = true;
  status.textContent = "Sanitizing, chunking & narrating via bulbul-safe (Rust)...";
  announce("Converting chapter to accessible audio. Please wait.");

  try {
    const res = await fetch("/api/narrate", {
      method: "POST",
      headers: getHeaders(),
      body: JSON.stringify({
        text,
        source_lang: el("sourceLang").value,
        target_lang: el("targetLang").value,
        speaker: el("voiceSelect").value || null,
        pace: Number(el("paceRange").value),
        loudness: Number(el("loudnessRange").value),
        translate: el("translateCheck").checked,
        normalize_textbook: el("stemCheck").checked,
      }),
    });
    const data = await res.json();
    if (!data.ok) {
      status.textContent = `Error: ${data.error}`;
      announce(`Error: ${data.error}`);
      btn.disabled = false;
      return;
    }

    lastNarration = data;
    const masterUrl = b64ToBlobUrl(data.audio_base64, data.mime_type);
    const dl = el("downloadMaster");
    dl.href = masterUrl;
    dl.style.display = "inline-flex";
    el("exportPackBtn").style.display = "inline-flex";

    activeChunks = (data.chunks || []).map((c) => ({
      ...c,
      url: c.audio_base64 ? b64ToBlobUrl(c.audio_base64, "audio/wav") : null,
    }));
    activeChunkIndex = -1;

    const clip = data.clipping;
    const tel = data.telemetry;
    el("playerArea").className = "audio-box";
    el("playerArea").innerHTML = `
      <div class="row-between">
        <strong>Full Stitched Chapter (${clip ? `${clip.duration_sec}s` : ""} · ${(data.audio_bytes / 1024).toFixed(0)} KB)</strong>
        <span class="pill ok">${data.chunks.length} section${data.chunks.length === 1 ? "" : "s"} · ${data.total_ms} ms</span>
      </div>
      <audio id="masterAudio" controls autoplay src="${masterUrl}"></audio>
      <div class="row" style="margin-top:6px;">
        <button id="prevSecBtn" class="btn btn-secondary" type="button">⏮ Prev (J)</button>
        <button id="nextSecBtn" class="btn btn-secondary" type="button">Next (L) ⏭</button>
        <audio id="chunkAudio" style="display:none;"></audio>
      </div>
      <div class="chunk-list" id="chunkList" role="list" aria-label="Chapter sections"></div>
    `;

    masterAudioEl = el("masterAudio");
    chunkAudioEl = el("chunkAudio");
    chunkAudioEl.onended = () => {
      if (activeChunkIndex + 1 < activeChunks.length) playChunkAt(activeChunkIndex + 1);
    };
    el("prevSecBtn").onclick = () => playChunkAt(activeChunkIndex <= 0 ? 0 : activeChunkIndex - 1);
    el("nextSecBtn").onclick = () => playChunkAt(activeChunkIndex + 1);

    const list = el("chunkList");
    activeChunks.forEach((ch, idx) => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "chunk-btn";
      b.innerHTML = `<div class="chunk-meta">Section ${idx + 1} · ${ch.chars} chars · ${ch.latency_ms} ms</div><div>${escapeHtml(ch.text)}</div>`;
      b.onclick = () => playChunkAt(idx);
      list.appendChild(b);
    });

    const repairs = data.repairs || [];
    const warns = data.warnings || [];
    el("guardLogArea").innerHTML = `
      <div class="card">
        <div class="row-between">
          <h4>🛡️ bulbul-safe Protection Log</h4>
          <button id="copyBugBtn" class="btn btn-ghost" type="button" style="padding:4px 8px;font-size:0.8em;">Copy Bug Report</button>
        </div>
        <div class="row" style="margin-top:8px;">
          ${clip ? `<span class="pill ${clip.clipped_samples === 0 ? "ok" : "warn"}">peak ${clip.peak} · clipped ${clip.clipped_samples}</span>` : ""}
          ${tel ? `<span class="pill">chars ${tel.total_chars}</span><span class="pill">avg ${tel.avg_chunk_ms}ms</span><span class="pill">retries ${tel.total_retries}</span><span class="pill ${tel.headroom_applied ? "ok" : ""}">limiter ${tel.headroom_applied ? "ON" : "idle"}</span>` : ""}
          <span class="pill">repairs ${repairs.length}</span>
          <span class="pill ${warns.length ? "warn" : "ok"}">warnings ${warns.length}</span>
        </div>
        ${
          repairs.length
            ? `<ul style="margin:8px 0 0;padding-left:18px;font-size:0.84em;color:#fde68a;">${repairs.map((r) => `<li>${escapeHtml(r)}</li>`).join("")}</ul>`
            : `<p class="muted" style="margin:6px 0 0;">Input clean — zero repairs required. Bounded by max_in_flight=4 semaphore.</p>`
        }
        ${
          warns.length
            ? `<p class="muted" style="margin:6px 0 0;color:#fbbf24;">API warnings: ${escapeHtml(warns.join(" | "))}</p>`
            : ""
        }
        <p class="muted" style="margin:6px 0 0;font-size:0.78em;">Request IDs: <code>${escapeHtml((data.request_ids || []).join(", "))}</code></p>
      </div>
    `;
    el("copyBugBtn").onclick = copyBugReport;

    status.textContent = `Ready in ${data.total_ms} ms`;
    announce(`Audio ready. ${data.chunks.length} sections generated.`);
  } catch (err) {
    status.textContent = `Network error: ${err.message}`;
  } finally {
    btn.disabled = false;
  }
}

async function generateStudyAid() {
  const text = el("chapterInput").value.trim();
  if (!text) return;
  const btn = el("studyAidBtn");
  const status = el("narrateStatus");
  btn.disabled = true;
  status.textContent = "Generating summary & flashcards via sarvam-105b...";

  try {
    const res = await fetch("/api/study-aid", {
      method: "POST",
      headers: getHeaders(),
      body: JSON.stringify({
        text,
        language_code: el("targetLang").value,
      }),
    });
    const data = await res.json();
    if (!data.ok) {
      status.textContent = `Study aid error: ${data.error}`;
      return;
    }
    lastStudyAid = data.aid || {};
    const bullets = Array.isArray(lastStudyAid.summary) ? lastStudyAid.summary : [];
    const cards = Array.isArray(lastStudyAid.flashcards) ? lastStudyAid.flashcards : [];
    el("studyAidOut").innerHTML = `
      <div class="card">
        <h4>📝 Chapter Summary &amp; Active-Recall Flashcards</h4>
        <ul style="margin:6px 0;padding-left:18px;font-size:0.9em;">
          ${bullets.map((b) => `<li>${escapeHtml(b)}</li>`).join("")}
        </ul>
        ${cards
          .map(
            (c) => `<details class="flashcard"><summary>${escapeHtml(c.q)}</summary><p>${escapeHtml(c.a)}</p></details>`
          )
          .join("")}
      </div>
    `;
    status.textContent = "Summary & flashcards ready.";
    announce("Summary and flashcards ready.");
  } catch (err) {
    status.textContent = `Error: ${err.message}`;
  } finally {
    btn.disabled = false;
  }
}

async function submitDoubt({ question = null, audio_base64 = null, audio_mime = null }) {
  const chapter = el("chapterInput").value.trim();
  if (!chapter) return;
  const status = el("doubtStatus");
  status.textContent = audio_base64
    ? "Transcribing via saaras:v3 & answering via sarvam-105b + bulbul:v4-pro..."
    : "Answering via sarvam-105b & speaking via bulbul:v4-pro...";

  try {
    const res = await fetch("/api/doubt", {
      method: "POST",
      headers: getHeaders(),
      body: JSON.stringify({
        chapter,
        question,
        audio_base64,
        audio_mime,
        language_code: el("targetLang").value,
        speaker: el("voiceSelect").value || null,
      }),
    });
    const data = await res.json();
    if (!data.ok) {
      status.textContent = `Error: ${data.error}`;
      return;
    }
    const url = b64ToBlobUrl(data.audio_base64, data.mime_type);
    el("doubtOut").innerHTML = `
      <div class="card">
        <div class="muted"><strong>You asked:</strong> ${escapeHtml(data.question)}</div>
        <p style="margin:6px 0;">${escapeHtml(data.answer)}</p>
        <audio controls autoplay src="${url}"></audio>
      </div>
    `;
    status.textContent = "Spoken explanation ready.";
    announce(`Answer: ${data.answer}`);
  } catch (err) {
    status.textContent = `Error: ${err.message}`;
  }
}

async function toggleMic() {
  const btn = el("micBtn");
  if (mediaRecorder && mediaRecorder.state === "recording") {
    mediaRecorder.stop();
    btn.classList.remove("recording");
    btn.setAttribute("aria-pressed", "false");
    btn.textContent = "🎙️ Speak Doubt (M)";
    return;
  }
  try {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    micChunks = [];
    const mime = MediaRecorder.isTypeSupported("audio/webm") ? "audio/webm" : "audio/wav";
    mediaRecorder = new MediaRecorder(stream, { mimeType: mime });
    mediaRecorder.ondataavailable = (e) => {
      if (e.data.size > 0) micChunks.push(e.data);
    };
    mediaRecorder.onstop = async () => {
      stream.getTracks().forEach((t) => t.stop());
      const blob = new Blob(micChunks, { type: mime });
      const reader = new FileReader();
      reader.onloadend = () => {
        const b64 = String(reader.result || "").split(",")[1];
        submitDoubt({ audio_base64: b64, audio_mime: mime });
      };
      reader.readAsDataURL(blob);
    };
    mediaRecorder.start();
    btn.classList.add("recording");
    btn.setAttribute("aria-pressed", "true");
    btn.textContent = "⏹ Stop & Ask";
    el("doubtStatus").textContent = "Listening... speak your question then click Stop.";
    announce("Recording your voice doubt.");
  } catch (err) {
    el("doubtStatus").textContent = `Mic unavailable: ${err.message} (you can type instead)`;
  }
}

async function init() {
  const saved = loadSavedState();

  const chips = el("sampleChips");
  SAMPLES.forEach((s, idx) => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "chip";
    b.textContent = s.label;
    b.onclick = () => {
      el("chapterInput").value = s.text;
      el("sourceLang").value = s.lang;
      if (s.lang === "hi-IN") {
        el("targetLang").value = "hi-IN";
        loadVoices("hi-IN");
      }
      saveState();
      announce(`Loaded sample: ${s.label}`);
    };
    chips.appendChild(b);
    if (idx === 0 && !saved.chapter) el("chapterInput").value = s.text;
  });

  if (saved.chapter) el("chapterInput").value = saved.chapter;
  el("chapterInput").oninput = saveState;

  el("fileUpload").onchange = async (e) => {
    const file = e.target.files?.[0];
    if (!file) return;
    el("chapterInput").value = await file.text();
    saveState();
    announce(`Loaded file ${file.name}`);
  };

  const setScale = (s) => {
    scale = Math.max(0.85, Math.min(1.45, s));
    document.documentElement.style.setProperty("--scale", String(scale));
    saveState();
  };
  if (typeof saved.scale === "number") setScale(saved.scale);
  if (saved.highContrast) {
    document.body.classList.add("high-contrast");
    el("contrastBtn").setAttribute("aria-pressed", "true");
  }

  el("fontDownBtn").onclick = () => setScale(scale - 0.1);
  el("fontUpBtn").onclick = () => setScale(scale + 0.1);
  el("contrastBtn").onclick = () => {
    const on = document.body.classList.toggle("high-contrast");
    el("contrastBtn").setAttribute("aria-pressed", String(on));
    saveState();
    announce(on ? "High contrast enabled" : "High contrast disabled");
  };

  el("paceRange").oninput = () => (el("paceVal").textContent = `${Number(el("paceRange").value).toFixed(2)}×`);
  el("loudnessRange").oninput = () => (el("loudnessVal").textContent = el("loudnessRange").value);

  el("previewVoiceBtn").onclick = previewVoice;
  el("exportPackBtn").onclick = exportOfflineStudyPack;
  el("narrateBtn").onclick = narrateChapter;
  el("studyAidBtn").onclick = generateStudyAid;
  el("micBtn").onclick = toggleMic;
  el("askDoubtBtn").onclick = () => {
    const q = el("doubtInput").value.trim();
    if (q) submitDoubt({ question: q });
  };
  el("doubtInput").onkeydown = (e) => {
    if (e.key === "Enter") el("askDoubtBtn").click();
  };

  document.addEventListener("keydown", (e) => {
    const tag = document.activeElement?.tagName;
    if (tag === "TEXTAREA" || tag === "INPUT" || tag === "SELECT") return;
    if (e.code === "Space") {
      e.preventDefault();
      const activeEl = chunkAudioEl && !chunkAudioEl.paused ? chunkAudioEl : masterAudioEl;
      if (activeEl) activeEl.paused ? activeEl.play() : activeEl.pause();
    } else if (e.key.toLowerCase() === "j") {
      playChunkAt(activeChunkIndex <= 0 ? 0 : activeChunkIndex - 1);
    } else if (e.key.toLowerCase() === "l") {
      playChunkAt(activeChunkIndex + 1);
    } else if (e.key.toLowerCase() === "m") {
      toggleMic();
    } else if (e.key.toLowerCase() === "h") {
      el("contrastBtn").click();
    }
  });

  const modal = el("keyModal");
  el("openKeyModal").onclick = () => {
    el("apiKeyInput").value = sessionStorage.getItem(STORAGE_KEY) || "";
    modal.style.display = "flex";
    el("apiKeyInput").focus();
  };
  el("cancelKeyBtn").onclick = () => (modal.style.display = "none");
  el("saveKeyBtn").onclick = () => {
    const v = el("apiKeyInput").value.trim();
    if (v) sessionStorage.setItem(STORAGE_KEY, v);
    else sessionStorage.removeItem(STORAGE_KEY);
    modal.style.display = "none";
    updateKeyUI();
  };
  el("clearKeyBtn").onclick = () => {
    sessionStorage.removeItem(STORAGE_KEY);
    modal.style.display = "none";
    updateKeyUI();
  };

  const health = await fetch("/api/health").then((r) => r.json());
  envHasKey = Boolean(health.has_env_key);
  languages = health.languages || [];
  updateKeyUI();

  const initSrc = saved.sourceLang || "en-IN";
  const initTgt = saved.targetLang || "hi-IN";
  ["sourceLang", "targetLang"].forEach((id) => {
    const sel = el(id);
    languages.forEach((l) => {
      const opt = document.createElement("option");
      opt.value = l.code;
      opt.textContent = `${l.name} — ${l.native} (${l.code})${l.native_pro_voices ? "" : " *"}`;
      if (id === "sourceLang" && l.code === initSrc) opt.selected = true;
      if (id === "targetLang" && l.code === initTgt) opt.selected = true;
      sel.appendChild(opt);
    });
  });

  el("sourceLang").onchange = saveState;
  el("targetLang").onchange = () => {
    saveState();
    loadVoices(el("targetLang").value, el("voiceSearch").value);
  };
  el("voiceSearch").oninput = () => loadVoices(el("targetLang").value, el("voiceSearch").value);

  await loadVoices(initTgt);
}

init();
