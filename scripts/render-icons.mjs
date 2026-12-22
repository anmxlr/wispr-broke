import { createRequire } from "node:module";
import { readFileSync, writeFileSync } from "node:fs";

const { chromium } = createRequire(
  new URL("../ui/package.json", import.meta.url),
)("@playwright/test");

// Rasterize each size independently. At small sizes the four-bar favicon
// needs whole-pixel stems, gaps and a visible clasp on either taskbar theme.
function draw({ size, paths }) {
  const canvas = document.createElement("canvas");
  const scale = 8;
  canvas.width = canvas.height = size * scale;
  const ctx = canvas.getContext("2d");
  ctx.scale(scale, scale);
  const outline = "#646466";
  const bars = "#99999d";
  const white = "#ffffff";
  function box(x, y, w, h, radius, color) {
    ctx.fillStyle = color;
    ctx.beginPath();
    ctx.roundRect(x, y, w, h, radius);
    ctx.fill();
  }
  if (size <= 64) {
    const w = Math.round(size * 0.103);
    const gap = Math.max(1, Math.round(size * 0.063));
    const x0 = Math.floor((size - 4 * w - 3 * gap) / 2);
    const top = Math.round(size * 0.36);
    const edge = Math.max(1, Math.round(size * 0.045));
    const left = Math.round(size * 0.055);
    const right = size - left;
    const bottom = size - left;
    const radius = Math.round(size * 0.13);
    [0.23, 0.105, 0.035, 0.205].forEach((fraction, i) => {
      const y = Math.round(size * fraction);
      box(x0 + i * (w + gap), y, w, top - y + w, w / 2, bars);
    });
    box(
      left - edge / 2,
      top - edge / 2,
      right - left + edge,
      bottom - top + edge,
      radius + edge / 2,
      outline,
    );
    box(left, top, right - left, bottom - top, radius, white);
    const height = Math.max(3, Math.round(size * 0.16));
    const x = Math.round(size * 0.75);
    const y = Math.round(size * 0.67 - height / 2);
    const end = Math.min(size - edge, right + Math.round(size * 0.02));
    const dot = Math.max(1, Math.round(size * 0.083));
    box(
      x - height / 2 - edge,
      y - edge,
      end - x + height / 2 + 2 * edge,
      height + 2 * edge,
      [height, edge, edge, height],
      outline,
    );
    box(
      x - height / 2,
      y,
      end - x + height / 2,
      height,
      [height, 0, 0, height],
      white,
    );
    box(x, y + Math.floor((height - dot) / 2), dot, dot, dot / 2, outline);
  } else {
    ctx.scale(size / 188, size / 188);
    ctx.translate(90, 94);
    const wallet = new Path2D(paths[1]);
    ctx.fillStyle = bars;
    ctx.fill(new Path2D(paths[0]));
    ctx.lineWidth = 2.5;
    ctx.lineJoin = "round";
    ctx.strokeStyle = outline;
    ctx.stroke(wallet);
    ctx.fillStyle = white;
    ctx.fill(wallet, "evenodd");
    box(44, 24, 12, 12, 6, outline);
  }
  const output = document.createElement("canvas");
  output.width = output.height = size;
  const dest = output.getContext("2d");
  dest.imageSmoothingQuality = "high";
  dest.drawImage(canvas, 0, 0, size, size);
  return output.toDataURL().split(",")[1];
}

export async function render(sizes) {
  const svg = readFileSync(
    new URL("../ui/src/assets/brand/app-icon-dark.svg", import.meta.url),
    "utf8",
  );
  const paths = [...svg.matchAll(/ d="([^"]+)"/g)].map((match) => match[1]);
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    for (const size of sizes) {
      const png = await page.evaluate(draw, { size, paths });
      writeFileSync(
        new URL("../icons/png/app-icon-dark-" + size + ".png", import.meta.url),
        Buffer.from(png, "base64"),
      );
    }
  } finally {
    await browser.close();
  }
}
