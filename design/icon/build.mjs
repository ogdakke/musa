#!/usr/bin/env node
// Renders the signed-off icon config into design/icon/Musa.icon (an Icon Composer document)
// plus flat PNGs, using the same iconkit.js as the playground, in headless Chrome.
//
//   node design/icon/build.mjs design/icon/signoff.json        writes Musa.icon and flat PNGs
//   node design/icon/build.mjs --sheet <dir>                   renders every preset to <dir>
//
// Needs Google Chrome and network access to cdn.jsdelivr.net (the shader library).
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const kit = fs.readFileSync(path.join(here, "playground/iconkit.js"));
const chrome = process.env.CHROME || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";

const args = process.argv.slice(2);
const sheet = args[0] === "--sheet";
const jobs = sheet ? "presets" : JSON.parse(fs.readFileSync(args[0], "utf8"));

const page = `<!DOCTYPE html><meta charset="utf-8"><body><script type="module">
import * as k from "./iconkit.js";
const post = (body) => fetch("/result", { method: "POST", body: JSON.stringify(body) });
try {
  const job = await (await fetch("/job.json")).json();
  const cfgs = job === "presets" ? k.PRESETS : [job];
  const out = {};
  for (const cfg of cfgs) {
    const id = cfg.id || "icon";
    out[id + "/metal.png"] = (await k.renderMetal(cfg)).toDataURL("image/png");
    if (cfg.mode === "plate") {
      const c = document.createElement("canvas"); c.width = c.height = k.SIZE;
      c.getContext("2d").drawImage(await k.renderGlyph(cfg), 0, 0);
      out[id + "/glyph.png"] = c.toDataURL("image/png");
    }
    out[id + "/flat-light.png"] = (await k.renderFlat(cfg, false)).toDataURL("image/png");
    out[id + "/flat-dark.png"] = (await k.renderFlat(cfg, true)).toDataURL("image/png");
    out[id + "/icon.json"] = JSON.stringify(k.iconJSON(cfg), null, 2);
  }
  await post({ ok: true, out });
} catch (e) { await post({ ok: false, error: String(e && e.stack || e) }); }
</script>`;

const result = await new Promise((resolve, reject) => {
  let proc;
  const server = http.createServer((req, res) => {
    if (req.url === "/" || req.url.startsWith("/render")) { res.setHeader("content-type", "text/html"); return res.end(page); }
    if (req.url === "/iconkit.js") { res.setHeader("content-type", "text/javascript"); return res.end(kit); }
    if (req.url === "/job.json") { res.setHeader("content-type", "application/json"); return res.end(JSON.stringify(jobs)); }
    if (req.url === "/result" && req.method === "POST") {
      const chunks = [];
      req.on("data", (c) => chunks.push(c));
      req.on("end", () => { res.end("ok"); server.close(); proc.kill(); resolve(JSON.parse(Buffer.concat(chunks))); });
      return;
    }
    res.statusCode = 404; res.end();
  });
  server.listen(0, "127.0.0.1", () => {
    const { port } = server.address();
    const profile = fs.mkdtempSync(path.join(os.tmpdir(), "musa-icon-"));
    proc = spawn(chrome, ["--headless=new", "--use-angle=swiftshader", "--enable-unsafe-swiftshader",
      "--force-device-scale-factor=1", `--user-data-dir=${profile}`, "--no-first-run",
      "--window-size=1200,1200", `http://127.0.0.1:${port}/render`], { stdio: "ignore" });
    proc.on("exit", (code) => code && reject(new Error(`chrome exited ${code}`)));
    setTimeout(() => { proc.kill(); reject(new Error("timed out after 180 s")); }, 180_000).unref();
  });
});
if (!result.ok) throw new Error(result.error);

const write = (file, data) => {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, data.startsWith("data:") ? Buffer.from(data.split(",")[1], "base64") : data);
};

if (sheet) {
  for (const [name, data] of Object.entries(result.out)) write(path.join(args[1], name), data);
  console.log(`rendered ${Object.keys(result.out).length} files to ${args[1]}`);
} else {
  const icon = path.join(here, "Musa.icon");
  fs.rmSync(icon, { recursive: true, force: true });
  for (const [name, data] of Object.entries(result.out)) {
    const base = name.split("/")[1];
    if (base === "icon.json") write(path.join(icon, "icon.json"), data + "\n");
    else if (base.startsWith("flat-")) write(path.join(here, `Musa-${base.slice(5)}`), data);
    else write(path.join(icon, "Assets", base), data);
  }
  console.log(`wrote ${icon}`);
}
