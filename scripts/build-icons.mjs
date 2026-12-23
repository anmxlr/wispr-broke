// Repack the checked-in PNGs, or regenerate them from vector geometry with --render.
import { readFileSync, writeFileSync } from "node:fs";
const sizes = [
  16, 20, 24, 28, 32, 36, 40, 44, 48, 56, 60, 64, 72, 80, 96, 128, 256,
];
if (process.argv.includes("--render")) {
  const { render } = await import("./render-icons.mjs");
  await render([...sizes, 512, 1024]);
}
const images = sizes.map((size) => {
  const png = readFileSync(
    new URL(`../icons/png/app-icon-dark-${size}.png`, import.meta.url),
  );
  if (
    png.readUInt32BE(0) !== 0x89504e47 ||
    png.readUInt32BE(16) !== size ||
    png.readUInt32BE(20) !== size
  )
    throw new Error(`Invalid ${size}px icon`);
  return png;
});
const header = Buffer.alloc(6 + sizes.length * 16);
header.writeUInt16LE(1, 2);
header.writeUInt16LE(sizes.length, 4);
let offset = header.length;
images.forEach((png, index) => {
  const entry = 6 + index * 16;
  header[entry] = header[entry + 1] = sizes[index] % 256;
  header.writeUInt16LE(1, entry + 4);
  header.writeUInt16LE(32, entry + 6);
  header.writeUInt32LE(png.length, entry + 8);
  header.writeUInt32LE(offset, entry + 12);
  offset += png.length;
});
writeFileSync(
  new URL("../icons/icon.ico", import.meta.url),
  Buffer.concat([header, ...images]),
);
