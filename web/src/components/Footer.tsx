export function Footer() {
  return (
    <footer className="relative z-10 border-t border-[var(--border)] bg-[var(--surface)]/80">
      <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-2 px-4 py-5 text-xs text-[var(--muted)] sm:px-6">
        <span className="font-medium text-[var(--ink)]">
          Bulbul Safe v0.4.0 · Community-built on Sarvam AI (unofficial)
        </span>
        <span className="font-mono-code text-[11px]">
          bulbul:v4-pro · sarvam-prism · Token Factory · Dictate · Document AI · mayura:v1 · sarvam-translate:v1 · sarvam-105b-conversations · saaras:v3
        </span>
      </div>
    </footer>
  );
}
