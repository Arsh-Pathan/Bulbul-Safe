const SCENES = [
  {
    ts: "0:00 – 0:15",
    label: "Problem & 224-Voice Preview",
    title: "India's 12–15M Print-Disabled Book Gap",
    desc: "Less than 1–5% of books exist in accessible formats. Open DrishtiBook, search all 224 live-verified bulbul:v4-pro voices (including hidden Gujarati & audiobook personas), and preview any speaker in one click.",
    proof: "POST /api/voices (224 speakers) · POST /api/preview-voice",
  },
  {
    ts: "0:15 – 0:35",
    label: "bulbul-safe Rust Safeguards",
    title: "Stop Tag Gibberish, 429s & Hard Clipping",
    desc: "Paste messy HTML/Markdown chapters containing <b>, &amp;, [YAWN], and STEM math (x² ≥ 4, 0°C). bulbul-safe sanitizes markup, bounds concurrency to Semaphore(4), splits Indic Unicode under 500 chars, and applies a -0.8 dBFS headroom limiter.",
    proof: "19/19 Rust tests passing · 0 clipped PCM samples",
  },
  {
    ts: "0:35 – 0:50",
    label: "Hindi Translation & Stitched WAV",
    title: "Full Chapter → Clip-Free Mother-Tongue Audio",
    desc: "Sanitized text translates cleanly via sarvam-translate:v1 (preventing schema leaks) and stitches into a continuous 16-bit PCM WAV with live peak, retry, and request_id telemetry logged for Sarvam's team.",
    proof: "Verified run: 41.31s WAV · peak 0.912 · clipped 0 · 7 repairs",
  },
  {
    ts: "0:50 – 1:00",
    label: "Voice Doubt + Offline Pack",
    title: "Ask by Voice & Export for Offline Phones",
    desc: "Students ask chapter doubts via saaras:v3, hear grounded explanations from sarvam-105b + bulbul:v4-pro, and export a single-file WCAG-accessible Offline Study Pack (.html) with embedded audio & flashcards.",
    proof: "Keyboard-first: Space · J/L · M (Mic) · H (High Contrast)",
  },
];

const el = (id) => document.getElementById(id);

let activeScene = 0;
let localObjectUrl = null;
let currentShareUrl = window.location.href;

function setStatus(msg) {
  el("stageStatus").textContent = msg;
}

function parseEmbedUrl(raw) {
  let u;
  try {
    u = new URL(raw.trim());
  } catch {
    return null;
  }
  const host = u.hostname.replace(/^www\./, "").toLowerCase();

  // Direct video files
  if (/\.(mp4|webm|mov|m4v)(\?.*)?$/i.test(u.pathname + u.search)) {
    return { type: "video", src: u.toString() };
  }

  // YouTube (watch, youtu.be, shorts, embed)
  if (host === "youtu.be") {
    const id = u.pathname.slice(1).split("/")[0];
    if (id) return { type: "iframe", src: `https://www.youtube.com/embed/${encodeURIComponent(id)}?rel=0` };
  }
  if (host === "youtube.com" || host === "m.youtube.com") {
    const v = u.searchParams.get("v");
    if (v) return { type: "iframe", src: `https://www.youtube.com/embed/${encodeURIComponent(v)}?rel=0` };
    const m = u.pathname.match(/^\/(embed|shorts)\/([^/?]+)/);
    if (m) return { type: "iframe", src: `https://www.youtube.com/embed/${encodeURIComponent(m[2])}?rel=0` };
  }

  // Loom
  if (host === "loom.com") {
    const m = u.pathname.match(/^\/(share|embed)\/([a-zA-Z0-9]+)/);
    if (m) return { type: "iframe", src: `https://www.loom.com/embed/${encodeURIComponent(m[2])}` };
  }

  // Vimeo
  if (host === "vimeo.com" || host === "player.vimeo.com") {
    const m = u.pathname.match(/(\d+)/);
    if (m) return { type: "iframe", src: `https://player.vimeo.com/video/${m[1]}` };
  }

  return null;
}

function showStoryboard(idx = activeScene) {
  activeScene = Math.max(0, Math.min(SCENES.length - 1, idx));
  const scene = SCENES[activeScene];
  el("resetStageBtn").style.display = "none";
  el("clearVideoBtn").style.display = "none";

  const stage = el("videoStage");
  stage.innerHTML = `
    <div class="storyboard">
      <div class="sb-top">
        <span class="sb-tag">60s Demo Storyboard · Scene ${activeScene + 1}/4 (${scene.ts})</span>
        <span class="muted">Drop or paste your recorded video below to embed it here</span>
      </div>
      <div class="sb-body">
        <h3>${scene.title}</h3>
        <p>${scene.desc}</p>
        <div class="sb-proof">${scene.proof}</div>
      </div>
      <div class="sb-nav" role="tablist" aria-label="Demo storyboard scenes">
        ${SCENES.map(
          (s, i) => `
          <button
            type="button"
            role="tab"
            aria-selected="${i === activeScene}"
            class="sb-step ${i === activeScene ? "active" : ""}"
            data-scene="${i}"
          >
            <span class="ts">${s.ts}</span>
            <strong>${s.label}</strong>
          </button>`
        ).join("")}
      </div>
    </div>
  `;

  stage.querySelectorAll(".sb-step").forEach((btn) => {
    btn.onclick = () => showStoryboard(Number(btn.dataset.scene));
  });
}

