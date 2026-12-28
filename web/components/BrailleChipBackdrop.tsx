"use client";

import { useEffect, useRef } from "react";

export type BrailleScene = "chip" | "not-found";

export const RIPPLE_EVENT = "sigprobe:braille-ripple";

const BAYER4 = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5].map(
  (v) => (v + 0.5) / 16
);

const clamp01 = (v: number) => (v < 0 ? 0 : v > 1 ? 1 : v);
const smoothstep = (e0: number, e1: number, x: number) => {
  const u = clamp01((x - e0) / (e1 - e0));
  return u * u * (3 - 2 * u);
};

function readCssColor(name: string, fallback: [number, number, number]): [number, number, number] {
  const raw = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  if (raw.startsWith("#")) {
    const hex = raw.slice(1);
    if (hex.length === 3) {
      return [
        parseInt(hex[0] + hex[0], 16),
        parseInt(hex[1] + hex[1], 16),
        parseInt(hex[2] + hex[2], 16),
      ];
    }
    if (hex.length >= 6) {
      return [
        parseInt(hex.slice(0, 2), 16),
        parseInt(hex.slice(2, 4), 16),
        parseInt(hex.slice(4, 6), 16),
      ];
    }
  }
  const m = raw.match(/[\d.]+/g);
  if (!m || m.length < 3) return fallback;
  return [Number(m[0]), Number(m[1]), Number(m[2])];
}

function roundBoxSdf(
  x: number,
  y: number,
  cx: number,
  cy: number,
  hw: number,
  hh: number,
  r: number
): number {
  const qx = Math.abs(x - cx) - hw + r;
  const qy = Math.abs(y - cy) - hh + r;
  return Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - r;
}

function norm3(x: number, y: number, z: number): [number, number, number] {
  const len = Math.hypot(x, y, z) || 1;
  return [x / len, y / len, z / len];
}

const KEY_LIGHT = norm3(-0.52, -0.68, 0.52);
const FILL_LIGHT = norm3(0.7, -0.25, 0.66);

function shadeLambert(nx: number, ny: number, nz: number, ambient = 0.14): number {
  const ndl = Math.max(0, nx * KEY_LIGHT[0] + ny * KEY_LIGHT[1] + nz * KEY_LIGHT[2]);
  const fill = Math.max(0, nx * FILL_LIGHT[0] + ny * FILL_LIGHT[1] + nz * FILL_LIGHT[2]);
  const hx = KEY_LIGHT[0];
  const hy = KEY_LIGHT[1];
  const hz = KEY_LIGHT[2] + 1;
  const hLen = Math.hypot(hx, hy, hz) || 1;
  const ndh = Math.max(0, (nx * hx + ny * hy + nz * hz) / hLen);
  const spec = Math.pow(ndh, 22) * 0.36;
  return clamp01(ambient + ndl * 0.66 + fill * 0.14 + spec);
}

/**
 * CAD-accurate, high-clarity 3D Braille dot-matrix QFP microprocessor renderer.
 * Key refinements over the first port:
 * - True pinpoint dot pitch (clean negative space between dots — zero white blob mush)
 * - Clean recessed epoxy bevels, sharp Pin-1 dimple, crisp 28 rectangular gull-wing leads
 * - Solder pad footprints beneath every lead + subtle PCB fan-out clock pulses
 * - Calm radial radar ping kept strictly on the outer architectural grid (zero washout glare)
 */
