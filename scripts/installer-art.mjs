// Generate lossless Windows Installer bitmaps from the same local SVGs as Settings.
// A stock Windows build machine has Edge. Use Playwright Chromium on developer PCs.
import { createRequire } from 'node:module';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const { chromium } = createRequire(new URL('../ui/package.json', import.meta.url))('@playwright/test');

function svg(name) {
  const bytes = readFileSync(new URL('../ui/src/assets/brand/' + name + '.svg', import.meta.url));
  return 'data:image/svg+xml;base64,' + bytes.toString('base64');
}

// MSI scales 24-bit, bottom-up DIBs to the current dialog font and display scale.
function bitmap(width, height, pixels) {
  const row = (width * 3 + 3) & ~3;
  const bmp = Buffer.alloc(54 + row * height);
  bmp.write('BM');
  bmp.writeUInt32LE(bmp.length, 2);
  bmp.writeUInt32LE(54, 10);
  bmp.writeUInt32LE(40, 14);
  bmp.writeUInt32LE(width, 18);
  bmp.writeUInt32LE(height, 22);
  bmp.writeUInt16LE(1, 26);
  bmp.writeUInt16LE(24, 28);
  bmp.writeUInt32LE(row * height, 34);
  for (let y = 0; y < height; ++y) {
    let dst = 54 + (height - y - 1) * row;
    for (let x = 0; x < width; ++x) {
      const src = 4 * (y * width + x);
      bmp[dst++] = pixels[src + 2];
      bmp[dst++] = pixels[src + 1];
      bmp[dst++] = pixels[src];
    }
  }
  return bmp;
}

export async function installerArt(work) {
  const browser = await chromium.launch(existsSync(chromium.executablePath()) ? {} : { channel: 'msedge' });
  try {
    const page = await browser.newPage();
    const assets = { logo: svg('logo-dark'), dark: svg('app-icon-dark'), light: svg('app-icon-light') };
    for (const [name, width, height] of [
      ['brand', 1240, 224], ['side', 1240, 784], ['banner', 1240, 148],
    ]) {
      const data = await page.evaluate(async ({ name, width, height, assets }) => {
        const canvas = document.createElement('canvas');
        canvas.width = width;
        canvas.height = height;
        const g = canvas.getContext('2d');
        const image = new Image();
        image.src = name === 'brand' ? assets.logo : name === 'side' ? assets.dark : assets.light;
        await image.decode();
        g.fillStyle = '#ffffff';
        g.fillRect(0, 0, width, height);
        if (name === 'brand') {
          g.fillStyle = '#171717';
          g.fillRect(0, 0, width, height);
          const w = 416;
          const h = w * image.naturalHeight / image.naturalWidth;
          g.drawImage(image, 72, (height - h) / 2, w, h);
          // The notch's rounded voice bars fade into the graphite surface.
          const bars = [10,14,22,18,12,22,34,44,28,18,32,48,66,50,26,18,24,16,30,62,96,126,90,52,40,66,86,54,32,22,26,14,22,48,68,56,34,26,18,12,18,12,10];
          const ink = g.createLinearGradient(600, 0, width, 0);
          for (const [at, color] of [[0,'#232323'],[0.5,'#dddddd'],[1,'#333333']]) ink.addColorStop(at, color);
          g.fillStyle = ink;
          bars.forEach((bar, i) => {
            g.beginPath();
            g.roundRect(614 + i * 15, (height - bar) / 2, 8, bar, 4);
            g.fill();
          });
        } else if (name === 'side') {
          g.fillStyle = '#171717';
          g.fillRect(0, 0, 378, height);
          g.drawImage(image, 105, 90, 168, 168);
        } else {
          g.drawImage(image, width - 142, 30, 88, 88);
        }
        const bytes = g.getImageData(0, 0, width, height).data;
        let raw = '';
        for (let i = 0; i < bytes.length; i += 16384) {
          raw += String.fromCharCode(...bytes.subarray(i, i + 16384));
        }
        return btoa(raw);
      }, { name, width, height, assets });
      writeFileSync(join(work, name + '.bmp'), bitmap(width, height, Buffer.from(data, 'base64')));
    }
  } finally {
    await browser.close();
  }
}
