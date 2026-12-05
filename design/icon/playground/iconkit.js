// Shared by the icon playground (published on claude.ai) and design/icon/build.mjs, so the
// icon that gets signed off is rendered by exactly the same code that builds Musa.icon.
import {
  ShaderMount,
  liquidMetalFragmentShader,
  toProcessedLiquidMetal,
} from "https://cdn.jsdelivr.net/npm/@paper-design/shaders@0.0.82/dist/index.js";

export const SIZE = 1024;

// Glyphs are drawn white on a 1024 canvas centred on 512,512 at roughly 600px across.
// `size` and `y` in a config scale and move them; the Poisson pre-pass turns the
// silhouette into the edge field the liquid metal shader bends its stripes around.
const S = 'stroke="#fff" fill="none" stroke-linecap="round" stroke-linejoin="round"';
export const GLYPHS = {
  bars: {
    name: "Bars",
    svg: `<rect x="242" y="402" width="150" height="372" rx="75" fill="#fff"/>
      <rect x="437" y="250" width="150" height="524" rx="75" fill="#fff"/>
      <rect x="632" y="342" width="150" height="432" rx="75" fill="#fff"/>`,
  },
  m: {
    name: "Monogram",
    svg: `<path d="M282 742V312l230 270 230-270v430" ${S} stroke-width="132"/>`,
  },
  lyre: {
    name: "Lyre",
    svg: `<path d="M318 236c-62 74-86 200-40 316 34 86 116 150 234 150s200-64 234-150c46-116 22-242-40-316" ${S} stroke-width="84"/>
      <path d="M352 352h320" ${S} stroke-width="64"/>
      <path d="M452 352v324M512 352v344M572 352v324" ${S} stroke-width="30"/>
      <rect x="402" y="742" width="220" height="64" rx="32" fill="#fff"/>`,
  },
  disc: {
    name: "Disc",
    svg: `<path fill-rule="evenodd" fill="#fff" d="M512 192a320 320 0 1 1 0 640a320 320 0 1 1 0-640zm0 248a72 72 0 1 0 0 144a72 72 0 1 0 0-144z"/>`,
  },
  note: {
    name: "Note",
    svg: `<ellipse cx="420" cy="704" rx="128" ry="96" transform="rotate(-22 420 704)" fill="#fff"/>
      <path d="M512 708V262c96 18 176 74 196 170" ${S} stroke-width="72"/>`,
  },
  wave: {
    name: "Wave",
    svg: `<path d="M196 512c52-180 106-180 158 0s106 180 158 0 106-180 158 0 106 180 158 0" ${S} stroke-width="104"/>`,
  },
};

// A macOS-like continuous-corner tile, as a superellipse. Used for the plate mask, previews
// and the flat PNG export; the real mask comes from the system once the .icon is compiled.
export function squirclePath(w = SIZE, n = 5, steps = 160) {
  const r = w / 2;
  let d = "";
  for (let i = 0; i <= steps; i++) {
    const t = (i / steps) * Math.PI * 2;
    const c = Math.cos(t), s = Math.sin(t);
    const x = r + r * Math.sign(c) * Math.abs(c) ** (2 / n);
    const y = r + r * Math.sign(s) * Math.abs(s) ** (2 / n);
    const p = w < 16 ? 5 : 2;
    d += (i ? "L" : "M") + x.toFixed(p) + " " + y.toFixed(p);
  }
  return d + "Z";
}

export function glyphSVG(cfg) {
  const g = GLYPHS[cfg.glyph] || GLYPHS.bars;
  const s = cfg.size, dy = cfg.y * SIZE;
  const body = `<g transform="translate(512 ${512 + dy}) scale(${s}) translate(-512 -512)">${g.svg}</g>`;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${SIZE}" height="${SIZE}" viewBox="0 0 ${SIZE} ${SIZE}">${body}</svg>`;
}

export function plateSVG() {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${SIZE}" height="${SIZE}" viewBox="0 0 ${SIZE} ${SIZE}"><path fill="#fff" d="${squirclePath()}"/></svg>`;
}

function loadImage(src) {
  return new Promise((res, rej) => {
    const img = new Image();
    img.onload = () => res(img);
    img.onerror = () => rej(new Error("image failed to load"));
    img.src = src;
  });
}

// SVG -> 1024 PNG blob. The library would upscale an SVG to 4096 before solving.
export async function rasterize(svg, size = SIZE) {
  const url = URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }));
  try {
    const img = await loadImage(url);
    const c = document.createElement("canvas");
    c.width = c.height = size;
    c.getContext("2d").drawImage(img, 0, 0, size, size);
    return await new Promise((r) => c.toBlob(r, "image/png"));
  } finally {
    URL.revokeObjectURL(url);
  }
}

const maskCache = new Map();
// The metal's silhouette: the glyph, or in plate mode the whole tile.
export function metalMask(cfg) {
  const svg = cfg.mode === "plate" ? plateSVG() : glyphSVG(cfg);
  if (!maskCache.has(svg)) {
    maskCache.set(svg, (async () => {
      const png = await rasterize(svg);
      const url = URL.createObjectURL(png);
      const { pngBlob } = await toProcessedLiquidMetal(url);
      URL.revokeObjectURL(url);
      const img = await loadImage(URL.createObjectURL(pngBlob));
      await img.decode();
      return img;
    })());
  }
  return maskCache.get(svg);
}

