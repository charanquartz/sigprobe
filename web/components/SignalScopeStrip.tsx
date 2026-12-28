"use client";

import { useEffect, useRef } from "react";

/**
 * Quiet 4-channel live logic/signal oscilloscope strip rendered in Canvas.
 * Honors Dark / Light / Green theme tokens, pauses offscreen, and respects reduced motion.
 */
export default function SignalScopeStrip() {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const reduceMq = window.matchMedia("(prefers-reduced-motion: reduce)");
    let raf = 0;
    let inView = true;
    let width = 0;
    let height = 36;
    let dotRgb: [number, number, number] = [255, 255, 255];

    const readColor = () => {
      const raw = getComputedStyle(document.documentElement).getPropertyValue("--dot").trim();
      if (raw.startsWith("#") && raw.length >= 7) {
        dotRgb = [
          parseInt(raw.slice(1, 3), 16),
          parseInt(raw.slice(3, 5), 16),
          parseInt(raw.slice(5, 7), 16),
        ];
      } else {
        dotRgb = document.documentElement.dataset.theme === "light" ? [15, 15, 15] : [255, 255, 255];
      }
    };

    const resize = () => {
      const rect = canvas.parentElement?.getBoundingClientRect();
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      width = Math.max(1, Math.round(rect?.width ?? 640));
      height = 34;
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
      canvas.style.width = `${width}px`;
      canvas.style.height = `${height}px`;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };

    const draw = (now: number) => {
      const t = reduceMq.matches ? 2.4 : now * 0.001;
      ctx.clearRect(0, 0, width, height);

      const [r, g, b] = dotRgb;
      const isLight = document.documentElement.dataset.theme === "light";
      const mid = height * 0.52;

      // Channel 1: subtle drifting sine carrier
      ctx.beginPath();
      for (let x = 0; x <= width; x += 4) {
        const y =
          mid +
          Math.sin(x * 0.018 - t * 2.1) * 5.2 +
          Math.sin(x * 0.044 + t * 1.1) * 1.6;
        if (x === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.strokeStyle = `rgba(${r},${g},${b},${isLight ? 0.26 : 0.16})`;
      ctx.lineWidth = isLight ? 1.15 : 1;
      ctx.stroke();

      // Channel 2: crisp JTAG TCK-like digital clock train scrolling left
      const period = 38;
      const scroll = (t * 48) % period;
      ctx.beginPath();
      let prevHi = false;
      for (let x = -period; x <= width + period; x += 2) {
        const phase = ((x + scroll) % period + period) % period;
        const burst = Math.sin((x + t * 48) * 0.0085) > -0.35;
        const hi = burst && phase < period * 0.45;
        const y = hi ? 9 : 25;
        if (x === -period) {
          ctx.moveTo(x, y);
        } else if (hi !== prevHi) {
          ctx.lineTo(x, prevHi ? 9 : 25);
          ctx.lineTo(x, y);
        } else {
          ctx.lineTo(x, y);
        }
        prevHi = hi;
      }
      ctx.strokeStyle = `rgba(${r},${g},${b},${isLight ? 0.46 : 0.28})`;
      ctx.lineWidth = isLight ? 1.25 : 1.15;
      ctx.stroke();

      // Subtle traveling edge trigger marker
      const pulseX = ((t * 150) % (width + 180)) - 90;
      const grad = ctx.createLinearGradient(pulseX - 70, 0, pulseX + 70, 0);
      grad.addColorStop(0, `rgba(${r},${g},${b},0)`);
      grad.addColorStop(0.5, `rgba(${r},${g},${b},${isLight ? 0.78 : 0.55})`);
      grad.addColorStop(1, `rgba(${r},${g},${b},0)`);
      ctx.fillStyle = grad;
      ctx.fillRect(pulseX - 70, height - 1.5, 140, 1.5);

      if (!reduceMq.matches && inView) {
        raf = requestAnimationFrame(draw);
      }
    };

    readColor();
    resize();
    if (reduceMq.matches) draw(0);
    else raf = requestAnimationFrame(draw);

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
        ? new IntersectionObserver((entries) => {
            inView = entries[0]?.isIntersecting ?? true;
            if (inView && !reduceMq.matches) {
              cancelAnimationFrame(raf);
              raf = requestAnimationFrame(draw);
            } else {
              cancelAnimationFrame(raf);
              raf = 0;
            }
          })
        : null;
    if (io) io.observe(canvas);

    const obs = new MutationObserver(() => {
      readColor();
      if (reduceMq.matches) draw(0);
    });
    obs.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });

    return () => {
      cancelAnimationFrame(raf);
      ro?.disconnect();
      io?.disconnect();
      obs.disconnect();
    };
  }, []);

  return (
    <div aria-hidden="true" className="relative h-[34px] w-full overflow-hidden opacity-85">
      <canvas ref={canvasRef} className="block h-full w-full" />
    </div>
  );
}
