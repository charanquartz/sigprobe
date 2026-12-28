import type { MetadataRoute } from "next";
import { DOC_PAGES, SITE } from "@/lib/sigprobe-data";

export const dynamic = "force-static";

export default function sitemap(): MetadataRoute.Sitemap {
  const now = new Date();
  return [
    {
      url: `${SITE.url}/`,
      lastModified: now,
      changeFrequency: "weekly",
      priority: 1,
    },
    ...DOC_PAGES.map((page) => ({
      url: `${SITE.url}${page.href}/`,
      lastModified: now,
      changeFrequency: "weekly" as const,
      priority: page.slug === "" ? 0.9 : 0.8,
    })),
  ];
}
