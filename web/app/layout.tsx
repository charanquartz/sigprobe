import type { Metadata, Viewport } from "next";
import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";
import { SITE } from "@/lib/sigprobe-data";
import "./globals.css";

export const metadata: Metadata = {
  metadataBase: new URL(SITE.url),
  title: {
    default: "SigProbe — Debug JTAG, SPI and Renesas boards from one Linux app",
    template: "%s — SigProbe",
  },
  description:
    "A local Rust desktop workbench and CLI for JTAG/SWD probes, Total Phase Cheetah SPI, Renesas firmware flashing, and AI agent (MCP) support.",
  alternates: {
    canonical: "/",
  },
  openGraph: {
    type: "website",
    siteName: "SigProbe",
    title: "SigProbe — Debug JTAG, SPI and Renesas boards from one Linux app",
    description:
      "A local Rust desktop workbench and CLI for hardware probes, firmware flashing, and AI agent (MCP) support.",
    url: "/",
    images: [
      {
        url: "/og-image.png",
        width: 1200,
        height: 630,
        alt: "SigProbe Linux hardware diagnostics workbench",
      },
    ],
  },
  twitter: {
    card: "summary_large_image",
    title: "SigProbe — Debug JTAG, SPI and Renesas boards from one Linux app",
    description:
      "A local Rust desktop workbench and CLI for hardware probes, firmware flashing, and AI agent (MCP) support.",
    images: ["/og-image.png"],
  },
};

export const viewport: Viewport = {
  viewportFit: "cover",
};

const themeScript = `(function(){try{var c={dark:"#0a0a0a",light:"#f2f1ee",green:"#090b0a"};var t=localStorage.getItem("theme");if(t!=="light"&&t!=="dark"&&t!=="green")t="dark";document.documentElement.dataset.theme=t;document.documentElement.style.backgroundColor=c[t];document.querySelectorAll('meta[data-sp-theme="true"]').forEach(function(el){el.remove();});var m=document.createElement("meta");m.name="theme-color";m.setAttribute("data-sp-theme","true");m.content=c[t];document.head.appendChild(m);}catch(e){}})();`;

export default function RootLayout({
  children,
}: Readonly<{
  children: React.ReactNode;
}>) {
  return (
    <html lang="en" data-theme="dark" suppressHydrationWarning className="h-full antialiased">
      <head>
        <script dangerouslySetInnerHTML={{ __html: themeScript }} />
      </head>
      <body className="min-h-full font-sans">{children}</body>
    </html>
  );
}
