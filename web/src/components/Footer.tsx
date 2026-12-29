export function Footer() {
  return (
    <footer className="relative z-10 border-t border-[var(--border)] bg-[var(--surface)]/80">
      <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-2 px-4 py-5 text-xs text-[var(--muted)] sm:px-6">
        <span className="font-medium text-[var(--ink)]">
          Bulbul Safe v0.4.1 · Community-built on Sarvam AI (unofficial)
        </span>
        <span className="font-mono-code text-[11px]">
          <span className="whitespace-nowrap">bulbul:v4-pro</span> · <span className="whitespace-nowrap">sarvam-prism</span> · Token Factory · Dictate · Document AI · <span className="whitespace-nowrap">mayura:v1</span> · <span className="whitespace-nowrap">sarvam-translate:v1</span> · <span className="whitespace-nowrap">sarvam-105b-conversations</span> · <span className="whitespace-nowrap">saaras:v3</span>
        </span>
      </div>
    </footer>
  );
}
