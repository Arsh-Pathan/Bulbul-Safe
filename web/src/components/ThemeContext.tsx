"use client";

import React, { createContext, useContext, useEffect, useRef, useState } from "react";
import { LanguageInfo, parseJsonSafe } from "@/lib/api";

const STORAGE_KEY = "drishtibook_sarvam_key";
const PREFS_KEY = "bulbul_safe_ui_prefs_v1";

interface ThemeContextValue {
  paperMode: boolean;
  highContrast: boolean;
  fontScale: number;
  apiKey: string;
  envHasKey: boolean;
  languages: LanguageInfo[];
  keyModalOpen: boolean;
  togglePaperMode: () => void;
  toggleHighContrast: () => void;
  adjustScale: (delta: number) => void;
  openKeyModal: () => void;
  closeKeyModal: () => void;
  saveApiKey: (key: string) => void;
  authHeaders: () => Record<string, string>;
}

const ThemeContext = createContext<ThemeContextValue | null>(null);

export function ThemeProvider({ children }: { children: React.ReactNode }) {
  const [paperMode, setPaperMode] = useState(false);
  const [highContrast, setHighContrast] = useState(false);
  const [fontScale, setFontScale] = useState(1.0);
  const [apiKey, setApiKey] = useState("");
  const [envHasKey, setEnvHasKey] = useState(false);
  const [languages, setLanguages] = useState<LanguageInfo[]>([]);
  const [keyModalOpen, setKeyModalOpen] = useState(false);
  const [draftKey, setDraftKey] = useState("");
  const dialogRef = useRef<HTMLDialogElement>(null);
  const prefsHydratedRef = useRef(false);

  useEffect(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(PREFS_KEY) || "{}");
      if (typeof saved.paperMode === "boolean") setPaperMode(saved.paperMode);
      if (typeof saved.highContrast === "boolean") setHighContrast(saved.highContrast);
      if (typeof saved.fontScale === "number") {
        setFontScale(Math.max(0.85, Math.min(1.45, saved.fontScale)));
      }
      const k = sessionStorage.getItem(STORAGE_KEY) || "";
      if (k) setApiKey(k);
    } catch {
      // ignore storage errors
    }
    prefsHydratedRef.current = true;

    fetch("/api/health")
      .then((r) => parseJsonSafe<{ ok?: boolean; has_env_key?: boolean; languages?: LanguageInfo[] }>(r))
      .then((data) => {
        if (data && data.ok) {
          setEnvHasKey(Boolean(data.has_env_key));
          if (Array.isArray(data.languages)) setLanguages(data.languages);
        }
      })
      .catch(() => {
        // leave offline default
      });
  }, []);

  useEffect(() => {
    document.body.classList.toggle("paper-pages", paperMode);
    document.body.classList.toggle("high-contrast", highContrast);
    document.documentElement.style.setProperty("--scale", String(fontScale));
    if (!prefsHydratedRef.current) return;
    try {
      localStorage.setItem(PREFS_KEY, JSON.stringify({ paperMode, highContrast, fontScale }));
    } catch {
      // ignore
    }
  }, [paperMode, highContrast, fontScale]);

  useEffect(() => {
    const dlg = dialogRef.current;
    if (!dlg) return;
    if (keyModalOpen) {
      setDraftKey(apiKey);
      if (!dlg.open) dlg.showModal();
    } else if (dlg.open) {
      dlg.close();
    }
  }, [keyModalOpen, apiKey]);

  useEffect(() => {
    if (!keyModalOpen) return;
    const onEsc = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        setKeyModalOpen(false);
      }
    };
    window.addEventListener("keydown", onEsc);
    return () => window.removeEventListener("keydown", onEsc);
  }, [keyModalOpen]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.repeat || e.ctrlKey || e.metaKey || e.altKey) return;
      if (document.querySelector("dialog[open]")) return;
      const active = document.activeElement as HTMLElement | null;
      const tag = active?.tagName;
      if (
        active?.isContentEditable ||
        ["TEXTAREA", "INPUT", "SELECT", "BUTTON", "SUMMARY", "A", "AUDIO"].includes(tag || "")
      ) {
        return;
      }
      if (e.key.toLowerCase() === "h") {
        setHighContrast((v) => {
          const next = !v;
          if (next) setPaperMode(false);
          return next;
        });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const togglePaperMode = () =>
    setPaperMode((v) => {
      const next = !v;
      if (next) setHighContrast(false);
      return next;
    });
  const toggleHighContrast = () =>
    setHighContrast((v) => {
      const next = !v;
      if (next) setPaperMode(false);
      return next;
    });
  const adjustScale = (delta: number) =>
    setFontScale((s) => Math.round(Math.max(0.85, Math.min(1.45, s + delta)) * 100) / 100);

  const saveApiKey = (next: string) => {
    const trimmed = next.trim().replace(/[^\x21-\x7E]/g, "");
    setApiKey(trimmed);
    try {
      if (trimmed) sessionStorage.setItem(STORAGE_KEY, trimmed);
      else sessionStorage.removeItem(STORAGE_KEY);
    } catch {
      // ignore
    }
    setKeyModalOpen(false);
  };

  const authHeaders = () => {
    const h: Record<string, string> = { "Content-Type": "application/json" };
    if (apiKey) h["x-sarvam-api-key"] = apiKey;
    return h;
  };

  return (
    <ThemeContext.Provider
      value={{
        paperMode,
        highContrast,
        fontScale,
        apiKey,
        envHasKey,
        languages,
        keyModalOpen,
        togglePaperMode,
        toggleHighContrast,
        adjustScale,
        openKeyModal: () => setKeyModalOpen(true),
        closeKeyModal: () => setKeyModalOpen(false),
        saveApiKey,
        authHeaders,
      }}
    >
      {children}

      <dialog
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        onCancel={(e) => {
          e.preventDefault();
          setKeyModalOpen(false);
        }}
        onClick={(e) => {
          if (e.target === dialogRef.current) setKeyModalOpen(false);
        }}
        aria-labelledby="key-dialog-title"
        className="w-[min(420px,92vw)] rounded-2xl border border-[var(--border)] bg-[var(--surface)] p-6 text-[var(--ink)] shadow-2xl backdrop:bg-slate-950/45 backdrop:backdrop-blur-xs m-auto"
      >
        <h2 id="key-dialog-title" className="font-serif-display text-2xl font-normal m-0">
          Sarvam API Key
        </h2>
        <p className="mt-1.5 mb-4 text-sm text-[var(--muted)]">
          Saved in browser <code className="font-mono-code text-xs text-[var(--indigo)]">sessionStorage</code> only, or provided by the server via{" "}
          <code className="font-mono-code text-xs text-[var(--indigo)]">SARVAM_API_KEY</code>.
        </p>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            saveApiKey(draftKey);
          }}
        >
          <label htmlFor="sarvam-key-input" className="sr-only">
            Sarvam API Key
          </label>
          <input
            id="sarvam-key-input"
            type="password"
            value={draftKey}
            onChange={(e) => setDraftKey(e.target.value)}
            placeholder="sk_..."
            autoComplete="off"
            className="input-surface w-full rounded-xl px-3.5 py-2.5 text-sm font-mono-code"
          />
          <div className="mt-5 flex justify-end gap-2">
            <button
              type="button"
              onClick={() => saveApiKey("")}
              className="rounded-full px-3.5 py-2 text-xs font-medium text-[var(--muted)] hover:bg-[var(--surface-muted)] cursor-pointer"
            >
              Remove
            </button>
            <button
              type="button"
              onClick={() => setKeyModalOpen(false)}
              className="btn-secondary-pill rounded-full px-4 py-2 text-xs font-medium cursor-pointer"
            >
              Cancel
            </button>
            <button
              type="submit"
              className="btn-primary-pill rounded-full px-4 py-2 text-xs font-medium cursor-pointer"
            >
              Save Key
            </button>
          </div>
        </form>
      </dialog>
    </ThemeContext.Provider>
  );
}

export function useTheme() {
  const ctx = useContext(ThemeContext);
  if (!ctx) throw new Error("useTheme must be used within ThemeProvider");
  return ctx;
}