export function hexRGBA(hex, a = 1) {
  const n = parseInt(hex.replace("#", ""), 16);
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255, a];
}

function uniforms(cfg, img) {
  const m = cfg.metal;
  return {
    u_image: img, u_isImage: true, u_shape: 0,
    u_colorBack: [0, 0, 0, 0],
    u_colorTint: hexRGBA(m.tint, m.tintAmount),
    u_repetition: m.repetition, u_softness: m.softness,
    u_shiftRed: m.shiftRed, u_shiftBlue: m.shiftBlue,
    u_distortion: m.distortion, u_contour: m.contour, u_angle: m.angle,
    u_fit: 1, u_scale: 1, u_rotation: 0, u_offsetX: 0, u_offsetY: 0,
    u_originX: 0.5, u_originY: 0.5, u_worldWidth: 0, u_worldHeight: 0,
  };
}

const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));

// A live liquid metal render of one config inside `el` (which sets its size).
export class MetalView {
  constructor(el, { ratio = 2 } = {}) {
    this.el = el; this.ratio = ratio; this.mount = null; this.token = 0; this.playing = false;
  }
  async set(cfg) {
    const token = ++this.token;
    const img = await metalMask(cfg);
    if (token !== this.token) return false;
    const u = uniforms(cfg, img);
    const ms = cfg.metal.frame * 1000;
    if (!this.mount) {
      this.mount = new ShaderMount(this.el, liquidMetalFragmentShader, u,
        { preserveDrawingBuffer: true, premultipliedAlpha: true, alpha: true },
        this.playing ? 1 : 0, ms, this.ratio, 4096 * 4096, ["u_image"]);
    } else {
      this.mount.setUniforms(u);
      if (!this.playing) this.mount.setFrame(ms);
    }
    return true;
  }
  play(on) {
    this.playing = on;
    this.mount?.setSpeed(on ? 1 : 0);
  }
  frameSeconds() { return (this.mount?.getCurrentFrame() ?? 0) / 1000; }
  get canvas() { return this.el.querySelector("canvas"); }
  // The current render, resampled to a square `size` canvas.
  async snapshot(size = SIZE) {
    await frames();
    const out = document.createElement("canvas");
    out.width = out.height = size;
    if (this.canvas) out.getContext("2d").drawImage(this.canvas, 0, 0, size, size);
    return out;
  }
  dispose() { this.mount?.dispose(); this.mount = null; }
}

// Renders the metal layer of `cfg` at 1024 off screen, at its chosen frame.
export async function renderMetal(cfg) {
  const host = document.createElement("div");
  host.style.cssText = `position:fixed;left:0;top:0;width:${SIZE / 2}px;height:${SIZE / 2}px;opacity:0;pointer-events:none;z-index:-1`;
  document.body.append(host);
  const v = new MetalView(host, { ratio: 2 });
  await v.set(cfg);
  const c = await v.snapshot(SIZE);
  v.dispose(); host.remove();
  return c;
}

// The glyph as a flat white layer (plate mode), for the system to fill per appearance.
export async function renderGlyph(cfg) {
  return loadImage(URL.createObjectURL(await rasterize(glyphSVG(cfg))));
}

// A flat 1024 PNG of the default (or dark) appearance, for sharing and the .icns fallback.
export async function renderFlat(cfg, dark = false) {
  const c = document.createElement("canvas");
  c.width = c.height = SIZE;
  const x = c.getContext("2d");
  x.save();
  x.clip(new Path2D(squirclePath()));
  const bg = dark ? cfg.tile.dark : cfg.tile.light;
  const g = x.createLinearGradient(0, 0, 0, SIZE);
  g.addColorStop(0, bg[0]); g.addColorStop(1, bg[1]);
  x.fillStyle = g; x.fillRect(0, 0, SIZE, SIZE);
  x.drawImage(await renderMetal(cfg), 0, 0);
  if (cfg.mode === "plate") {
    const gl = document.createElement("canvas");
    gl.width = gl.height = SIZE;
    const gx = gl.getContext("2d");
    gx.drawImage(await renderGlyph(cfg), 0, 0);
    gx.globalCompositeOperation = "source-in";
    gx.fillStyle = dark ? cfg.ink.dark : cfg.ink.light;
    gx.fillRect(0, 0, SIZE, SIZE);
    x.drawImage(gl, 0, 0);
  }
  x.restore();
  return c;
}

// Icon Composer colour strings.
function ic(hex) {
  const [r, g, b] = hexRGBA(hex);
  return `extended-srgb:${r.toFixed(5)},${g.toFixed(5)},${b.toFixed(5)},1.00000`;
}

