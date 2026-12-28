import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { THEMES } from "./themes";

type Mode = "history" | "emoji" | "symbols" | "snippets";
type Scope = "history" | "emoji" | "symbols";
type Module = { enabled: boolean; hotkey: string };
type ListKey = "apps" | "titles" | "words";
type Preset = { id: string; name: string; base: string; css: string };
type View = {
  persist: boolean;
  db_path: string;
  max_items: number;
  max_text_kb: number;
  max_ram_mb: number;
  screenshot_dir: string | null;
  encrypted: boolean;
  unlocked: boolean;
  close_after: { text: boolean; image: boolean; emoji: boolean; symbol: boolean };
  modules: Record<string, Module>;
  ui: {
    start: Record<string, string>;
    wheel_chips: boolean;
    theme: string;
    custom_css: string;
    presets: Preset[];
    no_focus: boolean;
    start_on_switch: boolean;
  };
  privacy: Record<ListKey, string[]> & { auto_delete_days: number | null };
  paused_until: number | null;
  paused_forever: boolean;
  first_run_done: boolean;
};
type Item = { id: number; kind: string; content: string; fav: boolean; fav_cat: string | null };
type Entry = { c: string; n: string; k: string; g: string };
type CatGroup = { id: string; label: string; icon: string };
type Catalog = {
  emoji: Entry[];
  symbols: Entry[];
  emoji_groups: CatGroup[];
  symbol_groups: CatGroup[];
};
/** sn = název, sk = klíčová slova + skupina (obojí bez diakritiky, malými písmeny) */
type Searchable = Entry & { sn: string; sk: string };
type FavCat = { id: string; name: string };
type FavCats = { history: FavCat[]; emoji: FavCat[]; symbols: FavCat[] };
type FavChar = { c: string; cat: string | null };
type Snippet = { id: number; abbr: string; content: string };
type Chip = { id: string; label: string; title: string };
type Row = {
  el: HTMLLIElement;
  act: () => void;
  del?: () => void;
  delFile?: () => void;
  fav?: () => void;
};
type FavEntry = { key: string; cat: string | null; row: Row };
type Drag = { kind: "item"; key: string } | { kind: "cat"; id: string };
type KbApi = {
  getLayoutMap(): Promise<Map<string, string>>;
  addEventListener(type: string, fn: () => void): void;
};
type NavKey = { key: string; ctrl: boolean; shift: boolean; text: string | null };
type WithRecovery = { view: View; recovery_key: string };
type UiPrefs = { start: Record<string, string>; wheel_chips: boolean; no_focus: boolean; start_on_switch: boolean };

