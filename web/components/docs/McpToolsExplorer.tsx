"use client";

import { useMemo, useState } from "react";
import { Search, X } from "lucide-react";
import { MCP_TOOLS, type McpToolItem } from "@/lib/sigprobe-data";

const CATEGORIES = [
  "All",
  "Diagnostics",
  "JTAG / SWD",
  "Cheetah SPI",
  "Renesas SCIF",
  "Flasher",
  "Bench Lab",
  "Configuration",
] as const;

const ACCESS_FILTERS: ("All" | McpToolItem["access"])[] = ["All", "RO", "CFG", "WRITE"];

function accessBadgeStyle(access: McpToolItem["access"]): React.CSSProperties {
  if (access === "WRITE") {
    return {
      color: "var(--status-err)",
      backgroundColor: "var(--status-err-bg)",
      borderColor: "var(--status-err-border)",
    };
  }
  if (access === "CFG") {
    return {
      color: "var(--status-warn)",
      backgroundColor: "var(--status-warn-bg)",
      borderColor: "var(--status-warn-border)",
    };
  }
  return {
    color: "var(--muted)",
    backgroundColor: "transparent",
    borderColor: "var(--hairline)",
  };
}

export default function McpToolsExplorer() {
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<string>("All");
  const [access, setAccess] = useState<"All" | McpToolItem["access"]>("All");

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return MCP_TOOLS.filter((tool) => {
      if (category !== "All" && tool.category !== category) return false;
      if (access !== "All" && tool.access !== access) return false;
      if (!q) return true;
      return (
        tool.name.toLowerCase().includes(q) ||
        tool.category.toLowerCase().includes(q) ||
        tool.summary.toLowerCase().includes(q) ||
        tool.access.toLowerCase().includes(q)
      );
    });
  }, [query, category, access]);

  const hasFilters = query.trim() !== "" || category !== "All" || access !== "All";

  return (
    <div className="space-y-4">
      {/* Search + access filter */}
      <div className="flex flex-col gap-3 sm:flex-row sm:items-center">
        <div className="relative flex-1">
          <Search
            size={15}
            className="pointer-events-none absolute top-1/2 left-3.5 -translate-y-1/2 text-[var(--muted)]"
          />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Filter MCP tools by name or description…"
            aria-label="Filter MCP tools"
            className="min-h-10 w-full rounded-lg border border-[var(--hairline)] bg-[var(--surface)] py-2 pr-9 pl-10 text-[14px] text-[var(--strong)] placeholder:text-[var(--muted)] focus:border-[var(--hairline-strong)] focus:outline-none"
          />
          {query && (
            <button
              type="button"
              onClick={() => setQuery("")}
              aria-label="Clear filter"
              className="absolute top-1/2 right-2 inline-flex h-7 w-7 -translate-y-1/2 cursor-pointer items-center justify-center rounded-md text-[var(--muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--strong)]"
            >
              <X size={14} />
            </button>
          )}
        </div>

        <div
          role="group"
          aria-label="Filter by access level"
          className="inline-flex shrink-0 items-center gap-0.5 rounded-full border border-[var(--hairline)] bg-[var(--surface)] p-1 font-mono text-[12px]"
        >
          {ACCESS_FILTERS.map((a) => {
            const active = access === a;
            return (
              <button
                key={a}
                type="button"
                aria-pressed={active}
                onClick={() => setAccess(a)}
                className={`inline-flex h-8 cursor-pointer items-center rounded-full px-3 transition-all duration-150 active:scale-95 ${
                  active
                    ? "bg-[var(--accent-soft)] text-[var(--strong)]"
                    : "text-[var(--muted)] hover:text-[var(--strong)]"
                }`}
              >
                {a}
              </button>
            );
          })}
        </div>
      </div>

      {/* Category pill filters + count */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div role="tablist" aria-label="Tool categories" className="flex flex-wrap gap-1.5">
          {CATEGORIES.map((cat) => {
            const active = category === cat;
            return (
              <button
                key={cat}
                role="tab"
                type="button"
                aria-selected={active}
                onClick={() => setCategory(cat)}
                className={`inline-flex min-h-8 cursor-pointer items-center rounded-full border px-3 font-mono text-[12px] transition-all duration-150 active:scale-95 ${
                  active
                    ? "border-[var(--hairline-strong)] bg-[var(--accent-soft)] text-[var(--strong)]"
                    : "border-[var(--hairline)] bg-[var(--surface)] text-[var(--muted)] hover:border-[var(--hairline-strong)] hover:text-[var(--strong)]"
                }`}
              >
                {cat}
              </button>
            );
          })}
        </div>

        <div className="flex items-center gap-2 font-mono text-[12px] text-[var(--muted)]">
          <span>
            {filtered.length} of {MCP_TOOLS.length}
          </span>
          {hasFilters && (
            <button
              type="button"
              onClick={() => {
                setQuery("");
                setCategory("All");
                setAccess("All");
              }}
              className="link-underline cursor-pointer hover:text-[var(--strong)]"
            >
              Reset
            </button>
          )}
        </div>
      </div>

      {/* Table with deep-linkable row IDs */}
      <div className="overflow-x-auto rounded-xl border border-[var(--hairline)] bg-[var(--surface)]">
        <table className="w-full border-collapse text-left text-[14px]">
          <thead className="sticky top-0 z-10 bg-[var(--surface)]">
            <tr className="border-b border-[var(--hairline)] text-[13px] font-medium text-[var(--muted)]">
              <th className="whitespace-nowrap px-4 py-3 font-medium">Tool</th>
              <th className="whitespace-nowrap px-3 py-3 font-medium">Access</th>
              <th className="whitespace-nowrap px-3 py-3 font-medium">Category</th>
              <th className="px-4 py-3 font-medium">Description</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--hairline)]">
            {filtered.length === 0 ? (
              <tr>
                <td colSpan={4} className="px-4 py-10 text-center text-[14px] text-[var(--muted)]">
                  No MCP tools match your current filter.
                </td>
              </tr>
            ) : (
              filtered.map((tool) => (
                <tr
                  key={tool.name}
                  id={`tool-${tool.name}`}
                  className="transition-colors hover:bg-[var(--surface-hover)]"
                >
                  <td className="whitespace-nowrap px-4 py-3.5 align-top font-mono text-[13px] font-medium text-[var(--strong)]">
                    <a
                      href={`#tool-${tool.name}`}
                      className="hover:underline hover:decoration-[var(--hairline-strong)] hover:underline-offset-4"
                    >
                      {tool.name}
                    </a>
                  </td>
                  <td className="whitespace-nowrap px-3 py-3.5 align-top">
                    <span
                      className="inline-flex items-center rounded border px-1.5 py-0.5 font-mono text-[12px] font-medium"
                      style={accessBadgeStyle(tool.access)}
                    >
                      {tool.access}
                    </span>
                  </td>
                  <td className="whitespace-nowrap px-3 py-3.5 align-top text-[13px] text-[var(--muted)]">
                    {tool.category}
                  </td>
                  <td className="px-4 py-3.5 align-top leading-[1.58] text-[var(--body)]">
                    {tool.summary}
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
}
