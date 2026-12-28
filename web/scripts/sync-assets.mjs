import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const webDir = path.resolve(__dirname, "..");
const repoDir = path.resolve(webDir, "..");

const srcIcon = path.join(repoDir, "assets", "in.cqrtz.SigProbe.svg");
const dstIcon = path.join(webDir, "public", "sigprobe-icon.svg");
const dstAppIcon = path.join(webDir, "app", "icon.svg");
const pyScript = path.join(__dirname, "convert-images.py");

// Convert 1440×900 PNG captures to WebP and generate public/og-image.png
// Falls back cleanly if Python/PIL is unavailable on a remote CI builder and WebPs are already committed.
if (fs.existsSync(pyScript)) {
  try {
    execFileSync("python3", [pyScript], { stdio: "inherit" });
  } catch {
    console.warn("Skipping Python WebP conversion (using pre-generated assets in public/).");
  }
}

if (fs.existsSync(srcIcon)) {
  fs.mkdirSync(path.dirname(dstIcon), { recursive: true });
  fs.copyFileSync(srcIcon, dstIcon);
  fs.mkdirSync(path.dirname(dstAppIcon), { recursive: true });
  fs.copyFileSync(srcIcon, dstAppIcon);
}