function renderVideoFromSpec(spec, shareUrl) {
  const stage = el("videoStage");
  stage.innerHTML = "";
  if (spec.type === "iframe") {
    const iframe = document.createElement("iframe");
    iframe.src = spec.src;
    iframe.title = "DrishtiBook demo video";
    iframe.allow =
      "accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; web-share";
    iframe.allowFullscreen = true;
    stage.appendChild(iframe);
  } else {
    const video = document.createElement("video");
    video.src = spec.src;
    video.controls = true;
    video.playsInline = true;
    video.setAttribute("aria-label", "DrishtiBook demo video player");
    stage.appendChild(video);
  }
  el("resetStageBtn").style.display = "inline-flex";
  el("clearVideoBtn").style.display = "inline-flex";
  if (shareUrl) currentShareUrl = shareUrl;
}

function embedUrlAndUpdateQuery(rawUrl) {
  const spec = parseEmbedUrl(rawUrl);
  if (!spec) {
    setStatus("Could not recognize URL. Paste a YouTube, Loom, Vimeo, or direct .mp4/.webm link.");
    return;
  }
  const share = new URL(window.location.origin + window.location.pathname);
  share.searchParams.set("video", rawUrl.trim());
  window.history.replaceState({}, "", share.toString());
  renderVideoFromSpec(spec, share.toString());
  setStatus("Video embedded! Click 'Copy Shareable Demo Link' to share this exact view with judges.");
}

function loadLocalVideoFile(file) {
  if (!file) return;
  if (localObjectUrl) URL.revokeObjectURL(localObjectUrl);
  localObjectUrl = URL.createObjectURL(file);
  renderVideoFromSpec({ type: "video", src: localObjectUrl }, window.location.href);
  setStatus(`Loaded local video: ${file.name} (stays 100% in your browser — upload to YouTube/Loom to share a link).`);
}

function init() {
  const params = new URLSearchParams(window.location.search);
  const queryVideo = params.get("video");
  if (queryVideo) {
    el("videoUrlInput").value = queryVideo;
    const spec = parseEmbedUrl(queryVideo);
    if (spec) {
      renderVideoFromSpec(spec, window.location.href);
      setStatus("Loaded demo video from shareable link.");
    } else {
      showStoryboard(0);
      setStatus("The video link in the URL could not be parsed. Showing storyboard instead.");
    }
  } else {
    showStoryboard(0);
  }

  el("loadUrlBtn").onclick = () => {
    const val = el("videoUrlInput").value.trim();
    if (val) embedUrlAndUpdateQuery(val);
  };
  el("videoUrlInput").onkeydown = (e) => {
    if (e.key === "Enter") el("loadUrlBtn").click();
  };

  el("localVideoInput").onchange = (e) => {
    const file = e.target.files?.[0];
    loadLocalVideoFile(file);
  };

  const dropZone = el("dropZone");
  dropZone.addEventListener("dragover", (e) => {
    e.preventDefault();
    dropZone.classList.add("dragover");
  });
  dropZone.addEventListener("dragleave", () => dropZone.classList.remove("dragover"));
  dropZone.addEventListener("drop", (e) => {
    e.preventDefault();
    dropZone.classList.remove("dragover");
    loadLocalVideoFile(e.dataTransfer?.files?.[0]);
  });

  el("resetStageBtn").onclick = () => showStoryboard(activeScene);
  el("clearVideoBtn").onclick = () => {
    if (localObjectUrl) {
      URL.revokeObjectURL(localObjectUrl);
      localObjectUrl = null;
    }
    el("videoUrlInput").value = "";
    const clean = window.location.origin + window.location.pathname;
    window.history.replaceState({}, "", clean);
    currentShareUrl = clean;
    showStoryboard(0);
    setStatus("Video cleared.");
  };

  el("copyShareBtn").onclick = async () => {
    try {
      await navigator.clipboard.writeText(currentShareUrl);
      const prev = el("copyShareBtn").textContent;
      el("copyShareBtn").textContent = "Copied Link!";
      setTimeout(() => (el("copyShareBtn").textContent = prev), 1600);
    } catch {
      setStatus(`Shareable link: ${currentShareUrl}`);
    }
  };

  const togglePresenter = () => {
    const on = document.body.classList.toggle("presenter-mode");
    el("presenterBtn").setAttribute("aria-pressed", String(on));
  };
  const toggleContrast = () => {
    const on = document.body.classList.toggle("high-contrast");
    el("contrastBtn").setAttribute("aria-pressed", String(on));
  };

  el("presenterBtn").onclick = togglePresenter;
  el("contrastBtn").onclick = toggleContrast;

  document.addEventListener("keydown", (e) => {
    const tag = document.activeElement?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA") return;
    if (e.key.toLowerCase() === "p") togglePresenter();
    if (e.key.toLowerCase() === "h") toggleContrast();
    if (e.key === "ArrowRight" && el("videoStage").querySelector(".storyboard")) {
      showStoryboard((activeScene + 1) % SCENES.length);
    }
    if (e.key === "ArrowLeft" && el("videoStage").querySelector(".storyboard")) {
      showStoryboard((activeScene - 1 + SCENES.length) % SCENES.length);
    }
  });
}

init();
