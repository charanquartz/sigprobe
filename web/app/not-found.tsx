import Link from "next/link";
import { ArrowLeft, BookOpen } from "lucide-react";
import PageShell from "@/components/PageShell";

export default function NotFound() {
  return (
    <PageShell active="none" scene="not-found" maxWidthClass="max-w-7xl">
      <div className="max-w-md">
        <p className="font-mono text-[12px] tracking-[0.08em] text-[var(--muted)]">
          404 / signal lost
        </p>
        <h1 className="mt-2.5 text-[40px] font-medium leading-[1.08] tracking-[-0.035em] text-[var(--strong)]">
          Page not found
        </h1>
        <div className="mt-4 h-px w-8 bg-[var(--accent-line)]" />
        <p className="mt-4 text-[16px] leading-[1.65] text-[var(--body)]">
          The documentation page you requested does not exist on this workbench.
        </p>
        <div className="mt-7 flex flex-wrap items-center gap-3">
          <Link
            href="/"
            className="inline-flex min-h-10 items-center gap-2 rounded-full bg-[var(--strong)] px-5 font-mono text-[12.5px] font-medium text-[var(--background)] transition-all duration-150 hover:opacity-90 active:scale-95"
          >
            <ArrowLeft size={14} />
            <span>Back to Home</span>
          </Link>
          <Link
            href="/docs"
            className="inline-flex min-h-10 items-center gap-2 rounded-full border border-[var(--hairline-strong)] bg-[var(--surface)] px-5 font-mono text-[12.5px] text-[var(--strong)] backdrop-blur-md transition-all duration-150 hover:bg-[var(--surface-hover)] active:scale-95"
          >
            <BookOpen size={14} />
            <span>Browse docs</span>
          </Link>
        </div>
      </div>
    </PageShell>
  );
}
