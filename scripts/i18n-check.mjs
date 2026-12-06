#!/usr/bin/env node
/**
 * Lists the interface strings that have no entry in a language table.
 *
 *   node scripts/i18n-check.mjs            # pt-BR, strings passed to t("…")
 *   node scripts/i18n-check.mjs --all      # also labels kept in data (name:, label:, …)
 *   node scripts/i18n-check.mjs --unused   # entries no longer found in the code
 *
 * Strings are the English text itself (see src/lib/i18n.svelte.ts). Exits 1
 * when something is missing, so it can run in CI.
 */
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const root = new URL("..", import.meta.url).pathname;
const table = JSON.parse(readFileSync(join(root, "src/lib/locales/pt-BR.json"), "utf8"));
const all = process.argv.includes("--all");
const unused = process.argv.includes("--unused");

function files(dir) {
  return readdirSync(dir).flatMap((f) => {
    const p = join(dir, f);
    if (statSync(p).isDirectory()) return files(p);
    return /\.(svelte|ts)$/.test(f) && !/mock\.ts$|types\.ts$/.test(f) ? [p] : [];
  });
}

const str = String.raw`"((?:[^"\\]|\\.)*)"`;
const found = new Set();
for (const f of files(join(root, "src"))) {
  const src = readFileSync(f, "utf8");
  // t("…"), and both arms of t(cond ? "…" : "…")
  for (const m of src.matchAll(new RegExp(String.raw`\bt\(\s*` + str, "g"))) found.add(m[1]);
  for (const m of src.matchAll(new RegExp(String.raw`\bt\([^()"]*\?\s*` + str + String.raw`\s*:\s*` + str, "g"))) {
    found.add(m[1]);
    found.add(m[2]);
  }
  if (all) {
    for (const m of src.matchAll(new RegExp(String.raw`\b(?:label|name|title|blurb|hint)\s*:\s*` + str, "g"))) found.add(m[1]);
    for (const m of src.matchAll(new RegExp(String.raw`\[\s*"[\w-]+"\s*,\s*` + str + String.raw`\s*\]`, "g"))) found.add(m[1]);
  }
}
const unescape = (s) => JSON.parse(`"${s}"`);
const keys = [...found].map(unescape).filter((s) => /[A-Za-z]{2,}/.test(s));

if (unused) {
  const used = new Set(keys);
  const stale = Object.keys(table).filter((k) => !used.has(k));
  console.log(stale.join("\n"));
  process.exit(0);
}
const missing = keys.filter((k) => !(k in table)).sort();
if (missing.length) {
  console.log(JSON.stringify(Object.fromEntries(missing.map((k) => [k, ""])), null, 2));
  console.error(`${missing.length} string(s) without a pt-BR entry`);
  process.exit(1);
}
console.error("pt-BR: every string has an entry");