// The Icon Composer document (Musa.icon/icon.json) for a config. Liquid Glass, dark,
// clear and tinted appearances all come from this: the system lights the glass layers,
// swaps the dark fill, and derives clear and tinted from the layers' luminance.
export function iconJSON(cfg) {
  const fill = (pair) => ({ "linear-gradient": [ic(pair[0]), ic(pair[1])] });
  const glass = cfg.glass;
  const group = (layers) => ({
    layers,
    shadow: { kind: glass.shadow, opacity: 0.5 },
    specular: glass.specular,
    translucency: { enabled: glass.translucency > 0, value: glass.translucency },
  });
  const groups = [];
  if (cfg.mode === "plate") {
    groups.push(group([{
      "image-name": "glyph.png", name: "glyph", glass: glass.glyph,
      "fill-specializations": [
        { value: { solid: ic(cfg.ink.light) } },
        { appearance: "dark", value: { solid: ic(cfg.ink.dark) } },
      ],
    }]));
    groups.push({ layers: [{ "image-name": "metal.png", name: "metal", glass: false }], shadow: { kind: "none", opacity: 0 }, translucency: { enabled: false, value: 0 } });
  } else {
    groups.push(group([{ "image-name": "metal.png", name: "metal", glass: glass.glyph }]));
  }
  return {
    "fill-specializations": [
      { value: fill(cfg.tile.light) },
      { appearance: "dark", value: fill(cfg.tile.dark) },
    ],
    groups,
    "supported-platforms": { squares: ["macOS"] },
  };
}

// Starting points. Each is a complete config; the playground saves tweaks per variation.
const metal = (o = {}) => ({
  frame: 4, repetition: 2, softness: 0.1, distortion: 0.07, contour: 0.4, angle: 70,
  shiftRed: 0.3, shiftBlue: 0.3, tint: "#ffffff", tintAmount: 0, ...o,
});
const glassDefaults = { glyph: true, specular: true, shadow: "neutral", translucency: 0 };
export const PRESETS = [
  { id: "crimson-bars", name: "Crimson Bars", mode: "glyph", glyph: "bars", size: 0.98, y: 0,
    tile: { light: ["#f2405c", "#b30a28"], dark: ["#4a0812", "#160205"] },
    ink: { light: "#ffffff", dark: "#ffffff" }, metal: metal({ repetition: 2.4, angle: 80 }), glass: glassDefaults },
  { id: "graphite-m", name: "Graphite M", mode: "glyph", glyph: "m", size: 1.0, y: 0,
    tile: { light: ["#f4f4f6", "#cfcfd4"], dark: ["#2e2e31", "#0c0c0d"] },
    ink: { light: "#ffffff", dark: "#ffffff" }, metal: metal({ repetition: 3, contour: 0.55, tint: "#e01a3c", tintAmount: 0.12 }), glass: glassDefaults },
  { id: "lyre", name: "Muse Lyre", mode: "glyph", glyph: "lyre", size: 1.04, y: -0.01,
    tile: { light: ["#e8263f", "#8e0a1f"], dark: ["#3a0610", "#0e0104"] },
    ink: { light: "#ffffff", dark: "#ffffff" }, metal: metal({ repetition: 2, softness: 0.2, angle: 60 }), glass: glassDefaults },
  { id: "metal-plate", name: "Metal Plate", mode: "plate", glyph: "bars", size: 0.62, y: 0,
    tile: { light: ["#d9d9de", "#9a9aa2"], dark: ["#3a3a3e", "#111113"] },
    ink: { light: "#e01a3c", dark: "#ff3b55" }, metal: metal({ repetition: 1.4, distortion: 0.08, contour: 0.25, angle: 100, shiftRed: 0.1, shiftBlue: 0.15, softness: 0.3 }),
    glass: { ...glassDefaults, translucency: 0.2 } },
  { id: "vinyl", name: "Vinyl", mode: "glyph", glyph: "disc", size: 1.02, y: 0,
    tile: { light: ["#3a3a3e", "#141416"], dark: ["#1c1c1e", "#000000"] },
    ink: { light: "#ffffff", dark: "#ffffff" }, metal: metal({ repetition: 4, contour: 0.7, distortion: 0.1 }), glass: glassDefaults },
  { id: "note", name: "Quicksilver Note", mode: "glyph", glyph: "note", size: 1.06, y: 0,
    tile: { light: ["#ffffff", "#e4e4e8"], dark: ["#2a2a2d", "#09090a"] },
    ink: { light: "#ffffff", dark: "#ffffff" }, metal: metal({ repetition: 2.6, shiftRed: 0.5, shiftBlue: 0.5, tint: "#e01a3c", tintAmount: 0.08 }), glass: glassDefaults },
  { id: "wave", name: "Liquid Wave", mode: "glyph", glyph: "wave", size: 1.0, y: 0,
    tile: { light: ["#1f1f24", "#050507"], dark: ["#141417", "#000000"] },
    ink: { light: "#ffffff", dark: "#ffffff" }, metal: metal({ repetition: 3.2, distortion: 0.18, contour: 0.5, angle: 40 }), glass: glassDefaults },
];

export const clone = (o) => JSON.parse(JSON.stringify(o));
