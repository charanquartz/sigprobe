# SigProbe Website & Documentation (`web/`)

Static portfolio-style homepage and documentation site for **SigProbe** (built with Next.js App Router static export, React 19, TypeScript, Tailwind CSS v4, and `pnpm`).

> **Note:** SigProbe itself (`sigprobe` GTK4 desktop app and `sigprobe-cli`) runs **100% locally on Linux**. This `web/` package is purely the public landing page and documentation portal.

## Local Development

```bash
cd web
pnpm install
pnpm dev
```

Open `http://localhost:3000` (docs at `/docs`).

## Build Static Export (`out/`)

```bash
cd web
pnpm typecheck && pnpm lint && pnpm build
```

`pnpm build` syncs screenshots and the SVG icon from `../docs/screenshots/` and `../assets/` and exports static HTML/CSS/JS into `web/out/`.

## Deploy to Vercel

1. Import the `charanquartz/sigprobe` repository in Vercel.
2. Set **Root Directory** to `web`.
3. Vercel automatically detects Next.js + `web/vercel.json` (`pnpm build` → `out`).

## Deploy to Cloudflare Workers Static Assets

`web/wrangler.jsonc` is preconfigured for Cloudflare Workers Static Assets (`./out`, `404-page`, and observability enabled):

```bash
cd web
pnpm build
npx wrangler deploy
```

Or connect Git in the Cloudflare dashboard with Root Directory = `web`, Build command = `pnpm build`, and Deploy command = `npx wrangler deploy` (or Output Directory = `out` if using Cloudflare Pages).