const UNCAT = "_uncat";
const PAGE = 10;
const PICK_PAGE = 120;
const MAX_HL_CHARS = 2000;
const MODES: Mode[] = ["history", "emoji", "symbols", "snippets"];
const MODULE_NAMES: Record<Mode, string> = {
  history: "Historie",
  emoji: "Emoji",
  symbols: "Znaky",
  snippets: "Zkratky",
};
const PLACEHOLDERS: Record<Mode, string> = {
  history: "Hledat v historii…",
  emoji: "Hledat emoji (česky i anglicky)…",
  symbols: "Hledat znak (např. uvozovky)…",
  snippets: "Hledat zkratku…",
};
const HIST_CHIPS: Chip[] = [
  { id: "all", label: "Vše", title: "Všechny položky" },
  { id: "text", label: "Text", title: "Jen text" },
  { id: "image", label: "Obrázky", title: "Jen obrázky" },
  { id: "fav", label: "★ Oblíbené", title: "Oblíbené" },
];
const CLEAR_LABEL = "Smazat historii (kromě oblíbených)";
const MOD_CODES = new Set([
  "ControlLeft", "ControlRight", "ShiftLeft", "ShiftRight",
  "AltLeft", "AltRight", "MetaLeft", "MetaRight",
]);
const KEY_NAMES: Record<string, string> = {
  Period: ".", Comma: ",", Slash: "/", Backslash: "\\", Semicolon: ";", Quote: "'",
  Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]", Backquote: "`", Super: "Win",
};

const $ = <T extends HTMLElement>(sel: string): T => {
  const el = document.querySelector<T>(sel);
  if (!el) throw new Error(`V index.html chybí ${sel}`);
  return el;
};

const bar = $<HTMLElement>(".bar");
const tabs = $<HTMLElement>(".tabs");
const subtabs = $<HTMLElement>(".subtabs");
const tabBtns = document.querySelectorAll<HTMLButtonElement>(".tab");
const search = $<HTMLInputElement>(".search");
const pauseBtn = $<HTMLButtonElement>("#pause-btn");
const pauseBanner = $<HTMLElement>(".pause-banner");
const pauseBannerText = $<HTMLElement>("#pause-banner-text");
const pauseBannerBtn = $<HTMLButtonElement>("#pause-banner-btn");
const list = $<HTMLUListElement>(".list");
const lockEl = $<HTMLElement>(".lock");
const lockPw = $<HTMLInputElement>("#lock-pw");
const unlockBtn = $<HTMLButtonElement>("#unlock");
const settingsBtn = $<HTMLButtonElement>("#settings-btn");
const settingsEl = $<HTMLElement>(".settings");
const menuEl = $<HTMLElement>(".s-menu");
const pageEls = document.querySelectorAll<HTMLElement>(".s-page");
const autostartEl = $<HTMLInputElement>("#autostart");
const wheelEl = $<HTMLInputElement>("#wheel-chips");
const closeEls = {
  text: $<HTMLInputElement>("#close-text"),
  image: $<HTMLInputElement>("#close-image"),
  emoji: $<HTMLInputElement>("#close-emoji"),
  symbol: $<HTMLInputElement>("#close-symbol"),
};
const modulesEl = $<HTMLElement>("#modules-list");
const persistEl = $<HTMLInputElement>("#persist");
const pathEl = $<HTMLElement>("#path");
const chooseBtn = $<HTMLButtonElement>("#choose-path");
const maxItemsEl = $<HTMLInputElement>("#max-items");
const maxKbEl = $<HTMLInputElement>("#max-kb");
const maxRamEl = $<HTMLInputElement>("#max-ram");
const saveLimitsBtn = $<HTMLButtonElement>("#save-limits");
const shotDirEl = $<HTMLElement>("#shot-dir");
const chooseShotBtn = $<HTMLButtonElement>("#choose-shot");
const pauseState = $<HTMLElement>("#pause-state");
const pauseFor = $<HTMLSelectElement>("#pause-for");
const pauseGo = $<HTMLButtonElement>("#pause-go");
const pauseOff = $<HTMLButtonElement>("#pause-off");
const ignHosts: Record<ListKey, HTMLElement> = {
  apps: $<HTMLElement>("#ign-apps"),
  titles: $<HTMLElement>("#ign-titles"),
  words: $<HTMLElement>("#ign-words"),
};
const autoDeleteEl = $<HTMLSelectElement>("#auto-delete");
const pwSection = $<HTMLElement>("#pw-section");
const pwNoPersist = $<HTMLElement>("#pw-nopersist");
const pwOff = $<HTMLElement>("#pw-off");
const pwOn = $<HTMLElement>("#pw-on");
const pwNew = $<HTMLInputElement>("#pw-new");
const pwEnable = $<HTMLButtonElement>("#pw-enable");
const pwLock = $<HTMLButtonElement>("#pw-lock");
const pwCurrent = $<HTMLInputElement>("#pw-current");
const pwDisable = $<HTMLButtonElement>("#pw-disable");
const clearBtn = $<HTMLButtonElement>("#clear");
const statusEl = $<HTMLElement>("#status");
const themeSel = $<HTMLSelectElement>("#theme-sel");
const customCssEl = $<HTMLTextAreaElement>("#custom-css");
const themeSave = $<HTMLButtonElement>("#theme-save");
const themeDiscard = $<HTMLButtonElement>("#theme-discard");
const builtinBox = $<HTMLElement>("#builtin-box");
const presetBox = $<HTMLElement>("#preset-box");
const presetName = $<HTMLInputElement>("#preset-name");
const presetBase = $<HTMLSelectElement>("#preset-base");
const presetNew = $<HTMLButtonElement>("#preset-new");
const presetCopy = $<HTMLButtonElement>("#preset-copy");
const presetDel = $<HTMLButtonElement>("#preset-del");
const openEditor = $<HTMLButtonElement>("#open-editor");
openEditor.addEventListener("click", () => {
  invoke("open_editor").catch(showError);
});
const kbdHint = $<HTMLElement>("#kbd-hint");
const wizardEl = $<HTMLElement>(".wizard");
const wz = {
  history: $<HTMLInputElement>("#wz-history"),
  emoji: $<HTMLInputElement>("#wz-emoji"),
  symbols: $<HTMLInputElement>("#wz-symbols"),
  snippets: $<HTMLInputElement>("#wz-snippets"),
  autostart: $<HTMLInputElement>("#wz-autostart"),
};
const wzGo = $<HTMLButtonElement>("#wz-go");
const noFocusEl = $<HTMLInputElement>("#no-focus");
const startOnSwitchEl = $<HTMLInputElement>("#start-on-switch");
const recoveryShow = $<HTMLElement>("#recovery-show");
const recoveryKeyEl = $<HTMLElement>("#recovery-key");
const recoveryCopy = $<HTMLButtonElement>("#recovery-copy");
const recoveryOk = $<HTMLButtonElement>("#recovery-ok");
const pwRecovery = $<HTMLButtonElement>("#pw-recovery");
const forgotBtn = $<HTMLButtonElement>("#forgot");
const recoverBox = $<HTMLElement>("#recover-box");
const recKey = $<HTMLInputElement>("#rec-key");
const recNew = $<HTMLInputElement>("#rec-new");
const recGo = $<HTMLButtonElement>("#rec-go");

let view: View | null = null;
let mode: Mode = "history";
let settingsOpen = false;
let settingsPage: string | null = null;
let items: Item[] = [];
let hasMore = false;
let rows: Row[] = [];
let selected = 0;
let loadSeq = 0;
let histFilter = "all";
let emojiCat = "recent";
let symbolCat = "recent";
let catalog: { emoji: Searchable[]; symbols: Searchable[] } | null = null;
let groups: { emoji: CatGroup[]; symbols: CatGroup[] } = { emoji: [], symbols: [] };
let labels = new Map<string, string>();
let recent: string[] = [];
let favorites: FavChar[] = [];
let favCats: FavCats = { history: [], emoji: [], symbols: [] };
let snippets: Snippet[] = [];
let snippetEditing: number | "new" | null = null;
let pickLimit = PICK_PAGE;
let drag: Drag | null = null;
let layoutMap: Map<string, string> | null = null;
let capture = false;
let catalogRequested = false;
const ensureCatalog = () => {
  if (catalogRequested) return;
  if (!enabledModes().some((m) => m === "emoji" || m === "symbols")) return;
  catalogRequested = true;
  void loadCatalog();
};

const isLocked = () => view !== null && view.encrypted && !view.unlocked;
const asMode = (s: string): Mode =>
  s === "emoji" || s === "symbols" || s === "snippets" ? s : "history";
const norm = (s: string) => s.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");
const queryWords = () => norm(search.value.trim()).split(/\s+/).filter(Boolean);
const enabledModes = (): Mode[] => MODES.filter((m) => view?.modules[m]?.enabled !== false);

const showError = (e: unknown) => {
  console.error(e);
  statusEl.textContent = String(e);
  statusEl.hidden = false;
};
const clearError = () => {
  statusEl.hidden = true;
};

window.addEventListener("error", (ev) => showError(ev.error ?? ev.message));
window.addEventListener("unhandledrejection", (ev) => showError(ev.reason));

const hidePopup = () => {
  invoke("hide_popup").catch(showError);
};

const setupNeeded = () => view !== null && !view.first_run_done;

const focusActive = () => {
  if (isLocked()) lockPw.focus();
  else if (!settingsOpen && !setupNeeded()) search.focus();
};

const applyMode = () => {
  const locked = isLocked();
  const setup = setupNeeded();
  const off = locked || setup;
  lockEl.hidden = !locked || setup;
  wizardEl.hidden = !setup;
  kbdHint.hidden = !capture || off;
  bar.hidden = off;
  pauseBanner.hidden = off || settingsOpen || !pauseText();
  tabs.hidden = off || settingsOpen;
  subtabs.hidden = off || settingsOpen || mode === "snippets";
  settingsEl.hidden = off || !settingsOpen;
  list.hidden = off || settingsOpen;
  focusActive();
};

// ---------- hledání: relevance a zvýraznění ----------

const editLe = (a: string, b: string, max: number): number | null => {
  if (Math.abs(a.length - b.length) > max) return null;
  let prev = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 1; i <= a.length; i++) {
    const cur = [i];
    let rowMin = i;
    for (let j = 1; j <= b.length; j++) {
      const v = Math.min(
        (prev[j] ?? 0) + 1,
        (cur[j - 1] ?? 0) + 1,
        (prev[j - 1] ?? 0) + (a[i - 1] === b[j - 1] ? 0 : 1),
      );
      cur.push(v);
      if (v < rowMin) rowMin = v;
    }
    if (rowMin > max) return null;
    prev = cur;
  }
  const d = prev[b.length] ?? max + 1;
  return d <= max ? d : null;
};

/**
 * Relevance (0 = nevyhovuje): 1000 přesná shoda, 900 začátek, 800/700 obsahuje frázi,
 * 600 všechna slova, 400 a méně podobná slova (překlepy).
 */
const scoreText = (hay: string, q: string, words: string[]): number => {
  if (hay === q) return 1000;
  if (hay.startsWith(q)) return 900;
  const pos = hay.indexOf(q);
  if (pos >= 0) {
    const boundary = pos === 0 || !/[\p{L}\p{N}]/u.test(hay[pos - 1] ?? "");
    return (boundary ? 800 : 700) - Math.min(pos, 100);
  }
  if (words.length > 1 && words.every((w) => hay.includes(w))) return 600;

  const tokens = hay.split(/[^\p{L}\p{N}]+/u).filter(Boolean).slice(0, 500);
  let total = 0;
  for (const w of words) {
    if (hay.includes(w)) continue;
    const len = [...w].length;
    if (len < 4) return 0; // krátká slova bez překlepů
    const max = len >= 8 ? 2 : 1;
    let best = Infinity;
    for (const t of tokens) {
      const d = editLe(w, t, max);
      if (d !== null && d < best) best = d;
    }
    if (best === Infinity) return 0;
    total += best;
  }
  return Math.max(400 - 50 * total, 100);
};

/** Hlavní pole má přednost, vedlejší (klíčová slova, obsah) je o něco níž. */
const scorePair = (primary: string, secondary: string, q: string, words: string[]) => {
  const a = scoreText(primary, q, words);
  const b = scoreText(secondary, q, words);
  return Math.max(a, b > 0 ? Math.max(b - 150, 1) : 0);
};

/** Zapíše text a zvýrazní hledaná slova (bez ohledu na velikost písmen a diakritiku). */
const setHighlighted = (el: HTMLElement, text: string, words: string[], excerpt = false) => {
  if (words.length === 0) {
    el.textContent = text;
    return;
  }
  const src = text.slice(0, MAX_HL_CHARS);
  let flat = "";
  const map: number[] = [];
  let idx = 0;
  for (const ch of src) {
    const n = norm(ch);
    for (let k = 0; k < n.length; k++) map.push(idx);
    flat += n;
    idx += ch.length;
  }
  const ranges: [number, number][] = [];
  for (const w of words) {
    let p = flat.indexOf(w);
    while (p >= 0) {
      const start = map[p] ?? 0;
      const end = Math.max(map[p + w.length] ?? src.length, start + 1);
      ranges.push([start, end]);
      p = flat.indexOf(w, p + w.length);
    }
  }
  if (ranges.length === 0) {
    el.textContent = text;
    return;
  }
  ranges.sort((a, b) => a[0] - b[0]);
  const merged: [number, number][] = [];
  for (const r of ranges) {
    const last = merged[merged.length - 1];
    if (last && r[0] <= last[1]) last[1] = Math.max(last[1], r[1]);
    else merged.push([r[0], r[1]]);
  }

  const frag = document.createDocumentFragment();
  const first = merged[0];
  let pos = 0;
  if (excerpt && first && first[0] > 30) {
    pos = first[0] - 15;
    frag.append("…");
  }
  for (const [s, e] of merged) {
    if (s > pos) frag.append(src.slice(pos, s));
    const mk = document.createElement("mark");
    mk.textContent = src.slice(s, e);
    frag.append(mk);
    pos = e;
  }
  frag.append(src.slice(pos) + (text.length > src.length ? "…" : ""));
  el.replaceChildren(frag);
};

// ---------- výběr šipkami ----------

const paintSelection = (scroll: boolean) => {
  rows.forEach((r, i) => r.el.classList.toggle("selected", i === selected));
  if (scroll) rows[selected]?.el.scrollIntoView({ block: "nearest" });
};

const select = (i: number, scroll = true) => {
  if (rows.length === 0) return;
  selected = Math.max(0, Math.min(i, rows.length - 1));
  paintSelection(scroll);
};

/** Nahoru/dolů podle skutečného rozložení (funguje v seznamu, mřížce i mezi sekcemi). */
const moveVert = (dir: 1 | -1) => {
  const cur = rows[selected]?.el;
  if (!cur) return;
  const c = cur.getBoundingClientRect();
  let best = -1;
  let bestScore = Infinity;
  rows.forEach((r, i) => {
    if (i === selected) return;
    const b = r.el.getBoundingClientRect();
    const dy = dir === 1 ? b.top - c.top : c.top - b.top;
    if (dy < c.height / 2) return; // musí být o řádek jinde
    const dx = Math.abs(b.left + b.width / 2 - (c.left + c.width / 2));
    const score = dy * 1000 + dx;
    if (score < bestScore) {
      bestScore = score;
      best = i;
    }
  });
  if (best >= 0) select(best);
};

const mountRows = (nodes?: HTMLElement[]) => {
  rows.forEach((r, i) => {
    r.el.addEventListener("click", r.act);
    r.el.addEventListener("mousemove", () => select(i, false));
    // střední tlačítko = oblíbené (a žádné automatické rolování)
    r.el.addEventListener("mousedown", (ev) => {
      if (ev.button === 1) ev.preventDefault();
    });
    r.el.addEventListener("auxclick", (ev) => {
      if (ev.button === 1) {
        ev.preventDefault();
        r.fav?.();
      }
    });
  });
  selected = Math.min(selected, Math.max(rows.length - 1, 0));
  list.replaceChildren(...(nodes ?? rows.map((r) => r.el)));
  paintSelection(false);
};

const moreRow = (act: () => void): Row => {
  const el = document.createElement("li");
  el.className = "item more";
  el.textContent = "Načíst další…";
  return { el, act };
};

const emptyRow = (text: string): Row => {
  const el = document.createElement("li");
  el.className = "item empty";
  el.textContent = text;
  return { el, act: () => {} };
};

const rerender = () => {
  if (mode === "history") render();
  else if (mode === "snippets") renderSnippets();
  else renderPicker();
};

// ---------- drobné pomůcky ----------

const actionBtn = (cls: string, text: string, title: string, fn: () => void) => {
  const b = document.createElement("button");
  b.className = cls;
  b.textContent = text;
  b.title = title;
  b.addEventListener("click", (ev) => {
    ev.stopPropagation();
    fn();
  });
  return b;
};

/** Tlačítko, které je potřeba zmáčknout dvakrát do 3 sekund. */
const confirmClick = (btn: HTMLButtonElement, action: () => void) => {
  let timer: number | undefined;
  const label = btn.textContent;
  btn.addEventListener("click", (ev) => {
    ev.stopPropagation();
    if (timer === undefined) {
      btn.textContent = "Opravdu?";
      timer = window.setTimeout(() => {
        btn.textContent = label;
        timer = undefined;
      }, 3000);
    } else {
      window.clearTimeout(timer);
      timer = undefined;
      btn.textContent = label;
      action();
    }
  });
};

/** Nahradí obsah prvku vstupním polem; Enter potvrdí, Esc nebo opuštění zruší. */
const inlineEdit = (
  host: HTMLElement,
  initial: string,
  placeholder: string,
  onCommit: (v: string) => void,
) => {
  const input = document.createElement("input");
  input.type = "text";
  input.className = "inline-input";
  input.value = initial;
  input.placeholder = placeholder;
  input.maxLength = 40;
  let done = false;
  const finish = (commit: boolean) => {
    if (done) return;
    done = true;
    const v = input.value.trim();
    if (commit && v) onCommit(v);
    else rerender();
  };
  input.addEventListener("keydown", (ev) => {
    ev.stopPropagation();
    if (ev.key === "Enter") {
      ev.preventDefault();
      finish(true);
    } else if (ev.key === "Escape") {
      ev.preventDefault();
      finish(false);
    }
  });
  input.addEventListener("blur", () => finish(false));
  host.replaceChildren(input);
  input.focus();
  input.select();
};

// ---------- podkategorie (chips) ----------

const chipsFor = (m: Mode): Chip[] => {
  if (m === "history") return HIST_CHIPS;
  if (m === "snippets") return [];
  const gs = m === "emoji" ? groups.emoji : groups.symbols;
  return [
    { id: "recent", label: "🕘", title: "Poslední" },
    { id: "fav", label: "⭐", title: "Oblíbené" },
    ...gs.map((g) => ({ id: g.id, label: g.icon, title: g.label })),
  ];
};

const currentChip = () =>
  mode === "history" ? histFilter : mode === "emoji" ? emojiCat : symbolCat;

const setChipVar = (m: Mode, id: string) => {
  if (m === "history") histFilter = id;
  else if (m === "emoji") emojiCat = id;
  else if (m === "symbols") symbolCat = id;
};

const renderChips = () => {
  subtabs.replaceChildren(
    ...chipsFor(mode).map((c) => {
      const b = document.createElement("button");
      b.className = c.id === currentChip() ? "chip active" : "chip";
      b.textContent = c.label;
      b.title = c.title;
      b.addEventListener("click", () => setChip(c.id));
      return b;
    }),
  );
};

const refresh = () => {
  if (mode === "history") void load(false);
  else if (mode === "snippets") void loadSnippets();
  else renderPicker();
};

const setChip = (id: string) => {
  setChipVar(mode, id);
  selected = 0;
  pickLimit = PICK_PAGE;
  renderChips();
  refresh();
};

const cycleChip = (dir: number) => {
  const all = chipsFor(mode);
  const i = all.findIndex((c) => c.id === currentChip());
  const next = all[(i + dir + all.length) % all.length];
  if (next) setChip(next.id);
};

/** Při otevření okna nastaví podkategorii podle nastavení modulu. */
const applyStart = (m: Mode) => {
  const s = view?.ui.start[m];
  if (s && s !== "remember" && chipsFor(m).some((c) => c.id === s)) setChipVar(m, s);
};

subtabs.addEventListener(
  "wheel",
  (ev) => {
    if (!view?.ui.wheel_chips || subtabs.scrollWidth <= subtabs.clientWidth) return;
    ev.preventDefault();
    subtabs.scrollLeft += ev.deltaY + ev.deltaX;
  },
  { passive: false },
);

// ---------- oblíbené: kategorie a přesouvání ----------

const favViewActive = () =>
  !search.value.trim() &&
  ((mode === "history" && histFilter === "fav") ||
    ((mode === "emoji" || mode === "symbols") && currentChip() === "fav"));

const reloadFavData = async () => {
  try {
    [favCats, favorites] = await Promise.all([
      invoke<FavCats>("get_fav_cats"),
      invoke<FavChar[]>("get_favorites"),
    ]);
    refresh();
  } catch (e) {
    showError(e);
  }
};

const catCall = async (cmd: string, args: Record<string, unknown>) => {
  try {
    favCats = await invoke<FavCats>(cmd, args);
    if (cmd === "fav_cat_delete") await reloadFavData();
    else rerender();
  } catch (e) {
    showError(e);
    rerender();
  }
};

const moveItem = async (scope: Scope, key: string, cat: string | null, before: string | null) => {
  try {
    if (scope === "history") {
      await invoke("fav_item_move", {
        id: Number(key),
        cat,
        before: before === null ? null : Number(before),
      });
    } else {
      favorites = await invoke<FavChar[]>("fav_char_move", { scope, text: key, cat, before });
    }
    refresh();
  } catch (e) {
    showError(e);
  }
};

const isAfter = (el: HTMLElement, ev: DragEvent, horizontal: boolean) => {
  const r = el.getBoundingClientRect();
  return horizontal ? ev.clientX > r.left + r.width / 2 : ev.clientY > r.top + r.height / 2;
};
const markDrop = (el: HTMLElement, ev: DragEvent, horizontal: boolean) => {
  const after = isAfter(el, ev, horizontal);
  el.classList.toggle("drop-before", !after);
  el.classList.toggle("drop-after", after);
};
const unmark = (el: HTMLElement) => el.classList.remove("drop-before", "drop-after");
const clearMarks = () =>
  list
    .querySelectorAll(".drop-before, .drop-after")
    .forEach((n) => n.classList.remove("drop-before", "drop-after"));

const attachItemDnd = (scope: Scope, e: FavEntry, all: FavEntry[]) => {
  const el = e.row.el;
  const horizontal = mode === "emoji";
  el.draggable = true;
  el.addEventListener("dragstart", (ev) => {
    drag = { kind: "item", key: e.key };
    ev.dataTransfer?.setData("text/plain", e.key);
    if (ev.dataTransfer) ev.dataTransfer.effectAllowed = "move";
    el.classList.add("dragging");
  });
  el.addEventListener("dragend", () => {
    drag = null;
    el.classList.remove("dragging");
    clearMarks();
  });
  el.addEventListener("dragover", (ev) => {
    if (drag?.kind !== "item" || drag.key === e.key) return;
    ev.preventDefault();
    markDrop(el, ev, horizontal);
  });
  el.addEventListener("dragleave", () => unmark(el));
  el.addEventListener("drop", (ev) => {
    if (drag?.kind !== "item") return;
    ev.preventDefault();
    unmark(el);
    const idx = all.findIndex((x) => x.key === e.key);
    let before: string | null = isAfter(el, ev, horizontal) ? (all[idx + 1]?.key ?? null) : e.key;
    if (before === drag.key) before = all[idx + 2]?.key ?? null;
    void moveItem(scope, drag.key, e.cat, before);
  });
};

const buildCatHead = (
  scope: Scope,
  cat: FavCat,
  group: FavEntry[],
  cats: FavCat[],
): HTMLElement => {
  const isUncat = cat.id === UNCAT;
  const el = document.createElement("li");
  el.className = isUncat ? "cat-head uncat" : "cat-head";
  const name = document.createElement("span");
  name.className = "cat-name";
  name.textContent = cat.name;
  const count = document.createElement("span");
  count.className = "cat-count";
  count.textContent = String(group.length);
  el.append(name, count);

  if (!isUncat) {
    const rename = actionBtn("mini", "✎", "Přejmenovat", () =>
      inlineEdit(name, cat.name, "Název kategorie", (v) => {
        void catCall("fav_cat_rename", { scope, id: cat.id, name: v });
      }),
    );
    const del = actionBtn("mini", "🗑", "Smazat kategorii (položky zůstanou v Nezařazených)", () => {});
    confirmClick(del, () => {
      void catCall("fav_cat_delete", { scope, id: cat.id });
    });
    el.append(rename, del);
  }

  // kategorie (i Nezařazené) jde přesouvat tažením za název
  el.draggable = true;
  el.addEventListener("dragstart", (ev) => {
    drag = { kind: "cat", id: cat.id };
    ev.dataTransfer?.setData("text/plain", cat.id);
    if (ev.dataTransfer) ev.dataTransfer.effectAllowed = "move";
    el.classList.add("dragging");
  });
  el.addEventListener("dragend", () => {
    drag = null;
    el.classList.remove("dragging");
    clearMarks();
  });

  el.addEventListener("dragover", (ev) => {
    if (!drag || (drag.kind === "cat" && drag.id === cat.id)) return;
    ev.preventDefault();
    if (drag.kind === "cat") markDrop(el, ev, false);
    else el.classList.add("drop-before");
  });
  el.addEventListener("dragleave", () => unmark(el));
  el.addEventListener("drop", (ev) => {
    if (!drag) return;
    ev.preventDefault();
    unmark(el);
    if (drag.kind === "item") {
      // na hlavičku = na začátek kategorie
      const first = group[0]?.key ?? null;
      if (first === drag.key) return;
      void moveItem(scope, drag.key, isUncat ? null : cat.id, first);
    } else {
      const idx = cats.findIndex((c) => c.id === cat.id);
      let before: string | null = isAfter(el, ev, false) ? (cats[idx + 1]?.id ?? null) : cat.id;
      if (before === drag.id) before = cats[idx + 2]?.id ?? null;
      void catCall("fav_cat_move", { scope, id: drag.id, before });
    }
  });
  return el;
};

const newCatBar = (scope: Scope): HTMLElement => {
  const el = document.createElement("li");
  el.className = "cat-new";
  const btn = document.createElement("button");
  btn.className = "chip";
  btn.textContent = "＋ Nová kategorie";
  btn.addEventListener("click", () =>
    inlineEdit(el, "", "Název kategorie", (v) => {
      void catCall("fav_cat_create", { scope, name: v });
    }),
  );
  el.append(btn);
  return el;
};

const renderFavSections = (scope: Scope, entries: FavEntry[], emptyText: string) => {
  const stored = favCats[scope];
  // Nezařazené je v seznamu jako speciální kategorie; než dorazí data, doplníme ji na konec
  const cats = stored.some((c) => c.id === UNCAT)
    ? stored
    : [...stored, { id: UNCAT, name: "Nezařazené" }];
  const valid = new Set(cats.filter((c) => c.id !== UNCAT).map((c) => c.id));
  const fixed = entries.map((e) => ({ ...e, cat: e.cat !== null && valid.has(e.cat) ? e.cat : null }));

  const nodes: HTMLElement[] = [newCatBar(scope)];
  rows = [];
  for (const c of cats) {
    const group = fixed.filter((e) => e.cat === (c.id === UNCAT ? null : c.id));
    nodes.push(buildCatHead(scope, c, group, cats));
    for (const e of group) {
      attachItemDnd(scope, e, fixed);
      rows.push(e.row);
      nodes.push(e.row.el);
    }
  }
  if (fixed.length === 0 && stored.filter((c) => c.id !== UNCAT).length === 0) {
    nodes.push(emptyRow(emptyText).el);
  }
  mountRows(nodes);
};

// ---------- historie ----------

const thumbCache = new Map<string, string>();
const fileName = (p: string) => p.split(/[\\/]/).pop() || p;

const deleteItem = (id: number) => {
  invoke("delete_item", { id })
    .then(() => {
      items = items.filter((it) => it.id !== id);
      render();
    })
    .catch(showError);
};

const deleteItemAndFile = (id: number) => {
  invoke<boolean>("delete_item_and_file", { id })
    .then((done) => {
      if (done) {
        items = items.filter((it) => it.id !== id);
        render();
      }
    })
    .catch(showError)
    .finally(focusActive);
};

const toggleFavItem = (id: number) => {
  invoke<boolean>("toggle_favorite_item", { id })
    .then((now) => {
      const it = items.find((x) => x.id === id);
      if (it) {
        it.fav = now;
        it.fav_cat = null;
      }
      if (!now && histFilter === "fav") items = items.filter((x) => x.id !== id);
      render();
    })
    .catch(showError);
};

const buildRow = (it: Item): Row => {
  const words = queryWords();
  const el = document.createElement("li");
  el.className = it.fav ? "item faved" : "item";

  if (it.kind === "text") {
    const txt = document.createElement("span");
    txt.className = "txt";
    setHighlighted(txt, it.content, words, true);
    el.title = it.content;
    el.append(txt);
  } else {
    el.classList.add("image");
    const img = document.createElement("img");
    img.className = "thumb";
    img.alt = "";
    const cap = document.createElement("span");
    cap.className = "cap";
    if (it.kind === "image") setHighlighted(cap, fileName(it.content), words);
    else cap.textContent = "Obrázek (jen v paměti)";
    cap.title = it.kind === "image" ? it.content : "";
    el.append(img, cap);

    const key = `${it.kind}|${it.content}`;
    const cached = thumbCache.get(key);
    if (cached) {
      img.src = cached;
    } else {
      invoke<string>("get_thumbnail", { id: it.id })
        .then((url) => {
          if (thumbCache.size >= 300) thumbCache.clear();
          thumbCache.set(key, url);
          img.src = url;
        })
        .catch((e) => {
          console.error(e);
          cap.textContent += " (náhled nelze načíst)";
        });
    }
  }

  const del = () => deleteItem(it.id);
  const fav = () => toggleFavItem(it.id);
  const delFile = it.kind === "image" ? () => deleteItemAndFile(it.id) : undefined;

  const actions = document.createElement("span");
  actions.className = "actions";
  actions.append(
    actionBtn(
      it.fav ? "fav-btn on" : "fav-btn",
      it.fav ? "★" : "☆",
      "Oblíbené (Ctrl+D / střední tlačítko)",
      fav,
    ),
  );
  if (delFile) {
    actions.append(actionBtn("delfile", "🗑", "Smazat i soubor ze složky (Shift+Delete)", delFile));
  }
  actions.append(actionBtn("del", "✕", "Smazat z historie (Delete)", del));
  el.append(actions);

  return {
    el,
    act: () => {
      invoke("copy_item", { id: it.id }).catch(showError);
    },
    del,
    delFile,
    fav,
  };
};

const EMPTY_HISTORY: Record<string, string> = {
  all: "Historie je prázdná",
  text: "Žádný text",
  image: "Žádné obrázky",
  fav: "Zatím žádné oblíbené (☆, Ctrl+D nebo střední tlačítko)",
};

const render = () => {
  if (favViewActive()) {
    renderFavSections(
      "history",
      items.map((it) => ({ key: String(it.id), cat: it.fav_cat, row: buildRow(it) })),
      EMPTY_HISTORY.fav ?? "",
    );
    return;
  }
  rows = items.map(buildRow);
  if (rows.length === 0) {
    rows = [emptyRow(search.value.trim() ? "Nic nenalezeno" : (EMPTY_HISTORY[histFilter] ?? "Nic tu není"))];
  } else if (hasMore) {
    rows.push(moreRow(() => void load(true)));
  }
  mountRows();
};

const load = async (append: boolean) => {
  if (isLocked() || mode !== "history") return;
  const seq = ++loadSeq;
  const all = histFilter === "fav"; // oblíbené se načítají naráz (kvůli kategoriím)
  try {
    const page = await invoke<Item[]>("get_items", {
      query: search.value,
      offset: append ? items.length : 0,
      limit: all ? 1000 : PAGE,
      filter: histFilter,
    });
    if (seq !== loadSeq) return; // předběhl ho novější požadavek
    items = append ? items.concat(page) : page;
    hasMore = !all && page.length === PAGE;
    if (!append) selected = 0;
    render();
  } catch (e) {
    showError(e);
  }
};

// ---------- emoji a znaky ----------

const pick = (e: Entry) => {
  invoke<string[]>("type_text", { text: e.c, kind: mode === "emoji" ? "emoji" : "symbol" })
    .then((r) => {
      recent = r;
    })
    .catch(showError);
};

const toggleFavChar = (e: Entry) => {
  invoke<FavChar[]>("toggle_favorite", { text: e.c })
    .then((r) => {
      favorites = r;
      renderPicker();
    })
    .catch(showError);
};

const buildPickRow = (e: Searchable, isFav: boolean, words: string[]): Row => {
  const el = document.createElement("li");
  el.title = `${e.n}\nOblíbené: střední tlačítko / Ctrl+D`;
  el.className = mode === "emoji" ? "item cell" : "item sym";
  if (mode === "emoji") {
    el.textContent = e.c;
  } else {
    const glyph = document.createElement("span");
    glyph.className = "glyph";
    glyph.textContent = e.c;
    const cap = document.createElement("span");
    cap.className = "cap";
    setHighlighted(cap, e.n, words);
    el.append(glyph, cap);
  }
  if (isFav) el.classList.add("faved");
  return { el, act: () => pick(e), fav: () => toggleFavChar(e) };
};

const renderPicker = () => {
  if (!catalog || (mode !== "emoji" && mode !== "symbols")) return;
  const all = mode === "emoji" ? catalog.emoji : catalog.symbols;
  const raw = search.value.trim();
  const words = queryWords();
  const q = words.join(" ");
  const cat = mode === "emoji" ? emojiCat : symbolCat;
  const byChar = new Map<string, Searchable>(all.map((e) => [e.c, e] as [string, Searchable]));
  const fromChars = (cs: string[]) =>
    cs.map((c) => byChar.get(c)).filter((e): e is Searchable => e !== undefined);
  const favSet = new Set(favorites.map((f) => f.c));

  if (words.length === 0 && cat === "fav") {
    const entries: FavEntry[] = [];
    for (const f of favorites) {
      const e = byChar.get(f.c);
      if (e) entries.push({ key: f.c, cat: f.cat, row: buildPickRow(e, true, words) });
    }
    renderFavSections(mode, entries, "Zatím žádné oblíbené (střední tlačítko myši nebo Ctrl+D)");
    return;
  }

  let entries: Searchable[];
  let emptyText = "Nic nenalezeno";
  if (words.length > 0) {
    // hledání prochází všechno bez ohledu na vybranou kategorii; přesné shody jsou nahoře
    const scored: [Searchable, number, number][] = [];
    all.forEach((e, i) => {
      const s = e.c === raw ? 2000 : scorePair(e.sn, e.sk, q, words);
      if (s > 0) scored.push([e, s, i]);
    });
    scored.sort((a, b) => b[1] - a[1] || a[2] - b[2]);
    entries = scored.map((x) => x[0]);
  } else if (cat === "recent") {
    entries = fromChars(recent);
    emptyText = "Zatím nic nepoužito";
  } else {
    entries = all.filter((e) => e.g === cat);
  }

  rows = entries.slice(0, pickLimit).map((e) => buildPickRow(e, favSet.has(e.c), words));
  if (entries.length === 0) {
    rows = [emptyRow(emptyText)];
  } else if (entries.length > pickLimit) {
    rows.push(
      moreRow(() => {
        pickLimit += PICK_PAGE;
        renderPicker();
      }),
    );
  }
  mountRows();
};

const prepare = (entries: Entry[]): Searchable[] =>
  entries.map((e) => ({
    ...e,
    sn: norm(e.n),
    sk: norm(`${e.k} ${labels.get(e.g) ?? ""}`),
  }));

const loadCatalog = async () => {
  try {
    const [cat, rec, fav, cats] = await Promise.all([
      invoke<Catalog>("get_catalog"),
      invoke<string[]>("get_recent"),
      invoke<FavChar[]>("get_favorites"),
      invoke<FavCats>("get_fav_cats"),
    ]);
    groups = { emoji: cat.emoji_groups, symbols: cat.symbol_groups };
    labels = new Map(
      [...cat.emoji_groups, ...cat.symbol_groups].map((g) => [g.id, g.label] as [string, string]),
    );
    catalog = { emoji: prepare(cat.emoji), symbols: prepare(cat.symbols) };
    recent = rec;
    favorites = fav;
    favCats = cats;
    if (recent.length === 0) {
      emojiCat = groups.emoji[0]?.id ?? "recent";
      symbolCat = groups.symbols[0]?.id ?? "recent";
    }
    renderChips();
    renderModules();
    if (mode === "emoji" || mode === "symbols") renderPicker();
  } catch (e) {
    showError(e);
  }
};

// ---------- zkratky (snippety) ----------

const loadSnippets = async () => {
  if (isLocked()) return;
  try {
    const r = await invoke<Snippet[]>("snippet_list");
    if (mode !== "snippets") return;
    snippets = r;
    renderSnippets();
  } catch (e) {
    showError(e);
  }
};

const snippetForm = (s: Snippet | null): HTMLElement => {
  const el = document.createElement("li");
  el.className = "snippet-form";
  const abbr = document.createElement("input");
  abbr.type = "text";
  abbr.className = "inline-input";
  abbr.placeholder = "Zkratka (např. podpis)";
  abbr.maxLength = 60;
  abbr.value = s?.abbr ?? "";
  const text = document.createElement("textarea");
  text.className = "inline-input";
  text.placeholder = "Text, který se vloží (nové řádky se vloží jako Enter)";
  text.rows = 4;
  text.value = s?.content ?? "";

  const cancel = () => {
    snippetEditing = null;
    renderSnippets();
  };
  const save = () => {
    invoke<Snippet[]>("snippet_save", {
      id: s?.id ?? null,
      abbr: abbr.value,
      content: text.value,
    })
      .then((r) => {
        snippets = r;
        snippetEditing = null;
        renderSnippets();
      })
      .catch(showError);
  };
  const onKey = (ev: KeyboardEvent) => {
    ev.stopPropagation();
    if (ev.key === "Escape") {
      ev.preventDefault();
      cancel();
    } else if (ev.key === "Enter" && ev.ctrlKey) {
      ev.preventDefault();
      save();
    }
  };
  abbr.addEventListener("keydown", onKey);
  text.addEventListener("keydown", onKey);

  const btns = document.createElement("div");
  btns.className = "btns";
  btns.append(actionBtn("", "Uložit (Ctrl+Enter)", "", save), actionBtn("", "Zrušit", "", cancel));
  el.append(abbr, text, btns);
  window.setTimeout(() => abbr.focus(), 0);
  return el;
};

const buildSnippetRow = (s: Snippet, words: string[]): Row => {
  const el = document.createElement("li");
  el.className = "item snippet";
  const ab = document.createElement("span");
  ab.className = "abbr";
  setHighlighted(ab, s.abbr, words);
  const cap = document.createElement("span");
  cap.className = "cap";
  // v řádku ukážu první řádek, který obsahuje hledané slovo
  const lines = s.content.split("\n");
  const line = lines.find((l) => words.some((w) => norm(l).includes(w))) ?? lines[0] ?? "";
  setHighlighted(cap, line, words, true);
  el.title = s.content;

  const actions = document.createElement("span");
  actions.className = "actions";
  actions.append(
    actionBtn("mini", "✎", "Upravit", () => {
      snippetEditing = s.id;
      renderSnippets();
    }),
  );
  const del = actionBtn("del", "✕", "Smazat zkratku", () => {});
  confirmClick(del, () => {
    invoke<Snippet[]>("snippet_delete", { id: s.id })
      .then((r) => {
        snippets = r;
        renderSnippets();
      })
      .catch(showError);
  });
  actions.append(del);
  el.append(ab, cap, actions);
  return {
    el,
    act: () => {
      invoke("snippet_insert", { id: s.id }).catch(showError);
    },
  };
};

const renderSnippets = () => {
  const words = queryWords();
  const q = words.join(" ");
  let shown = snippets;
  if (words.length > 0) {
    const scored: [Snippet, number, number][] = [];
    snippets.forEach((s, i) => {
      const sc = scorePair(norm(s.abbr), norm(s.content), q, words);
      if (sc > 0) scored.push([s, sc, i]);
    });
    scored.sort((a, b) => b[1] - a[1] || a[2] - b[2]);
    shown = scored.map((x) => x[0]);
  }

  const nodes: HTMLElement[] = [];
  rows = [];
  if (view && !view.persist) {
    nodes.push(emptyRow("Historie je jen v paměti, zkratky se po ukončení smažou").el);
  }
  if (snippetEditing === "new") {
    nodes.push(snippetForm(null));
  } else {
    const addBar = document.createElement("li");
    addBar.className = "cat-new";
    const btn = document.createElement("button");
    btn.className = "chip";
    btn.textContent = "＋ Nová zkratka";
    btn.addEventListener("click", () => {
      snippetEditing = "new";
      renderSnippets();
    });
    addBar.append(btn);
    nodes.push(addBar);
  }
  for (const s of shown) {
    if (snippetEditing === s.id) {
      nodes.push(snippetForm(s));
      continue;
    }
    const row = buildSnippetRow(s, words);
    rows.push(row);
    nodes.push(row.el);
  }
  if (shown.length === 0 && snippetEditing === null) {
    nodes.push(emptyRow(words.length ? "Nic nenalezeno" : "Zatím žádné zkratky").el);
  }
  mountRows(nodes);
};

// ---------- záložky ----------

const renderTabs = () => {
  tabBtns.forEach((b) => {
    b.hidden = view?.modules[asMode(b.dataset.mode ?? "")]?.enabled === false;
  });
};

const setMode = (m: Mode) => {
  mode = m;
  tabBtns.forEach((b) => b.classList.toggle("active", b.dataset.mode === m));
  list.classList.toggle("grid", m === "emoji");
  search.placeholder = PLACEHOLDERS[m];
  search.value = "";
  selected = 0;
  pickLimit = PICK_PAGE;
  snippetEditing = null;
  renderChips();
  refresh();
  applyMode();
};

const switchMode = (m: Mode) => {
  if (view?.ui.start_on_switch) applyStart(m);
  setMode(m);
};

tabBtns.forEach((b) =>
  b.addEventListener("click", () => switchMode(asMode(b.dataset.mode ?? "")))
);

// ---------- pozastavení sledování ----------

function pauseText(): string | null {
  if (!view) return null;
  if (view.paused_forever) return "Sledování je pozastaveno do odvolání";
  if (view.paused_until === null) return null;
  const d = new Date(view.paused_until);
  const sameDay = d.toDateString() === new Date().toDateString();
  const when = sameDay
    ? d.toLocaleTimeString("cs-CZ", { hour: "2-digit", minute: "2-digit" })
    : d.toLocaleString("cs-CZ", { day: "numeric", month: "numeric", hour: "2-digit", minute: "2-digit" });
  return `Sledování je pozastaveno do ${when}`;
}

const setPause = (kind: string) =>
  invoke<View>("set_pause", { kind })
    .then((v) => {
      clearError();
      setView(v);
    })
    .catch(showError);

pauseBtn.addEventListener("click", () => {
  toggleSettings(true);
  showPage("privacy");
});
pauseBannerBtn.addEventListener("click", () => void setPause("off"));
pauseGo.addEventListener("click", () => void setPause(pauseFor.value));
pauseOff.addEventListener("click", () => void setPause("off"));

// ---------- ignorované aplikace, okna a slova ----------

const saveLists = (patch: Partial<Record<ListKey, string[]>>) => {
  const v = view;
  if (!v) return;
  invoke<View>("set_privacy_lists", {
    apps: patch.apps ?? v.privacy.apps,
    titles: patch.titles ?? v.privacy.titles,
    words: patch.words ?? v.privacy.words,
  })
    .then((nv) => {
      clearError();
      setView(nv);
    })
    .catch(showError);
};

const listEditor = (key: ListKey, placeholder: string, withSource: boolean) => {
  const v = view;
  if (!v) return;
  const host = ignHosts[key];
  const current = v.privacy[key];
  const nodes: HTMLElement[] = current.map((entry) => {
    const row = document.createElement("div");
    row.className = "ign-item";
    const text = document.createElement("span");
    text.textContent = entry;
    row.append(
      text,
      actionBtn("mini", "✕", "Odebrat", () => saveLists({ [key]: current.filter((x) => x !== entry) })),
    );
    return row;
  });

  const addRow = document.createElement("div");
  addRow.className = "row";
  const input = document.createElement("input");
  input.type = "text";
  input.className = "inline-input";
  input.placeholder = placeholder;
  input.maxLength = 200;
  const add = actionBtn("", "Přidat", "", () => {
    const val = input.value.trim();
    if (val) saveLists({ [key]: [...current, val] });
  });
  input.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") {
      ev.preventDefault();
      add.click();
    }
  });
  addRow.append(input, add);
  nodes.push(addRow);

  if (withSource) {
    const src = actionBtn("", "＋ Poslední zdroj kopírování", "", () => {});
    src.hidden = true;
    invoke<string | null>("get_last_source")
      .then((exe) => {
        if (!exe) return;
        src.textContent = `＋ Přidat ${exe} (naposledy kopírováno odsud)`;
        src.hidden = false;
        src.addEventListener("click", () => saveLists({ apps: [...current, exe] }));
      })
      .catch(showError);
    nodes.push(src);
  }
  host.replaceChildren(...nodes);
};

function renderPrivacy() {
  if (!view) return;
  const t = pauseText();
  pauseState.textContent = t ?? "Sledování běží.";
  pauseOff.hidden = t === null;
  pauseBannerText.textContent = t ?? "";
  const days = view.privacy.auto_delete_days;
  const val = days === null ? "0" : String(days);
  if (!Array.from(autoDeleteEl.options).some((o) => o.value === val)) {
    autoDeleteEl.append(new Option(`po ${val} dnech`, val));
  }
  autoDeleteEl.value = val;
  listEditor("apps", "např. keepass.exe", true);
  listEditor("titles", "část názvu okna, např. Internetové bankovnictví", false);
  listEditor("words", "slovo nebo odkaz, např. bank.example.com", false);
}

autoDeleteEl.addEventListener("change", () => {
  const days = autoDeleteEl.value === "0" ? null : Number(autoDeleteEl.value);
  invoke<View>("set_auto_delete", { days })
    .then((v) => {
      clearError();
      setView(v);
    })
    .catch((e) => {
      showError(e);
      void refreshView();
    });
});

// ---------- nastavení ----------

const showPage = (p: string | null) => {
  settingsPage = p;
  menuEl.hidden = p !== null;
  pageEls.forEach((el) => {
    el.hidden = el.dataset.page !== p;
  });
  if (p === "privacy") renderPrivacy();
  if (p === "appearance") renderTheme();
  else if (view) applyResolved(view); // zahodí neuložený náhled
};

document.querySelectorAll<HTMLButtonElement>(".s-link").forEach((b) =>
  b.addEventListener("click", () => showPage(b.dataset.page ?? null)),
);
document.querySelectorAll<HTMLButtonElement>(".s-back").forEach((b) =>
  b.addEventListener("click", () => showPage(null)),
);

/** Klávesa se zobrazuje tak, jak je na tvém rozložení klávesnice (ne podle US pozic). */
const prettyKey = (code: string) => {
  const ch = layoutMap?.get(code);
  if (ch) return ch.length === 1 ? ch.toUpperCase() : ch;
  return KEY_NAMES[code] ?? code.replace(/^Key/, "").replace(/^Digit/, "");
};
const HK_LABELS = "clipglass-hotkey-labels";
const readLabels = (): Record<string, string> => {
  try {
    return JSON.parse(localStorage.getItem(HK_LABELS) ?? "{}") as Record<string, string>;
  } catch {
    return {};
  }
};
const saveLabel = (combo: string, label: string) => {
  try {
    localStorage.setItem(HK_LABELS, JSON.stringify({ ...readLabels(), [combo]: label }));
  } catch (e) {
    console.error(e);
  }
};
const SIMPLE_KEYS: Record<string, string> = { Minus: "-", Equal: "=", Comma: ",", Period: "." };
const prettyCode = (code: string) =>
  /^Key[A-Z]$/.test(code)
    ? code.slice(3)
    : /^Digit\d$/.test(code)
      ? code.slice(5)
      : (SIMPLE_KEYS[code] ?? prettyKey(code));
const prettyHotkey = (h: string) =>
  h ? (readLabels()[h] ?? h.split("+").map(prettyCode).join("+")) : "bez zkratky";

const keyboardApi = (): KbApi | undefined =>
  (navigator as unknown as { keyboard?: KbApi }).keyboard;

const loadLayout = () => {
  try {
    const kb = keyboardApi();
    if (!kb || typeof kb.getLayoutMap !== "function") return;
    kb.getLayoutMap()
      .then((m) => {
        layoutMap = m;
        renderModules();
      })
      .catch((e) => console.error("rozložení klávesnice nelze zjistit", e));
  } catch (e) {
    console.error("rozložení klávesnice nelze zjistit", e);
  }
};

try {
  const kb = keyboardApi();
  if (kb && typeof kb.addEventListener === "function") {
    kb.addEventListener("layoutchange", loadLayout);
  }
} catch (e) {
  console.error("sledování změny rozložení klávesnice není dostupné", e);
}

const VK_TO_CODE: Record<number, string> = {
  0xba: "Semicolon",
  0xbb: "Equal",
  0xbc: "Comma",
  0xbd: "Minus",
  0xbe: "Period",
  0xbf: "Slash",
  0xc0: "Backquote",
  0xdb: "BracketLeft",
  0xdc: "Backslash",
  0xdd: "BracketRight",
  0xde: "Quote",
  0xe2: "IntlBackslash",
};
/** Zkratky se registrují podle virtuální klávesy, ne podle fyzické polohy (české Z je fyzicky KeyY). */
const codeFromEvent = (ev: KeyboardEvent): string => {
  const vk = ev.keyCode;
  if (vk >= 0x41 && vk <= 0x5a) return `Key${String.fromCharCode(vk)}`;
  if (vk >= 0x30 && vk <= 0x39) return `Digit${vk - 0x30}`;
  return VK_TO_CODE[vk] ?? ev.code;
};

const comboFromEvent = (ev: KeyboardEvent): string | null => {
  if (MOD_CODES.has(ev.code)) return null;
  const mods = [
    ev.ctrlKey ? "Ctrl" : "",
    ev.altKey ? "Alt" : "",
    ev.shiftKey ? "Shift" : "",
    ev.metaKey ? "Super" : "",
  ].filter(Boolean);
  if (mods.length === 0) {
    showError("Zkratka musí obsahovat Alt, Ctrl, Shift nebo Win");
    return null;
  }
  const combo = [...mods, codeFromEvent(ev)].join("+");
  saveLabel(combo, [...mods.map(prettyKey), prettyKey(ev.code)].join("+"));
  return combo;
};

const saveModules = (modules: Record<string, Module>) =>
  invoke<View>("set_modules", { modules })
    .then((v) => {
      clearError();
      setView(v);
    })
    .catch((e) => {
      showError(e);
      void refreshView();
    });

const saveUi = (patch: Partial<UiPrefs>) => {
  const v = view;
  if (!v) return Promise.resolve();
  const prefs: UiPrefs = {
    start: v.ui.start,
    wheel_chips: v.ui.wheel_chips,
    no_focus: v.ui.no_focus,
    start_on_switch: v.ui.start_on_switch,
    ...patch,
  };
  return invoke<View>("set_ui", { prefs })
    .then(setView)
    .catch((e) => {
      showError(e);
      void refreshView();
    });
};

const moduleBlock = (m: Mode, v: View): HTMLElement => {
  const cfg = v.modules[m] ?? { enabled: true, hotkey: "" };
  const withModule = (patch: Partial<Module>) => ({
    ...v.modules,
    [m]: { ...cfg, ...patch },
  });

  const box = document.createElement("div");
  box.className = "mod";

  const head = document.createElement("label");
  head.className = "row";
  const check = document.createElement("input");
  check.type = "checkbox";
  check.checked = cfg.enabled;
  check.addEventListener("change", () => void saveModules(withModule({ enabled: check.checked })));
  const title = document.createElement("b");
  title.textContent = MODULE_NAMES[m];
  head.append(check, title);

  const keyRow = document.createElement("div");
  keyRow.className = "row";
  const keyLabel = document.createElement("span");
  keyLabel.textContent = "Zkratka";
  const key = document.createElement("input");
  key.type = "text";
  key.readOnly = true;
  key.className = "hotkey";
  key.value = prettyHotkey(cfg.hotkey);
  key.title = cfg.hotkey ? `Fyzická klávesa: ${cfg.hotkey.split("+").pop() ?? ""}` : "";
  key.addEventListener("focus", () => {
    key.value = "Stiskni zkratku…";
    invoke("pause_hotkeys").catch(showError);
  });
  key.addEventListener("blur", () => {
    key.value = prettyHotkey(cfg.hotkey);
    invoke("resume_hotkeys").catch(showError);
  });
  key.addEventListener("keydown", (ev) => {
    ev.preventDefault();
    ev.stopPropagation();
    if (ev.key === "Escape") {
      key.blur();
      return;
    }
    if (ev.key === "Backspace" || ev.key === "Delete") {
      void saveModules(withModule({ hotkey: "" }));
      key.blur();
      return;
    }
    const combo = comboFromEvent(ev);
    if (!combo) return;
    void saveModules(withModule({ hotkey: combo }));
    key.blur();
  });
  keyRow.append(keyLabel, key);

  box.append(head, keyRow);

  const cs = chipsFor(m);
  if (cs.length > 0) {
    const startRow = document.createElement("div");
    startRow.className = "row";
    const startLabel = document.createElement("span");
    startLabel.textContent = "Otevřít na";
    const sel = document.createElement("select");
    sel.append(
      new Option("Zapamatovat poslední", "remember"),
      ...cs.map((c) => new Option(c.title, c.id)),
    );
    sel.value = v.ui.start[m] ?? "remember";
    if (sel.value === "") sel.value = "remember";
    sel.addEventListener("change", () =>
      void saveUi({ start: { ...v.ui.start, [m]: sel.value } })
    );
    startRow.append(startLabel, sel);
    box.append(startRow);
  }
  return box;
};

function renderModules() {
  if (!view) return;
  const v = view;
  modulesEl.replaceChildren(...MODES.map((m) => moduleBlock(m, v)));
}

const renderSettings = () => {
  if (!view) return;
  persistEl.checked = view.persist;
  pathEl.textContent = view.persist ? view.db_path : "Jen v paměti (po vypnutí aplikace se smaže)";
  pathEl.title = view.db_path;
  maxItemsEl.value = String(view.max_items);
  maxKbEl.value = String(view.max_text_kb);
  maxRamEl.value = String(view.max_ram_mb);
  shotDirEl.textContent = view.screenshot_dir
    ? `Složka screenshotů: ${view.screenshot_dir}`
    : "Složka screenshotů není nastavená";
  closeEls.text.checked = view.close_after.text;
  closeEls.image.checked = view.close_after.image;
  closeEls.emoji.checked = view.close_after.emoji;
  closeEls.symbol.checked = view.close_after.symbol;
  wheelEl.checked = view.ui.wheel_chips;
  pwSection.hidden = !view.persist;
  pwNoPersist.hidden = view.persist;
  pwOff.hidden = view.encrypted;
  pwOn.hidden = !view.encrypted;
  noFocusEl.checked = view.ui.no_focus;
  startOnSwitchEl.checked = view.ui.start_on_switch;
  renderModules();
  renderTabs();
  if (settingsPage === "privacy") renderPrivacy();
  else pauseBannerText.textContent = pauseText() ?? "";
};

const setView = (v: View) => {
  view = v;
  ensureCatalog();
  applyResolved(v);
  if (isLocked()) {
    items = [];
    hasMore = false;
    snippets = [];
    render(); // zamčeno → pryč s obsahem z DOMu
  }
  renderSettings();
  applyMode();
};

const refreshView = () => invoke<View>("get_settings").then(setView).catch(showError);

const refreshAutostart = () =>
  invoke<boolean>("get_autostart")
    .then((on) => {
      autostartEl.checked = on;
    })
    .catch(showError);

function toggleSettings(open: boolean) {
  settingsOpen = open;
  if (open) {
    showPage(null);
    void refreshView();
    void refreshAutostart();
  } else if (!enabledModes().includes(mode)) {
    setMode(enabledModes()[0] ?? "history"); // aktuální modul mezitím vypnuli
    return;
  }
  applyMode();
}

// ---------- vzhled a vlastní presety ----------

const presetStyle = document.createElement("style");
const customStyle = document.createElement("style");
document.head.append(presetStyle, customStyle);

const applyCss = (theme: string, custom: string) => {
  const preset = THEMES[theme]?.css ?? "";
  if (presetStyle.textContent !== preset) presetStyle.textContent = preset;
  if (customStyle.textContent !== custom) customStyle.textContent = custom;
};

const resolveTheme = (ui: View["ui"]) => {
  const preset = ui.presets.find((p) => p.id === ui.theme) ?? null;
  if (preset) return { base: THEMES[preset.base] ? preset.base : "default", css: preset.css, preset };
  return { base: THEMES[ui.theme] ? ui.theme : "default", css: "", preset: null as Preset | null };
};

const applyResolved = (v: View) => {
  const r = resolveTheme(v.ui);
  applyCss(r.base, r.css);
};

const renderTheme = () => {
  if (!view) return;
  const { preset } = resolveTheme(view.ui);
  const builtin = document.createElement("optgroup");
  builtin.label = "Vestavěné";
  builtin.append(...Object.entries(THEMES).map(([id, t]) => new Option(t.name, id)));
  const groupEls: HTMLElement[] = [builtin];
  if (view.ui.presets.length > 0) {
    const mine = document.createElement("optgroup");
    mine.label = "Moje presety";
    mine.append(...view.ui.presets.map((p) => new Option(p.name, p.id)));
    groupEls.push(mine);
  }
  themeSel.replaceChildren(...groupEls);
  themeSel.value = view.ui.theme;
  if (themeSel.value !== view.ui.theme) themeSel.value = "default";

  builtinBox.hidden = preset !== null;
  presetBox.hidden = preset === null;
  presetBase.replaceChildren(...Object.entries(THEMES).map(([id, t]) => new Option(t.name, id)));
  if (preset) {
    presetName.value = preset.name;
    presetBase.value = THEMES[preset.base] ? preset.base : "default";
    customCssEl.value = preset.css;
  }
};

const afterThemeChange = (v: View) => {
  clearError();
  setView(v);
  renderTheme();
};
const themeFail = (e: unknown) => {
  showError(e);
  void refreshView();
};

const selectTheme = (id: string) =>
  invoke<View>("theme_select", { id }).then(afterThemeChange).catch(themeFail);

const savePreset = (id: string | null, name: string, base: string, css: string) =>
  invoke<View>("preset_save", { id, name, base, css }).then(afterThemeChange).catch(themeFail);

const uniquePresetName = (name: string) => {
  const taken = (n: string) =>
    view?.ui.presets.some((p) => p.name.toLowerCase() === n.toLowerCase()) ?? false;
  const base = name.trim().slice(0, 36) || "Můj vzhled";
  let n = base;
  let i = 2;
  while (taken(n)) n = `${base} ${i++}`;
  return n;
};

themeSel.addEventListener("change", () => void selectTheme(themeSel.value));

presetNew.addEventListener("click", () => {
  if (!view) return;
  void savePreset(null, uniquePresetName("Můj vzhled"), resolveTheme(view.ui).base, "");
});

themeSave.addEventListener("click", () => {
  const p = view ? resolveTheme(view.ui).preset : null;
  if (p) void savePreset(p.id, presetName.value, presetBase.value, customCssEl.value);
});

presetCopy.addEventListener("click", () =>
  void savePreset(
    null,
    uniquePresetName(`${presetName.value} (kopie)`),
    presetBase.value,
    customCssEl.value,
  ),
);

const livePreview = () => applyCss(presetBase.value, customCssEl.value);
customCssEl.addEventListener("input", livePreview);
presetBase.addEventListener("change", livePreview);

themeDiscard.addEventListener("click", () => {
  if (!view) return;
  renderTheme();
  applyResolved(view);
});

confirmClick(presetDel, () => {
  const p = view ? resolveTheme(view.ui).preset : null;
  if (!p) return;
  invoke<View>("preset_delete", { id: p.id }).then(afterThemeChange).catch(themeFail);
});

// ---------- akce ----------

let searchTimer: number | undefined;
search.addEventListener("input", () => {
  selected = 0;
  if (mode === "history") {
    window.clearTimeout(searchTimer);
    searchTimer = window.setTimeout(() => void load(false), 120);
  } else {
    pickLimit = PICK_PAGE;
    rerender();
  }
});

settingsBtn.addEventListener("click", () => toggleSettings(!settingsOpen));

autostartEl.addEventListener("change", () => {
  invoke<boolean>("set_autostart", { enabled: autostartEl.checked })
    .then((on) => {
      autostartEl.checked = on;
      clearError();
    })
    .catch((e) => {
      showError(e);
      void refreshAutostart();
    });
});

wheelEl.addEventListener("change", () => {
  if (view) void saveUi({ wheel_chips: wheelEl.checked });
});

noFocusEl.addEventListener("change", () => void saveUi({ no_focus: noFocusEl.checked }));
startOnSwitchEl.addEventListener("change", () =>
  void saveUi({ start_on_switch: startOnSwitchEl.checked }),
);

Object.values(closeEls).forEach((el) =>
  el.addEventListener("change", () => {
    invoke<View>("set_close_after", {
      text: closeEls.text.checked,
      image: closeEls.image.checked,
      emoji: closeEls.emoji.checked,
      symbol: closeEls.symbol.checked,
    })
      .then(setView)
      .catch((e) => {
        showError(e);
        void refreshView();
      });
  }),
);

persistEl.addEventListener("change", () => {
  invoke<View>("set_persist", { persist: persistEl.checked })
    .then((v) => {
      clearError();
      setView(v);
      return load(false);
    })
    .catch(showError);
});

chooseBtn.addEventListener("click", () => {
  invoke<View>("choose_db_path")
    .then((v) => {
      clearError();
      setView(v);
      return load(false);
    })
    .catch(showError);
});

saveLimitsBtn.addEventListener("click", () => {
  const maxItems = Number(maxItemsEl.value);
  const maxTextKb = Number(maxKbEl.value);
  const maxRamMb = Number(maxRamEl.value);
  if (![maxItems, maxTextKb, maxRamMb].every(Number.isInteger)) {
    showError("Limity musí být celá čísla");
    return;
  }
  invoke<View>("set_limits", { maxItems, maxTextKb, maxRamMb })
    .then((v) => {
      clearError();
      setView(v);
      return load(false);
    })
    .catch(showError);
});

chooseShotBtn.addEventListener("click", () => {
  invoke<View>("choose_screenshot_dir").then(setView).catch(showError);
});

const doUnlock = () => {
  const password = lockPw.value;
  lockPw.value = "";
  invoke<View>("unlock", { password })
    .then((v) => {
      clearError();
      setView(v);
      refresh();
    })
    .catch(showError);
};
unlockBtn.addEventListener("click", doUnlock);
lockPw.addEventListener("keydown", (e) => {
  if (e.key === "Enter") doUnlock();
});

pwEnable.addEventListener("click", () => {
  const password = pwNew.value;
  pwNew.value = "";
  invoke<WithRecovery>("set_password", { password })
    .then((r) => {
      clearError();
      setView(r.view);
      showRecovery(r.recovery_key);
    })
    .catch(showError);
});

pwLock.addEventListener("click", () => {
  settingsOpen = false;
  invoke<View>("lock_history").then(setView).catch(showError);
});

pwDisable.addEventListener("click", () => {
  const password = pwCurrent.value;
  pwCurrent.value = "";
  invoke<View>("remove_password", { password })
    .then((v) => {
      clearError();
      setView(v);
      return load(false);
    })
    .catch(showError);
});

// smazání na dvě kliknutí (confirm() by okno zbytečně zaměřil jinam)
let armed: number | undefined;
const disarm = () => {
  window.clearTimeout(armed);
  armed = undefined;
  clearBtn.textContent = CLEAR_LABEL;
};
clearBtn.addEventListener("click", () => {
  if (armed === undefined) {
    clearBtn.textContent = "Opravdu smazat? Klikni znovu";
    armed = window.setTimeout(disarm, 3000);
    return;
  }
  disarm();
  invoke("clear_history")
    .then(() => load(false))
    .catch(showError);
});

// ---------- klávesnice ----------

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    if (settingsOpen && !isLocked()) {
      if (settingsPage !== null) showPage(null);
      else toggleSettings(false);
    } else {
      hidePopup();
    }
    return;
  }
  if (e.ctrlKey && e.shiftKey && e.key === "Backspace") {
    e.preventDefault();
    void selectTheme("default");
    return;
  }
  if (isLocked() || settingsOpen || setupNeeded()) return;

  // pole, do kterých se píše (přejmenování, formulář zkratky), si klávesy řeší samy
  const t = e.target;
  if (
    (t instanceof HTMLInputElement && t !== search) ||
    t instanceof HTMLTextAreaElement ||
    t instanceof HTMLSelectElement
  ) {
    return;
  }

  // !altKey: na české klávesnici je AltGr = Ctrl+Alt
  if (e.ctrlKey && !e.altKey) {
    if (e.key.toLowerCase() === "d") {
      e.preventDefault();
      rows[selected]?.fav?.();
      return;
    }
    if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
      e.preventDefault();
      cycleChip(e.key === "ArrowRight" ? 1 : -1);
      return;
    }
  }

  switch (e.key) {
    case "Tab": {
      e.preventDefault();
      const en = enabledModes();
      const step = e.shiftKey ? en.length - 1 : 1;
      const next = en[(en.indexOf(mode) + step) % en.length];
      if (next) switchMode(next);
      break;
    }
    case "ArrowDown":
      e.preventDefault();
      moveVert(1);
      break;
    case "ArrowUp":
      e.preventDefault();
      moveVert(-1);
      break;
    case "ArrowRight":
      if (mode === "emoji") {
        e.preventDefault();
        select(selected + 1);
      }
      break;
    case "ArrowLeft":
      if (mode === "emoji") {
        e.preventDefault();
        select(selected - 1);
      }
      break;
    case "Enter":
      e.preventDefault();
      rows[selected]?.act();
      break;
    case "Delete":
      // v hledacím poli s textem zůstává Delete běžným mazáním znaků
      if (mode === "history" && search.value === "") {
        e.preventDefault();
        if (e.shiftKey) rows[selected]?.delFile?.();
        else rows[selected]?.del?.();
      }
      break;
  }
});

// ---------- životní cyklus okna ----------

const resetView = (requested: Mode) => {
  settingsOpen = false;
  clearError();
  disarm();
  invoke<View>("get_settings")
    .then((v) => {
      setView(v);
      const en = enabledModes();
      const m = en.includes(requested) ? requested : (en[0] ?? "history");
      applyStart(m);
      setMode(m);
    })
    .catch(showError);
};

listen<string>("history-changed", () => void load(false)).catch(showError);
listen<string>("popup-shown", (e) => resetView(asMode(e.payload))).catch(showError);
listen("settings-changed", () => void refreshView()).catch(showError);
listen<{ mode: string; focused: boolean }>("hotkey-while-open", (e) => {
  const requested = asMode(e.payload.mode);
  const m = enabledModes().includes(requested) ? requested : mode;
  if (e.payload.focused && (isLocked() || (m === mode && !settingsOpen))) {
    hidePopup();
    return;
  }
  settingsOpen = false;
  applyMode();
  if (!isLocked() && m !== mode) {
    applyStart(m);
    setMode(m);
  }
}).catch(showError);
window.addEventListener("focus", focusActive);
const typeIntoSearch = (text: string) => {
  search.value += text;
  search.dispatchEvent(new Event("input", { bubbles: true }));
};

const isEditable = (el: Element | null): el is HTMLInputElement | HTMLTextAreaElement =>
  el instanceof HTMLTextAreaElement ||
  (el instanceof HTMLInputElement &&
    !el.readOnly &&
    ["text", "password", "search", "url"].includes(el.type));

/** Úprava textového pole klávesami z hooku (okno nemá fokus, takže nepřijdou jako běžné události). */
const editField = (el: HTMLInputElement | HTMLTextAreaElement, k: NavKey): boolean => {
  if (k.ctrl) return false;
  const len = el.value.length;
  const start = el.selectionStart ?? len;
  const end = el.selectionEnd ?? start;
  const changed = () => el.dispatchEvent(new Event("input", { bubbles: true }));
  const caret = (pos: number) => el.setSelectionRange(pos, pos);
  if (k.text) {
    el.setRangeText(k.text, start, end, "end");
    changed();
    return true;
  }
  switch (k.key) {
    case "Backspace":
      if (start !== end) el.setRangeText("", start, end, "end");
      else if (start > 0) el.setRangeText("", start - 1, start, "end");
      changed();
      return true;
    case "Delete":
      if (start !== end) el.setRangeText("", start, end, "end");
      else if (start < len) el.setRangeText("", start, start + 1, "end");
      changed();
      return true;
    case "ArrowLeft":
      caret(start !== end ? start : Math.max(0, start - 1));
      return true;
    case "ArrowRight":
      caret(start !== end ? end : Math.min(len, end + 1));
      return true;
    case "Home":
      caret(0);
      return true;
    case "End":
      caret(len);
      return true;
    case "Enter":
      el.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
      return true;
    default:
      return false;
  }
};

const handleNavKey = (k: NavKey) => {
  const active = document.activeElement;
  if (active !== search && isEditable(active) && editField(active, k)) return;
  if (isLocked() || setupNeeded()) {
    if (k.key === "Escape") hidePopup();
    return;
  }
  if (!k.ctrl && k.text) {
    typeIntoSearch(k.text);
    return;
  }
  if (!k.ctrl && k.key === "Backspace") {
    search.value = search.value.slice(0, -1);
    search.dispatchEvent(new Event("input", { bubbles: true }));
    return;
  }
  document.dispatchEvent(
    new KeyboardEvent("keydown", { key: k.key, ctrlKey: k.ctrl, shiftKey: k.shift, bubbles: true, cancelable: true }),
  );
};

listen<NavKey>("nav-key", (e) => handleNavKey(e.payload)).catch(showError);
listen<boolean>("kbd-capture", (e) => {
  capture = e.payload;
  kbdHint.hidden = !capture || isLocked() || setupNeeded();
}).catch(showError);

// pole, do kterých se píše, potřebují opravdový fokus okna
document.addEventListener("focusin", (e) => {
  const t = e.target;
  if (!capture || t === search || isEditable(t as Element | null)) return;
  if (t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement) {
    invoke("popup_activate").catch(showError);
  }
});

wzGo.addEventListener("click", () => {
  const enabled = {
    history: wz.history.checked,
    emoji: wz.emoji.checked,
    symbols: wz.symbols.checked,
    snippets: wz.snippets.checked,
  };
  invoke<View>("finish_setup", { enabled, autostart: wz.autostart.checked })
    .then((v) => {
      clearError();
      setView(v);
      resetView("history");
    })
    .catch(showError);
});

const showRecovery = (key: string) => {
  recoveryKeyEl.textContent = key;
  recoveryShow.hidden = false;
};
const hideRecovery = () => {
  recoveryKeyEl.textContent = "";
  recoveryShow.hidden = true;
};

recoveryCopy.addEventListener("click", () => {
  invoke("copy_secret", { text: recoveryKeyEl.textContent ?? "" })
    .then(() => {
      recoveryCopy.textContent = "Zkopírováno";
      window.setTimeout(() => (recoveryCopy.textContent = "Zkopírovat"), 2000);
    })
    .catch(showError);
});
recoveryOk.addEventListener("click", hideRecovery);

pwRecovery.addEventListener("click", () => {
  invoke<string>("regenerate_recovery").then(showRecovery).catch(showError);
});

forgotBtn.addEventListener("click", () => {
  recoverBox.hidden = !recoverBox.hidden;
});

recGo.addEventListener("click", () => {
  const recoveryKey = recKey.value;
  const newPassword = recNew.value;
  recKey.value = "";
  recNew.value = "";
  invoke<WithRecovery>("recover_password", { recoveryKey, newPassword })
    .then((r) => {
      clearError();
      setView(r.view);
      recoverBox.hidden = true;
      toggleSettings(true);
      showPage("security");
      showRecovery(r.recovery_key);
      refresh();
    })
    .catch(showError);
});

clearBtn.textContent = CLEAR_LABEL;
showPage(null);
renderChips();
resetView("history");
invoke<FavCats>("get_fav_cats")
  .then((c) => {
    favCats = c;
  })
  .catch(showError);
loadLayout();