"use client";

import { useState } from "react";
import { Check, Copy } from "lucide-react";

export default function CodeBlock({
  code,
  filename,
  lang = "Shell",
}: {
  code: string;
  filename?: string;
  lang?: string;
}) {
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(code.trim());
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      // ignore clipboard errors
    }
  };

  return (
    <div className="overflow-hidden rounded-xl border border-[var(--hairline)] bg-[var(--code-bg)]">
      <div className="flex items-center justify-between gap-2 border-b border-[var(--hairline)] px-4 py-2 text-[13px] text-[var(--muted)]">
        <span className="truncate">{filename || lang}</span>
        <button
          type="button"
          onClick={handleCopy}
          aria-label={copied ? "Copied command" : "Copy command"}
          className="inline-flex min-h-8 shrink-0 cursor-pointer items-center gap-1.5 rounded-md px-2.5 text-[13px] text-[var(--body)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--strong)]"
        >
          {copied ? (
            <>
              <Check size={14} style={{ color: "var(--status-ok)" }} />
              <span style={{ color: "var(--status-ok)" }}>Copied</span>
            </>
          ) : (
            <>
              <Copy size={14} />
              <span>Copy</span>
            </>
          )}
        </button>
      </div>
      <pre className="overflow-x-auto px-4 py-4 font-mono text-[13px] leading-[1.7] text-[var(--strong)]">
        <code>{code.trim()}</code>
      </pre>
    </div>
  );
}
