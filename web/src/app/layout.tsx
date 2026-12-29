import type { Metadata } from "next";
import { MotionConfig } from "framer-motion";
import { ThemeProvider } from "@/components/ThemeContext";
import { Topbar } from "@/components/Topbar";
import { Footer } from "@/components/Footer";
import "./globals.css";

export const metadata: Metadata = {
  title: "Bulbul Safe & DrishtiBook — Reliability SDK for Sarvam AI",
  description:
    "Unofficial Rust & stdlib Python reliability SDK, broadcast DSP stitcher, CI eval harness, and accessible DrishtiBook textbook reader for bulbul:v4-pro.",
};

export default function RootLayout({
  children,
}: {
  children: React.ReactNode;
}) {
  return (
    <html lang="en">
      <head>
        <link rel="preconnect" href="https://fonts.googleapis.com" />
        <link
          rel="preconnect"
          href="https://fonts.gstatic.com"
          crossOrigin="anonymous"
        />
        <link
          href="https://fonts.googleapis.com/css2?family=JetBrains+Mono:wght@400;500;600;700&family=Newsreader:ital,opsz,wght@0,6..72,400..500;1,6..72,400&family=Noto+Sans+Devanagari:wght@400;500;600;700&family=Noto+Serif+Devanagari:wght@400;600&family=Plus+Jakarta+Sans:wght@400;500;600;700&display=swap"
          rel="stylesheet"
        />
      </head>
      <body>
        <MotionConfig reducedMotion="user">
          <ThemeProvider>
            <a href="#main-content" className="skip-link">
              Skip to content
            </a>
            <div className="sarvam-aura" aria-hidden="true" />
            <Topbar />
            <main id="main-content" className="relative z-10 isolate min-h-[calc(100dvh-132px)]">
              {children}
            </main>
            <Footer />
          </ThemeProvider>
        </MotionConfig>
      </body>
    </html>
  );
}