export default function BrailleChipBackdrop({ scene = "chip" }: { scene?: BrailleScene }) {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const reduceMq = window.matchMedia("(prefers-reduced-motion: reduce)");
    const pointer = { x: -9999, y: -9999, nx: 0, ny: 0, ex: 0, ey: 0, active: false };
    let rippleX = -9999;
    let rippleY = -9999;
    let rippleStart = -10000;
    let raf = 0;
    let inView = true;
    let width = 0;
    let height = 0;
    let bg: [number, number, number] = [10, 10, 10];
    let fg: [number, number, number] = [244, 244, 244];
    let isLight = false;

    const MAX_DIM = 192;
    const gridLum = new Float32Array(MAX_DIM * MAX_DIM);
    const gridZ = new Float32Array(MAX_DIM * MAX_DIM);
    const gridCrisp = new Uint8Array(MAX_DIM * MAX_DIM); // bypass Bayer dither for edges/pins/dimple
    const TIER_ALPHA_DARK = [0.22, 0.45, 0.74, 1.0];
    const TIER_ALPHA_LIGHT = [0.46, 0.68, 0.88, 1.0];
    const bucketX: number[][] = [[], [], [], []];
    const bucketY: number[][] = [[], [], [], []];
    const bucketR: number[][] = [[], [], [], []];

    const syncPalette = () => {
      bg = readCssColor("--background", [10, 10, 10]);
      fg = readCssColor("--dot", [244, 244, 244]);
      isLight = document.documentElement.dataset.theme === "light";
    };

    const resize = () => {
      const parent = canvas.parentElement;
      const rect = parent?.getBoundingClientRect();
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      width = Math.max(1, Math.round(rect?.width ?? window.innerWidth));
      height = Math.max(1, Math.round(rect?.height ?? window.innerHeight));
      canvas.width = Math.max(1, Math.round(width * dpr));
      canvas.height = Math.max(1, Math.round(height * dpr));
      canvas.style.width = `${width}px`;
      canvas.style.height = `${height}px`;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };

    const resetGrid = (cols: number, rows: number) => {
      const total = cols * rows;
      gridLum.fill(0, 0, total);
      gridZ.fill(-1e9, 0, total);
      gridCrisp.fill(0, 0, total);
    };

    const plotDot = (
      cols: number,
      rows: number,
      px: number,
      py: number,
      depth: number,
      lum: number,
      crisp = false
    ) => {
      if (px < 0 || py < 0 || px >= cols || py >= rows) return;
      const idx = py * cols + px;
      if (depth > gridZ[idx] - (crisp ? 0.0008 : 0)) {
        gridZ[idx] = depth;
        gridLum[idx] = clamp01(lum);
        gridCrisp[idx] = crisp ? 1 : 0;
      }
    };

    const rot3 = (
      x: number,
      y: number,
      z: number,
      sinY: number,
      cosY: number,
      sinX: number,
      cosX: number
    ): [number, number, number] => {
      const x1 = x * cosY + z * sinY;
      const z1 = -x * sinY + z * cosY;
      const y2 = y * cosX - z1 * sinX;
      const z2 = y * sinX + z1 * cosX;
      return [x1, y2, z2];
    };

    const flushGrid = (
      cols: number,
      rows: number,
      cx: number,
      cy: number,
      step: number,
      dotR: number,
      masterOpacity: number,
      rippleOn: boolean,
      rippleAge: number
    ) => {
      const ox0 = cx - cols * step * 0.5;
      const oy0 = cy - rows * step * 0.5;

      for (let py = 0; py < rows; py++) {
        const sy = oy0 + py * step;
        const rowOff = py * cols;
        for (let px = 0; px < cols; px++) {
          const idx = rowOff + px;
          let lum = gridLum[idx];
          if (lum <= 0.02) continue;
          const sx = ox0 + px * step;
          const crisp = gridCrisp[idx] === 1;

          // Gentle local cursor illumination
          if (pointer.active) {
            const pd = Math.hypot(sx - pointer.x, sy - pointer.y);
            if (pd < 120) {
              const k = 1 - pd / 120;
              lum = Math.min(1, lum + k * k * 0.34);
            }
          }

          // Click-triggered ripple ring
          if (rippleOn) {
            const rd = Math.hypot(sx - rippleX, sy - rippleY);
            const front = rippleAge * 390;
            const ring = Math.exp(-Math.pow((rd - front) / 22, 2)) * (1 - rippleAge / 1.25);
            lum = Math.min(1, lum + ring * 0.55);
          }

          if (!crisp) {
            const threshold = BAYER4[(py & 3) * 4 + (px & 3)];
            if (lum <= threshold * 0.94) continue;
          } else if (lum < 0.14) {
            continue;
          }

          const tier = lum > 0.8 ? 3 : lum > 0.54 ? 2 : lum > 0.32 ? 1 : 0;
          // Compensate for paper-vs-emission optical weight so Light theme reads like crisp drafting ink
          const r = dotR * (
            isLight
              ? crisp ? 0.72 + 0.34 * lum : 0.58 + 0.44 * lum
              : crisp ? 0.62 + 0.38 * lum : 0.44 + 0.48 * lum
          );
          bucketX[tier].push(sx);
          bucketY[tier].push(sy);
          bucketR[tier].push(r);
        }
      }

      const activeTiers = isLight ? TIER_ALPHA_LIGHT : TIER_ALPHA_DARK;
      for (let tier = 0; tier < 4; tier++) {
        const xs = bucketX[tier];
        const ys = bucketY[tier];
        const rs = bucketR[tier];
        if (xs.length === 0) continue;
        ctx.beginPath();
        for (let i = 0; i < xs.length; i++) {
          const x = xs[i];
          const y = ys[i];
          const r = rs[i];
          ctx.moveTo(x + r, y);
          ctx.arc(x, y, r, 0, Math.PI * 2);
        }
        const a = masterOpacity * activeTiers[tier];
        ctx.fillStyle = `rgba(${fg[0]}, ${fg[1]}, ${fg[2]}, ${a.toFixed(3)})`;
        ctx.fill();
        xs.length = 0;
        ys.length = 0;
        rs.length = 0;
      }
    };

    const plotSeg = (
      cols: number,
      rows: number,
      scale: number,
      K: number,
      step: number,
      p0: [number, number, number],
      p1: [number, number, number],
      lum: number,
      samples: number,
      crisp = true
    ) => {
      for (let i = 0; i <= samples; i++) {
        const u = i / samples;
        const x = p0[0] + (p1[0] - p0[0]) * u;
        const y = p0[1] + (p1[1] - p0[1]) * u;
        const z = p0[2] + (p1[2] - p0[2]) * u;
        const ooz = 1 / (K + z);
        const sx = Math.round(cols * 0.5 + (scale * ooz * x) / step);
        const sy = Math.round(rows * 0.5 + (scale * ooz * y) / step);
        plotDot(cols, rows, sx, sy, ooz, lum, crisp);
      }
    };

    // High-precision isometric 3D QFP-28 microcontroller package
    const drawChipScene = (
      t: number,
      cx: number,
      cy: number,
      size: number,
      step: number,
      dotR: number,
      masterOpacity: number,
      rippleOn: boolean,
      rippleAge: number
    ) => {
      const cols = Math.min(MAX_DIM, Math.ceil((size * 3.15) / step));
      const rows = Math.min(MAX_DIM, Math.ceil((size * 3.15) / step));
      resetGrid(cols, rows);

      // Clean steady CAD 3/4 isometric angle with gentle breathing & pointer tilt
      const yaw = 0.72 + Math.sin(t * 0.28) * 0.1 + pointer.ex * 0.22;
      const pitch = 0.58 + Math.sin(t * 0.22) * 0.04 + pointer.ey * 0.14;
      const sinY = Math.sin(yaw);
      const cosY = Math.cos(yaw);
      const sinX = Math.sin(pitch);
      const cosX = Math.cos(pitch);
      const K = 5.4;
      const scale = size * 3.05;
      const hoverY = Math.sin(t * 1.15) * 0.025;

      const pkgH = 0.64; // epoxy body half-size
      const pkgT = 0.17; // package thickness
      const topY = hoverY - pkgT * 0.5;
      const botY = hoverY + pkgT * 0.5;
      const dieH = 0.31; // silicon die pocket half-size
      const pulsePhase = (t * 0.62) % 1;

      const projectPlot = (
        lx: number,
        ly: number,
        lz: number,
        lum: number,
        crisp = false
      ) => {
        const [wx, wy, wz] = rot3(lx, ly, lz, sinY, cosY, sinX, cosX);
        const ooz = 1 / (K + wz);
        plotDot(
          cols,
          rows,
          Math.round(cols * 0.5 + (scale * ooz * wx) / step),
          Math.round(rows * 0.5 + (scale * ooz * wy) / step),
          ooz,
          lum,
          crisp
        );
      };

      // 1. Matte epoxy top face + chamfered outer bevel + recessed die pocket + Pin-1 dimple
      const res = 0.015;
      for (let lz = -pkgH; lz <= pkgH; lz += res) {
        for (let lx = -pkgH; lx <= pkgH; lx += res) {
          const sd = roundBoxSdf(lx, lz, 0, 0, pkgH, pkgH, 0.065);
          if (sd > 0) continue;

          const outerRim = sd > -0.022;
          const outerBevel = smoothstep(-0.075, -0.015, sd);
          const dieSd = roundBoxSdf(lx, lz, 0, 0, dieH, dieH, 0.032);
          const coreSd = roundBoxSdf(lx, lz, 0, 0, 0.115, 0.115, 0.018);

          // Crisp Pin-1 orientation circular dimple near (-0.47, -0.47)
          const pin1Dist = Math.hypot(lx + 0.47, lz + 0.47);
          const pin1Ring = pin1Dist >= 0.044 && pin1Dist <= 0.064;
          const pin1Hole = pin1Dist < 0.044;

          let ly = topY;
          let lum = 0.24;
          let crisp = false;

          if (outerRim) {
            // Crisp CAD chamfer highlight around top perimeter
            const [wnx, wny, wnz] = rot3(lx * 0.65, -0.76, lz * 0.65, sinY, cosY, sinX, cosX);
            lum = 0.72 + shadeLambert(wnx, wny, -wnz, 0.2) * 0.28;
            crisp = true;
          } else if (dieSd <= 0) {
            // Slightly raised brushed silicon heat spreader
            const dRim = dieSd > -0.018;
            ly = topY - 0.036;
            const [wnx, wny, wnz] = rot3(lx * 0.16, -0.97, lz * 0.16, sinY, cosY, sinX, cosX);
            lum = shadeLambert(wnx, wny, -wnz, 0.26) * 0.72;

            if (dRim) {
              lum = 0.94;
              crisp = true;
            } else if (Math.abs(coreSd) < 0.013) {
              lum = 0.95;
              crisp = true;
            } else if (coreSd < 0) {
              // Calm dark silicon core cavity with breathing center pulse
              lum = 0.16 + 0.28 * (0.5 + 0.5 * Math.sin(t * 2.8));
            } else {
              // Crisp orthogonal bond wires radiating outward from core to die perimeter
              const onTrace =
                (Math.abs(lx) < 0.011 && Math.abs(lz) > 0.12 && Math.abs(lz) < dieH - 0.03) ||
                (Math.abs(lz) < 0.011 && Math.abs(lx) > 0.12 && Math.abs(lx) < dieH - 0.03);
              if (onTrace) {
                const dist = Math.max(Math.abs(lx), Math.abs(lz));
                const head = 0.12 + pulsePhase * (dieH - 0.15);
                const pulse = Math.exp(-Math.pow((dist - head) / 0.035, 2));
                lum = 0.42 + pulse * 0.58;
                crisp = pulse > 0.35;
              }
            }
          } else if (Math.abs(dieSd - 0.025) < 0.014) {
            // Deep recessed groove shadow framing the die
            lum = 0.05;
          } else if (pin1Ring) {
            lum = 0.88 + 0.12 * Math.sin(t * 3.2);
            crisp = true;
          } else if (pin1Hole) {
            ly = topY + 0.018;
            lum = 0.1;
          } else {
            // Matte epoxy substrate with subtle bevel gradient
            const [wnx, wny, wnz] = rot3(lx * 0.1, -0.99, lz * 0.1, sinY, cosY, sinX, cosX);
            lum = shadeLambert(wnx, wny, -wnz, 0.15) * 0.46 + outerBevel * 0.16;

            // Quiet diagonal corner laser alignment ticks on substrate
            const diagX = Math.abs(lx - 0.48) < 0.012 && lz > 0.38 && lz < 0.52;
            const diagZ = Math.abs(lz - 0.48) < 0.012 && lx > 0.38 && lx < 0.52;
            if (diagX || diagZ) {
              lum = 0.65;
              crisp = true;
            }
          }

          projectPlot(lx, ly, lz, lum, crisp);
        }
      }

      // 2. Crisp solid vertical epoxy side walls + bottom rim edge
      const wallSamples = 58;
      const wallLevels = 9;
      for (let i = 0; i <= wallSamples; i++) {
        const u = (i / wallSamples - 0.5) * 2 * (pkgH - 0.045);
        for (let lv = 0; lv <= wallLevels; lv++) {
          const ly = topY + (lv / wallLevels) * pkgT;
          const isBottom = lv === wallLevels;
          const isTop = lv === 0;
          const sides: [number, number, number, number][] = [
            [u, pkgH, 0, 1],
            [u, -pkgH, 0, -1],
            [pkgH, u, 1, 0],
            [-pkgH, u, -1, 0],
          ];
          for (const [sx, sz, nx, nz] of sides) {
            const [wnx, wny, wnz] = rot3(nx, 0, nz, sinY, cosY, sinX, cosX);
            let lum = shadeLambert(wnx, wny, -wnz, 0.12) * 0.68;
            if (isTop) lum = Math.max(lum, 0.78);
            if (isBottom) lum = Math.max(lum, 0.44);
            projectPlot(sx, ly, sz, lum, isTop || isBottom);
          }
        }
      }

      // 3. 28 Precision straight gull-wing metal leads + PCB solder pads + subtle clock ticks
      const pinOffsets = [-0.45, -0.3, -0.15, 0, 0.15, 0.3, 0.45];
      const footY = botY + 0.045;
      const midLeadY = hoverY + 0.01;
      for (let pi = 0; pi < pinOffsets.length; pi++) {
        const off = pinOffsets[pi];
        const pinDefs: [number, number, number, number][] = [
          [off, pkgH, 0, 1],
          [off, -pkgH, 0, -1],
          [pkgH, off, 1, 0],
          [-pkgH, off, -1, 0],
        ];
        for (let si = 0; si < pinDefs.length; si++) {
          const [px, pz, dx, dz] = pinDefs[si];
          const nx = -dz;
          const nz = dx;
          // Crisp rectangular metal lead thickness (two parallel rails)
          const halfW = 0.018;
          const activity = Math.sin(t * 2.6 + pi * 0.9 + si * 1.35) > 0.72;
          const shoulderLum = activity ? 1.0 : 0.84;
          const bodyLum = activity ? 0.92 : 0.62;

          for (const wSign of [-1, 1]) {
            const ox = px + nx * halfW * wSign;
            const oz = pz + nz * halfW * wSign;
            const p0 = rot3(ox, midLeadY, oz, sinY, cosY, sinX, cosX);
            const p1 = rot3(ox + dx * 0.11, midLeadY, oz + dz * 0.11, sinY, cosY, sinX, cosX);
            const p2 = rot3(ox + dx * 0.16, footY, oz + dz * 0.16, sinY, cosY, sinX, cosX);
            const p3 = rot3(ox + dx * 0.27, footY, oz + dz * 0.27, sinY, cosY, sinX, cosX);
            plotSeg(cols, rows, scale, K, step, p0, p1, shoulderLum, 6, true);
            plotSeg(cols, rows, scale, K, step, p1, p2, bodyLum, 7, true);
            plotSeg(cols, rows, scale, K, step, p2, p3, shoulderLum, 6, true);
          }

          // Subtle PCB landing pad + single quiet streaming signal packet on alternating pins
          if ((pi + si) % 2 === 0) {
            const travel = (t * 0.52 + pi * 0.27 + si * 0.39) % 1;
            const padStart = rot3(
              px + dx * 0.31,
              footY + 0.008,
              pz + dz * 0.31,
              sinY,
              cosY,
              sinX,
              cosX
            );
            const padEnd = rot3(
              px + dx * 0.56,
              footY + 0.008,
              pz + dz * 0.56,
              sinY,
              cosY,
              sinX,
              cosX
            );
            plotSeg(cols, rows, scale, K, step, padStart, padEnd, 0.22, 8, false);

            const pkt = rot3(
              px + dx * (0.31 + travel * 0.28),
              footY + 0.008,
              pz + dz * (0.31 + travel * 0.28),
              sinY,
              cosY,
              sinX,
              cosX
            );
            const ooz = 1 / (K + pkt[2]);
            plotDot(
              cols,
              rows,
              Math.round(cols * 0.5 + (scale * ooz * pkt[0]) / step),
              Math.round(rows * 0.5 + (scale * ooz * pkt[1]) / step),
              ooz,
              (1 - travel) * 0.92,
              true
            );
          }
        }
      }

      // 4. Clean subtle framing brackets on PCB plane
      const b = 1.12;
      const bLen = 0.16;
      for (const sx of [-1, 1]) {
        for (const sz of [-1, 1]) {
          const c0 = rot3(sx * b, footY + 0.01, sz * b, sinY, cosY, sinX, cosX);
          const c1 = rot3(sx * (b - bLen), footY + 0.01, sz * b, sinY, cosY, sinX, cosX);
          const c2 = rot3(sx * b, footY + 0.01, sz * (b - bLen), sinY, cosY, sinX, cosX);
          plotSeg(cols, rows, scale, K, step, c0, c1, 0.44, 8, true);
          plotSeg(cols, rows, scale, K, step, c0, c2, 0.44, 8, true);
        }
      }

      flushGrid(cols, rows, cx, cy, step, dotR, masterOpacity, rippleOn, rippleAge);
    };

    // Clean 3D extruded `4 0 4` monolith
    const draw404Scene = (
      t: number,
      cx: number,
      cy: number,
      size: number,
      step: number,
      dotR: number,
      masterOpacity: number,
      rippleOn: boolean,
      rippleAge: number
    ) => {
      const cols = Math.min(MAX_DIM, Math.ceil((size * 3.0) / step));
      const rows = Math.min(MAX_DIM, Math.ceil((size * 3.0) / step));
      resetGrid(cols, rows);

      const yaw = Math.sin(t * 0.3) * 0.22 + pointer.ex * 0.28;
      const pitch = Math.sin(t * 0.24) * 0.06 + pointer.ey * 0.14;
      const sinY = Math.sin(yaw);
      const cosY = Math.cos(yaw);
      const sinX = Math.sin(pitch);
      const cosX = Math.cos(pitch);
      const K = 5.0;
      const scale = size * 2.85;
      const depth = 0.22;

      const fourSdf = (x: number, y: number): number => {
        const stem = roundBoxSdf(x, y, 0.13, 0, 0.075, 0.44, 0.015);
        const bar = roundBoxSdf(x, y, -0.02, 0.13, 0.27, 0.072, 0.015);
        const ax = -0.22;
        const ay = 0.12;
        const bx = 0.09;
        const by = -0.4;
        const pax = x - ax;
        const pay = y - ay;
        const bax = bx - ax;
        const bay = by - ay;
        const h = clamp01((pax * bax + pay * bay) / (bax * bax + bay * bay));
        const diag = Math.hypot(pax - bax * h, pay - bay * h) - 0.074;
        return Math.min(stem, bar, diag);
      };

      const zeroSdf = (x: number, y: number): number => {
        const outer = roundBoxSdf(x, y, 0, 0, 0.28, 0.44, 0.22);
        const inner = roundBoxSdf(x, y, 0, 0, 0.135, 0.295, 0.1);
        return Math.max(outer, -inner);
      };

      const glyphSdf = (x: number, y: number): number =>
        Math.min(fourSdf(x + 0.74, y), zeroSdf(x, y), fourSdf(x - 0.74, y));

      const glitchActive = Math.sin(t * 2.0) > 0.78;
      const glitchBandY = Math.sin(t * 5.2) * 0.28;

      const res = 0.014;
      for (let ly = -0.48; ly <= 0.48; ly += res) {
        const bandShift = glitchActive && Math.abs(ly - glitchBandY) < 0.05 ? 0.06 : 0;
        for (let lx = -1.08; lx <= 1.08; lx += res) {
          const sx0 = lx - bandShift;
          const sd = glyphSdf(sx0, ly);
          if (sd > 0) continue;

          const eps = 0.012;
          const gx = (glyphSdf(sx0 + eps, ly) - glyphSdf(sx0 - eps, ly)) / (2 * eps);
          const gy = (glyphSdf(sx0, ly + eps) - glyphSdf(sx0, ly - eps)) / (2 * eps);
          const bevel = smoothstep(-0.045, 0, sd);
          const nX = gx * bevel * 0.72;
          const nY = gy * bevel * 0.72;
          const nZ = -Math.sqrt(Math.max(0.12, 1 - nX * nX - nY * nY));

          const [wx, wy, wz] = rot3(lx, ly, -depth * 0.5, sinY, cosY, sinX, cosX);
          const [wnx, wny, wnz] = rot3(nX, nY, nZ, sinY, cosY, sinX, cosX);
          const ooz = 1 / (K + wz);
          const rim = sd > -0.02;
          const lum = clamp01(
            shadeLambert(wnx, wny, -wnz, 0.22) + (rim ? 0.28 : 0) + (bandShift ? 0.2 : 0)
          );
          plotDot(
            cols,
            rows,
            Math.round(cols * 0.5 + (scale * ooz * wx) / step),
            Math.round(rows * 0.5 + (scale * ooz * wy) / step),
            ooz,
            lum,
            rim
          );

          if (sd > -0.026) {
            for (let z = -depth * 0.5 + 0.036; z <= depth * 0.5; z += 0.038) {
              const [ex, ey, ez] = rot3(lx, ly, z, sinY, cosY, sinX, cosX);
              const eOoz = 1 / (K + ez);
              plotDot(
                cols,
                rows,
                Math.round(cols * 0.5 + (scale * eOoz * ex) / step),
                Math.round(rows * 0.5 + (scale * eOoz * ey) / step),
                eOoz,
                Math.max(0.2, 0.42 * (1 - (z + depth * 0.5) / (depth * 1.4))),
                false
              );
            }
          }
        }
      }

      flushGrid(cols, rows, cx, cy, step, dotR, masterOpacity, rippleOn, rippleAge);
    };

    const draw = (now: number) => {
      const t = reduceMq.matches ? 0 : now * 0.001;
      const rippleAge = (now - rippleStart) / 1000;
      const rippleOn = rippleAge >= 0 && rippleAge < 1.25;
      const ambientRing = ((t * 135) % 460) + 150;

      const targetX = pointer.active ? pointer.nx : 0;
      const targetY = pointer.active ? pointer.ny : 0;
      pointer.ex += (targetX - pointer.ex) * 0.07;
      pointer.ey += (targetY - pointer.ey) * 0.07;

      ctx.fillStyle = `rgb(${bg[0]} ${bg[1]} ${bg[2]})`;
      ctx.fillRect(0, 0, width, height);

      const isDesktop = width >= 900;
      const cx = isDesktop ? width * 0.72 : width * 0.5;
      const cy = isDesktop ? height * 0.5 : height * 0.6;
      const size = isDesktop
        ? Math.min(width * 0.27, height * 0.49, 385)
        : Math.min(width * 0.44, 200);

      // Pinpoint crisp matrix pitch with slightly heavier drafting ink on Light warm paper
      const step = isDesktop ? 4.8 : 5.0;
      const dotR = isDesktop ? (isLight ? 1.52 : 1.32) : isLight ? 1.38 : 1.2;
      const masterOpacity = isDesktop ? (isLight ? 1.0 : 0.98) : isLight ? 0.22 : 0.14;

      // Quiet architectural outer micro-grid with calm radar ring (kept strictly outside chip glare)
      const bgStep = 24;
      const baseAlpha = isLight ? 0.115 : 0.048;
      const baseDotR = isLight ? 0.95 : 0.8;
      const pingDotR = isLight ? 1.45 : 1.25;
      const brightPts: [number, number][] = [];
      ctx.beginPath();
      for (let y = bgStep / 2; y < height; y += bgStep) {
        for (let x = bgStep / 2; x < width; x += bgStep) {
          const dist = Math.hypot(x - cx, y - cy);
          const ping = Math.exp(-Math.pow((dist - ambientRing) / 28, 2));
          const clickPing = rippleOn
            ? Math.exp(-Math.pow((Math.hypot(x - rippleX, y - rippleY) - rippleAge * 390) / 26, 2)) *
              (1 - rippleAge / 1.25)
            : 0;
          if (dist > size * 0.8 && (ping > 0.38 || clickPing > 0.25)) {
            brightPts.push([x, y]);
          } else {
            ctx.moveTo(x + baseDotR, y);
            ctx.arc(x, y, baseDotR, 0, Math.PI * 2);
          }
        }
      }
      ctx.fillStyle = `rgba(${fg[0]}, ${fg[1]}, ${fg[2]}, ${baseAlpha})`;
      ctx.fill();

      if (brightPts.length > 0) {
        ctx.beginPath();
        for (const [x, y] of brightPts) {
          ctx.moveTo(x + pingDotR, y);
          ctx.arc(x, y, pingDotR, 0, Math.PI * 2);
        }
        ctx.fillStyle = `rgba(${fg[0]}, ${fg[1]}, ${fg[2]}, ${isLight ? 0.36 : 0.22})`;
        ctx.fill();
      }

      if (scene === "not-found") {
        draw404Scene(t, cx, cy, size, step, dotR, masterOpacity, rippleOn, rippleAge);
      } else {
        drawChipScene(t, cx, cy, size, step, dotR, masterOpacity, rippleOn, rippleAge);
      }

      if (!reduceMq.matches && inView) {
        raf = requestAnimationFrame(draw);
      }
    };

    const startLoop = () => {
      cancelAnimationFrame(raf);
      if (reduceMq.matches) draw(0);
      else if (inView) raf = requestAnimationFrame(draw);
    };

    const onMove = (ev: PointerEvent) => {
      const rect = canvas.getBoundingClientRect();
      pointer.x = ev.clientX - rect.left;
      pointer.y = ev.clientY - rect.top;
      pointer.nx = (pointer.x / Math.max(1, width)) * 2 - 1;
      pointer.ny = (pointer.y / Math.max(1, height)) * 2 - 1;
      pointer.active = pointer.y >= -40 && pointer.y <= height + 40;
      if (reduceMq.matches) draw(0);
    };
    const onDown = (ev: PointerEvent) => {
      if (ev.target instanceof Element && ev.target.closest("a, button, input")) return;
      const rect = canvas.getBoundingClientRect();
      if (ev.clientY < rect.top || ev.clientY > rect.bottom) return;
      rippleX = ev.clientX - rect.left;
      rippleY = ev.clientY - rect.top;
      rippleStart = performance.now();
    };
    const onRipple = () => {
      rippleX = width >= 900 ? width * 0.72 : width * 0.5;
      rippleY = width >= 900 ? height * 0.5 : height * 0.6;
      rippleStart = performance.now();
      if (!raf && !reduceMq.matches && inView) raf = requestAnimationFrame(draw);
    };
    const onLeave = () => {
      pointer.active = false;
      if (reduceMq.matches) draw(0);
    };
    const onTheme = () => {
      syncPalette();
      if (reduceMq.matches) draw(0);
    };

    syncPalette();
    resize();
    startLoop();

    const ro =
      canvas.parentElement && typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => {
            resize();
            cancelAnimationFrame(raf);
            draw(reduceMq.matches ? 0 : performance.now());
          })
        : null;
    if (ro && canvas.parentElement) ro.observe(canvas.parentElement);

    const io =
      typeof IntersectionObserver !== "undefined"
        ? new IntersectionObserver(
            (entries) => {
              inView = entries[0]?.isIntersecting ?? true;
              if (inView && !reduceMq.matches) {
                cancelAnimationFrame(raf);
                raf = requestAnimationFrame(draw);
              } else {
                cancelAnimationFrame(raf);
                raf = 0;
              }
            },
            { threshold: 0 }
          )
        : null;
    if (io) io.observe(canvas);

    const obs = new MutationObserver(onTheme);
    obs.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    window.addEventListener("pointermove", onMove, { passive: true });
    window.addEventListener("pointerdown", onDown, { passive: true });
    window.addEventListener(RIPPLE_EVENT, onRipple);
    document.addEventListener("pointerleave", onLeave);

    return () => {
      cancelAnimationFrame(raf);
      ro?.disconnect();
      io?.disconnect();
      obs.disconnect();
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerdown", onDown);
      window.removeEventListener(RIPPLE_EVENT, onRipple);
      document.removeEventListener("pointerleave", onLeave);
    };
  }, [scene]);

  return (
    <canvas
      ref={canvasRef}
      aria-hidden="true"
      className="pointer-events-none absolute inset-0 z-0 h-full w-full"
    />
  );
}
