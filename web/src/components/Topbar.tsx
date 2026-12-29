"use client";

import React, { useEffect, useRef, useState } from "react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { motion, AnimatePresence } from "framer-motion";
import { ExternalLink, SlidersHorizontal, KeyRound } from "lucide-react";
import { BrandMark } from "./Icons";
import { useTheme } from "./ThemeContext";

const NAV_ITEMS = [
  { href: "/", label: "Reader" },
  { href: "/demos/", label: "Demos" },
  { href: "/sandbox/", label: "Sandbox" },
  { href: "/docs/", label: "Docs" },
  { href: "/demo/", label: "Video" },
];

export function Topbar() {
  const pathname = usePathname() || "/";
  const {
    paperMode,
    highContrast,
    apiKey,
    envHasKey,
    togglePaperMode,
    toggleHighContrast,
    adjustScale,
    openKeyModal,
  } = useTheme();
  const [scrolled, setScrolled] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);
  const menuBtnRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const onScroll = () => setScrolled(window.scrollY > 10);
    onScroll();
    window.addEventListener("scroll", onScroll, { passive: true });
    return () => window.removeEventListener("scroll", onScroll);
  }, []);

  useEffect(() => {
    if (!menuOpen) return;
    const onClick = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setMenuOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setMenuOpen(false);
        menuBtnRef.current?.focus();
      }
    };
    document.addEventListener("mousedown", onClick);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onClick);
      document.removeEventListener("keydown", onKey);
    };
  }, [menuOpen]);

  useEffect(() => {
    setMenuOpen(false);
  }, [pathname]);

  const isRouteActive = (href: string) => {
    const norm = (p: string) => p.replace(/\/+$/, "") || "/";
    return norm(pathname) === norm(href);
  };

  const hasKey = Boolean(apiKey) || envHasKey;

  return (
    <header
      className={`sticky top-0 z-50 isolate transition-colors duration-200 ${
        scrolled
          ? "bg-[var(--bg)]/95 backdrop-blur-md border-b border-[var(--border)]"
          : "bg-transparent border-b border-transparent"
      }`}
    >
      <div className="mx-auto flex max-w-6xl items-center justify-between gap-3 px-4 py-2.5 sm:px-6 flex-wrap lg:flex-nowrap">
        <Link href="/" className="flex items-center gap-2 no-underline text-[var(--ink)] shrink-0">
          <BrandMark className="h-6 w-6 text-[var(--ink)] shrink-0" />
          <span className="text-[1.06rem] font-semibold tracking-tight">Bulbul Safe</span>
          <span className="hidden lg:inline font-mono-code text-[11px] text-[var(--muted)]">
            v0.4.1
          </span>
        </Link>

        <nav
          aria-label="Primary"
          className="order-3 lg:order-2 flex w-full lg:w-auto lg:shrink-0 items-center justify-start gap-0.5 rounded-full border border-[var(--border)] bg-[var(--surface)]/80 px-1.5 py-1 backdrop-blur-sm overflow-x-auto no-scrollbar"
        >
          {NAV_ITEMS.map((item) => {
            const active = isRouteActive(item.href);
            return (
              <Link
                key={item.href}
                href={item.href}
                aria-current={active ? "page" : undefined}
                className={`relative rounded-full px-2.5 sm:px-3.5 py-1.5 text-[12px] sm:text-[13px] font-medium whitespace-nowrap shrink-0 no-underline transition-colors ${
                  active
                    ? "text-[var(--ink)] [body.high-contrast_&]:text-black"
                    : "text-[var(--muted)] hover:text-[var(--ink)]"
                }`}
              >
                {active && (
                  <motion.span
                    layoutId="nav-pill"
                    transition={{ type: "spring", stiffness: 420, damping: 34 }}
                    className="absolute inset-0 rounded-full bg-[var(--surface-muted)] border border-[var(--border)] [body.high-contrast_&]:bg-[#facc15] [body.high-contrast_&]:border-[#facc15]"
                    aria-hidden="true"
                  />
                )}
                <span className="relative z-10">{item.label}</span>
              </Link>
            );
          })}
        </nav>

        <div className="order-2 lg:order-3 flex items-center gap-2 shrink-0">
          <div ref={menuRef} className="relative">
            <button
              ref={menuBtnRef}
              type="button"
              onClick={() => setMenuOpen((o) => !o)}
              aria-expanded={menuOpen}
              aria-haspopup="true"
              aria-controls="display-settings-menu"
              aria-label="Display settings"
              className="btn-secondary-pill inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-xs font-medium cursor-pointer"
            >
              <SlidersHorizontal className="h-3.5 w-3.5" aria-hidden="true" />
              <span className="hidden md:inline">Display</span>
            </button>

            <AnimatePresence>
              {menuOpen && (
                <motion.div
                  id="display-settings-menu"
                  initial={{ opacity: 0, y: 6, scale: 0.98 }}
                  animate={{ opacity: 1, y: 0, scale: 1 }}
                  exit={{ opacity: 0, y: 4, scale: 0.98 }}
                  transition={{ duration: 0.14 }}
                  className="studio-card absolute right-0 top-[calc(100%+8px)] w-56 rounded-2xl bg-[var(--surface)] [body.high-contrast_&]:bg-black p-3.5 shadow-xl flex flex-col gap-2.5 z-50"
                >
                  <button
                    type="button"
                    aria-pressed={paperMode}
                    onClick={togglePaperMode}
                    className="btn-secondary-pill w-full rounded-full px-3 py-1.5 text-xs font-medium cursor-pointer"
                  >
                    Warm Paper
                  </button>
                  <div className="flex items-center justify-between px-1">
                    <span className="text-xs font-medium text-[var(--ink-secondary)]">Text size</span>
                    <div className="flex gap-1.5">
                      <button
                        type="button"
                        onClick={() => adjustScale(-0.1)}
                        aria-label="Decrease text size"
                        className="btn-secondary-pill rounded-full px-2.5 py-1 text-xs font-medium cursor-pointer"
                      >
                        A-
                      </button>
                      <button
                        type="button"
                        onClick={() => adjustScale(0.1)}
                        aria-label="Increase text size"
                        className="btn-secondary-pill rounded-full px-2.5 py-1 text-xs font-medium cursor-pointer"
                      >
                        A+
                      </button>
                    </div>
                  </div>
                  <button
                    type="button"
                    aria-pressed={highContrast}
                    onClick={toggleHighContrast}
                    className="btn-secondary-pill w-full rounded-full px-3 py-1.5 text-xs font-medium cursor-pointer"
                  >
                    High Contrast (H)
                  </button>
                  {isRouteActive("/") && (
                    <div className="border-t border-[var(--border)] pt-2 text-[11px] text-[var(--muted)] flex flex-col gap-1">
                      <div className="flex justify-between">
                        <span>Play / Pause</span>
                        <kbd className="font-mono-code rounded border border-[var(--border)] px-1 text-[10px]">Space</kbd>
                      </div>
                      <div className="flex justify-between">
                        <span>Prev / Next</span>
                        <kbd className="font-mono-code rounded border border-[var(--border)] px-1 text-[10px]">J / L</kbd>
                      </div>
                      <div className="flex justify-between">
                        <span>Voice Doubt</span>
                        <kbd className="font-mono-code rounded border border-[var(--border)] px-1 text-[10px]">M</kbd>
                      </div>
                    </div>
                  )}
                </motion.div>
              )}
            </AnimatePresence>
          </div>

          <button
            type="button"
            onClick={openKeyModal}
            aria-label={apiKey ? "Session key" : envHasKey ? "Key ready" : "API Key"}
            className="btn-primary-pill inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-xs font-medium cursor-pointer"
          >
            <span
              className={`h-1.5 w-1.5 rounded-full ${hasKey ? "bg-emerald-400" : "bg-amber-300"} [body.high-contrast_&]:bg-black`}
              aria-hidden="true"
            />
            <KeyRound className="h-3.5 w-3.5 sm:hidden" aria-hidden="true" />
            <span className="hidden sm:inline">{apiKey ? "Session key" : envHasKey ? "Key ready" : "API Key"}</span>
          </button>

          <a
            href="https://github.com/Arsh-Pathan/Bulbul-Safe"
            target="_blank"
            rel="noopener noreferrer"
            aria-label="GitHub repository"
            className="hidden lg:inline-flex btn-secondary-pill items-center justify-center rounded-full p-1.5 text-[var(--ink-secondary)]"
          >
            <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
          </a>
        </div>
      </div>
    </header>
  );
}
