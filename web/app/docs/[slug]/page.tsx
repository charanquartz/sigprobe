import type { Metadata } from "next";
import { notFound } from "next/navigation";
import DocsShell from "@/components/docs/DocsShell";
import {
  CliDoc,
  FlasherDoc,
  InstallationDoc,
  McpDoc,
  ProbesDoc,
  ScreenshotsDoc,
  WorkbenchDoc,
} from "@/components/docs/DocPages";
import { DOC_PAGES } from "@/lib/sigprobe-data";

const SUBPAGES = DOC_PAGES.filter((p) => p.slug !== "");

export function generateStaticParams() {
  return SUBPAGES.map((p) => ({ slug: p.slug }));
}

export async function generateMetadata({
  params,
}: {
  params: Promise<{ slug: string }>;
}): Promise<Metadata> {
  const { slug } = await params;
  const page = SUBPAGES.find((p) => p.slug === slug);
  if (!page) return { title: "Not Found" };
  return {
    title: page.title,
    description: page.summary,
  };
}

export default async function DocSubPage({
  params,
}: {
  params: Promise<{ slug: string }>;
}) {
  const { slug } = await params;
  const page = SUBPAGES.find((p) => p.slug === slug);
  if (!page) notFound();

  const content = (() => {
    switch (slug) {
      case "installation":
        return <InstallationDoc />;
      case "probes":
        return <ProbesDoc />;
      case "flasher":
        return <FlasherDoc />;
      case "mcp":
        return <McpDoc />;
      case "cli":
        return <CliDoc />;
      case "workbench":
        return <WorkbenchDoc />;
      case "screenshots":
        return <ScreenshotsDoc />;
      default:
        notFound();
    }
  })();

  return <DocsShell currentSlug={slug}>{content}</DocsShell>;
}
