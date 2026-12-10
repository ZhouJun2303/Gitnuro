#!/usr/bin/env node
/**
 * Renders the agent brand tiles in scripts/agent-icons.json to PNG, plus the
 * generic desktop/terminal tiles. Run after editing the JSON:
 * `node scripts/agent-icons.mjs`
 *
 * Shapes come from Simple Icons (CC0) and the Grok mark from grok.com.
 */
import { readFile, mkdir } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { chromium } from "@playwright/test";

const root = new URL("..", import.meta.url);
const data = JSON.parse(await readFile(new URL("scripts/agent-icons.json", root), "utf8"));
const outDir = new URL("src/lib/shell/agent-icons/", root);
await mkdir(outDir, { recursive: true });

const size = 32;
const radius = 7;
const pad = 6;

function paintFor(name, stops) {
  if (stops.length === 1) return { defs: "", fill: stops[0] };
  const id = `tile-${name}`;
  const stopsMarkup = stops
    .map((color, index) => `<stop offset="${index / (stops.length - 1)}" stop-color="${color}"/>`)
    .join("");
  return { defs: `<defs><linearGradient id="${id}" x1="0" y1="0" x2="1" y2="1">${stopsMarkup}</linearGradient></defs>`, fill: `url(#${id})` };
}

function tile(name, paint, content) {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${size} ${size}">${paint.defs}<rect width="${size}" height="${size}" rx="${radius}" fill="${paint.fill}"/><rect x="0.5" y="0.5" width="${size - 1}" height="${size - 1}" rx="${radius - 0.5}" fill="none" stroke="rgba(255,255,255,0.16)"/>${content}</svg>`;
}

function brandTile(name, brand) {
  const paint = paintFor(name, brand.tile);
  const [, , width, height] = brand.viewBox.split(/\s+/).map(Number);
  const box = size - pad * 2;
  const scale = Math.min(box / width, box / height);
  const offsetX = (size - width * scale) / 2;
  const offsetY = (size - height * scale) / 2;
  const paths = brand.paths.map((d) => `<path d="${d}"/>`).join("");
  return tile(name, paint, `<g transform="translate(${offsetX} ${offsetY}) scale(${scale})" fill="${brand.glyph}">${paths}</g>`);
}

function genericTile(kind) {
  const paint = paintFor(`generic-${kind}`, kind === "desktop" ? ["#50607D", "#37445C"] : ["#3F6B57", "#2E5243"]);
  const glyph = kind === "desktop"
    ? '<rect x="8" y="8.5" width="16" height="11" rx="1.6"/><path d="M16 19.5V23M12 23.5h8"/>'
    : '<rect x="7.5" y="7.5" width="17" height="17" rx="3.5"/><path d="m12 13 3.5 3-3.5 3M17.5 19h3.5"/>';
  return tile(`generic-${kind}`, paint, `<g fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${glyph}</g>`);
}

const targets = Object.entries(data.brands).map(([name, brand]) => [name, brandTile(name, brand)]);
targets.push(["generic-desktop", genericTile("desktop")], ["generic-cli", genericTile("cli")]);

const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: size, height: size } });
  for (const [name, svg] of targets) {
    await page.setContent(`<!doctype html><style>html,body{margin:0;background:transparent}svg{display:block}</style>${svg}`);
    await page.screenshot({ path: fileURLToPath(new URL(`${name}.png`, outDir)), omitBackground: true });
  }
} finally {
  await browser.close();
}

console.log(`Rendered ${targets.length} agent icons into src/lib/shell/agent-icons/`);
