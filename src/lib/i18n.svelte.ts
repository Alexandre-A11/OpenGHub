/**
 * Interface language. Strings are written in English in the components and
 * wrapped in `t()`, which looks them up in the active language's table and
 * falls back to the English text, so an untranslated string still reads.
 * Text that comes from data (effect names, presets) goes through `t()` too.
 *
 * `{name}` placeholders are filled from `vars`:
 * `t("{n} keys changed", { n: 3 })`.
 *
 * The choice is kept in this browser's storage: "auto" follows the system.
 */
import ptBR from "./locales/pt-BR.json";

export type Language = "auto" | "en" | "pt-BR";

const TABLES: Record<string, Record<string, string>> = { "pt-BR": ptBR };
const KEY = "openghub.language";

function stored(): Language {
  if (typeof localStorage === "undefined") return "auto";
  const v = localStorage.getItem(KEY);
  return v === "en" || v === "pt-BR" ? v : "auto";
}

function resolve(choice: Language): string {
  if (choice !== "auto") return choice;
  const sys = typeof navigator !== "undefined" ? navigator.language : "en";
  return sys.toLowerCase().startsWith("pt") ? "pt-BR" : "en";
}

let choice = $state<Language>(stored());
const active = $derived(resolve(choice));

export const i18n = {
  get choice() {
    return choice;
  },
  set choice(v: Language) {
    choice = v;
    if (typeof localStorage !== "undefined") localStorage.setItem(KEY, v);
    if (typeof document !== "undefined") document.documentElement.lang = resolve(v);
  },
  /** The language in use, after "auto" is resolved. */
  get active() {
    return active;
  },
};

if (typeof document !== "undefined") document.documentElement.lang = resolve(stored());

/** `text` in the interface language. */
export function t(text: string, vars?: Record<string, string | number>): string {
  const out = TABLES[active]?.[text] ?? text;
  return vars ? out.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? String(vars[k]) : m)) : out;
}
