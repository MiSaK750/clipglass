const WINDOWS_CSS = `
:root {
  color-scheme: dark;
  --text: #ffffff;
  --neon: #60cdff;
  --neon-soft: rgba(96, 205, 255, 0.35);
  --w-bg: rgba(32, 32, 32, 0.88);
  --w-surface: rgba(255, 255, 255, 0.06);
  --w-surface-2: rgba(255, 255, 255, 0.1);
  --w-field: rgba(255, 255, 255, 0.07);
  --w-border: rgba(255, 255, 255, 0.1);
  --w-border-2: rgba(255, 255, 255, 0.2);
  --w-muted: rgba(255, 255, 255, 0.62);
  --w-accent-bg: rgba(96, 205, 255, 0.14);
  --w-on-accent: #000000;
  --w-danger: #ff99a4;
  --w-star: #fce100;
  --w-scroll: rgba(255, 255, 255, 0.3);
  --w-option: #2b2b2b;
}
@media (prefers-color-scheme: light) {
  :root {
    color-scheme: light;
    --text: #1b1b1b;
    --neon: #005fb8;
    --neon-soft: rgba(0, 95, 184, 0.3);
    --w-bg: rgba(243, 243, 243, 0.92);
    --w-surface: rgba(255, 255, 255, 0.7);
    --w-surface-2: rgba(255, 255, 255, 0.95);
    --w-field: rgba(255, 255, 255, 0.85);
    --w-border: rgba(0, 0, 0, 0.09);
    --w-border-2: rgba(0, 0, 0, 0.2);
    --w-muted: rgba(0, 0, 0, 0.6);
    --w-accent-bg: rgba(0, 95, 184, 0.1);
    --w-on-accent: #ffffff;
    --w-danger: #c42b1c;
    --w-star: #c19c00;
    --w-scroll: rgba(0, 0, 0, 0.3);
    --w-option: #ffffff;
  }
}

html, body { font-family: "Segoe UI Variable Text", "Segoe UI", sans-serif; color: var(--text); }

body .panel {
  background: var(--w-bg);
  border: 1px solid var(--w-border-2);
  border-radius: 8px;
  box-shadow: none;
  gap: 10px;
}

/* pole */
body .search, body input.hotkey, body select, body .inline-input,
body input[type="number"], body input[type="password"] {
  background: var(--w-field);
  border: 1px solid var(--w-border);
  border-bottom: 2px solid var(--w-border-2);
  border-radius: 4px;
  color: var(--text);
  box-shadow: none;
}
body .search:focus, body input.hotkey:focus, body select:focus, body .inline-input:focus,
body input[type="number"]:focus, body input[type="password"]:focus {
  border-color: var(--w-border);
  border-bottom-color: var(--neon);
  box-shadow: none;
}
body .search::placeholder, body .inline-input::placeholder { color: var(--w-muted); }
body option { background: var(--w-option); color: var(--text); }

/* tlačítka */
body button {
  background: var(--w-surface);
  border: 1px solid var(--w-border);
  border-radius: 4px;
  color: var(--text);
  box-shadow: none;
}
body button:hover { background: var(--w-surface-2); border-color: var(--w-border-2); box-shadow: none; }
body button.danger:hover, body .item .delfile:hover {
  color: var(--w-danger);
  border-color: var(--w-danger);
  box-shadow: none;
}

/* záložky a podkategorie */
body .tab { background: transparent; border-color: transparent; }
body .tab:hover { background: var(--w-surface); }
body .tab.active {
  background: var(--w-surface);
  border-color: var(--w-border);
  box-shadow: inset 0 -2px 0 var(--neon);
}
body .chip { border-radius: 4px; background: var(--w-surface); }
body .chip.active { background: var(--w-accent-bg); border-color: var(--neon); box-shadow: none; }

/* položky */
body .item { background: transparent; border: 1px solid transparent; border-radius: 4px; }
body .item.selected {
  background: var(--w-surface-2);
  border-color: transparent;
  box-shadow: inset 3px 0 0 var(--neon);
}
body .item.cell.selected { box-shadow: inset 0 0 0 2px var(--neon); }
body .item.empty { background: transparent; box-shadow: none; }
body .item .thumb { border-radius: 4px; }
body .actions button { background: transparent; border-color: transparent; }
body .item.image .actions button { background: rgba(0, 0, 0, 0.6); color: #ffffff; }
body .fav-btn.on, body .item.faved.cell::after, body .item.sym.faved::after { color: var(--w-star); }
body .cat-head {
  color: var(--w-muted);
  text-transform: none;
  letter-spacing: 0;
  font-weight: 600;
  border-bottom: 1px solid var(--w-border);
}
body mark { background: var(--w-accent-bg); box-shadow: inset 0 -2px 0 var(--neon); color: inherit; }
body .pause-banner {
  background: rgba(252, 225, 0, 0.1);
  border-color: rgba(252, 225, 0, 0.35);
  border-radius: 4px;
  color: var(--w-star);
}
body .status { color: var(--w-danger); }

/* nastavení */
body .settings h3 { color: var(--text); font-size: 14px; font-weight: 600; }
body .mod, body .snippet-form {
  background: var(--w-surface);
  border: 1px solid var(--w-border);
  border-radius: 8px;
}
body .snippet-form { border-color: var(--neon); }
body .ign-item { background: var(--w-surface); border-radius: 4px; }

body input[type="checkbox"] {
  background: var(--w-field);
  border: 1px solid var(--w-border-2);
  border-radius: 4px;
  box-shadow: none;
}
body input[type="checkbox"]::before { background: var(--w-on-accent); }
body input[type="checkbox"]:checked { background: var(--neon); border-color: var(--neon); box-shadow: none; }
body input[type="checkbox"]:focus-visible { box-shadow: 0 0 0 2px var(--neon-soft); }

/* posuvníky */
body .list::-webkit-scrollbar, body .settings::-webkit-scrollbar { width: 10px; }
body .list::-webkit-scrollbar-track, body .settings::-webkit-scrollbar-track { background: transparent; }
body .list::-webkit-scrollbar-thumb, body .settings::-webkit-scrollbar-thumb,
body .subtabs::-webkit-scrollbar-thumb {
  background: var(--w-scroll);
  background-clip: padding-box;
  border: 3px solid transparent;
  border-radius: 6px;
  box-shadow: none;
}
body .list::-webkit-scrollbar-thumb:hover, body .settings::-webkit-scrollbar-thumb:hover { background: var(--w-muted); background-clip: padding-box; }
body .recovery { border-color: var(--w-star); background: rgba(252, 225, 0, 0.08); border-radius: 8px; }
body .recovery code { background: var(--w-field); border-radius: 4px; }
body button.link { background: transparent; border: 0; }
`;

const WEB_CSS = `
:root {
  color-scheme: dark;
  --text: #e2e8f0;
  --neon: #818cf8;
  --neon-soft: rgba(129, 140, 248, 0.35);
  --x-bg: #0f172a;
  --x-surface: #1e293b;
  --x-surface-2: #273449;
  --x-border: #334155;
  --x-muted: #94a3b8;
  --x-accent: #6366f1;
  --x-ring: rgba(99, 102, 241, 0.35);
  --x-on-accent: #ffffff;
  --x-mark: rgba(250, 204, 21, 0.35);
  --x-danger: #f87171;
  --x-star: #fbbf24;
  --x-scroll: #475569;
}
@media (prefers-color-scheme: light) {
  :root {
    color-scheme: light;
    --text: #0f172a;
    --neon: #4f46e5;
    --neon-soft: rgba(79, 70, 229, 0.3);
    --x-bg: #ffffff;
    --x-surface: #f1f5f9;
    --x-surface-2: #e2e8f0;
    --x-border: #cbd5e1;
    --x-muted: #64748b;
    --x-accent: #4f46e5;
    --x-ring: rgba(79, 70, 229, 0.25);
    --x-mark: #fde68a;
    --x-danger: #dc2626;
    --x-star: #d97706;
    --x-scroll: #cbd5e1;
  }
}

html, body {
  background: var(--x-bg);
  font-family: Inter, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif;
  color: var(--text);
}
body::after {
  content: "";
  position: fixed;
  inset: 0;
  border: 1px solid var(--x-border);
  pointer-events: none;
}
body .panel {
  background: transparent;
  border: 0;
  border-radius: 0;
  box-shadow: none;
  padding: 16px;
  gap: 12px;
}

/* pole */
body .search, body input.hotkey, body select, body .inline-input,
body input[type="number"], body input[type="password"] {
  background: var(--x-bg);
  border: 1px solid var(--x-border);
  border-radius: 8px;
  color: var(--text);
  box-shadow: none;
}
body .search:focus, body input.hotkey:focus, body select:focus, body .inline-input:focus,
body input[type="number"]:focus, body input[type="password"]:focus {
  border-color: var(--x-accent);
  box-shadow: 0 0 0 3px var(--x-ring);
}
body .search::placeholder, body .inline-input::placeholder { color: var(--x-muted); }
body option { background: var(--x-surface); color: var(--text); }

/* tlačítka */
body button {
  background: var(--x-surface);
  border: 1px solid var(--x-border);
  border-radius: 8px;
  color: var(--text);
  font-weight: 500;
  box-shadow: none;
}
body button:hover { background: var(--x-surface-2); border-color: var(--x-muted); box-shadow: none; }
body button.danger:hover, body .item .delfile:hover {
  color: var(--x-danger);
  border-color: var(--x-danger);
  box-shadow: none;
}
body .tab.active, body .chip.active {
  background: var(--x-accent);
  border-color: var(--x-accent);
  color: var(--x-on-accent);
  box-shadow: none;
}
body .s-link { display: flex; justify-content: space-between; align-items: center; }
body .s-link::after { content: "›"; opacity: 0.5; font-size: 18px; }

/* položky */
body .item {
  background: var(--x-surface);
  border: 1px solid var(--x-border);
  border-radius: 10px;
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.12);
}
body .item.selected {
  background: var(--x-surface);
  border-color: var(--x-accent);
  box-shadow: 0 0 0 3px var(--x-ring);
}
body .item.empty { background: transparent; border-style: dashed; box-shadow: none; }
body .item.more { color: var(--neon); }
body .item .thumb { border-radius: 8px; }
body .actions button { background: transparent; border-color: transparent; }
body .item.image .actions button { background: rgba(15, 23, 42, 0.7); color: #ffffff; }
body .fav-btn.on, body .item.faved.cell::after, body .item.sym.faved::after { color: var(--x-star); }
body .cat-head {
  color: var(--x-muted);
  font-weight: 600;
  border-bottom: 1px solid var(--x-border);
}
body mark { background: var(--x-mark); color: inherit; box-shadow: none; }
body .pause-banner {
  background: rgba(251, 191, 36, 0.12);
  border-color: rgba(251, 191, 36, 0.4);
  border-radius: 8px;
  color: var(--x-star);
}
body .status { color: var(--x-danger); }

/* nastavení */
body .settings h3 { color: var(--text); font-size: 14px; font-weight: 600; }
body .mod, body .snippet-form {
  background: var(--x-surface);
  border: 1px solid var(--x-border);
  border-radius: 10px;
}
body .snippet-form { border-color: var(--x-accent); }
body .ign-item { background: var(--x-surface); border-radius: 8px; }

body input[type="checkbox"] {
  background: var(--x-bg);
  border: 1px solid var(--x-border);
  border-radius: 5px;
  box-shadow: none;
}
body input[type="checkbox"]::before { background: var(--x-on-accent); }
body input[type="checkbox"]:checked { background: var(--x-accent); border-color: var(--x-accent); box-shadow: none; }
body input[type="checkbox"]:focus-visible { box-shadow: 0 0 0 3px var(--x-ring); }

/* posuvníky */
body .list::-webkit-scrollbar, body .settings::-webkit-scrollbar { width: 8px; }
body .list::-webkit-scrollbar-track, body .settings::-webkit-scrollbar-track { background: transparent; }
body .list::-webkit-scrollbar-thumb, body .settings::-webkit-scrollbar-thumb,
body .subtabs::-webkit-scrollbar-thumb {
  background: var(--x-scroll);
  border: 0;
  border-radius: 999px;
  box-shadow: none;
}

body .recovery { border-color: var(--x-star); background: rgba(251, 191, 36, 0.1); border-radius: 10px; }
body .recovery code { background: var(--x-bg); border: 1px solid var(--x-border); border-radius: 8px; }
body button.link { background: transparent; border: 0; box-shadow: none; }
`;

export const THEMES: Record<string, { name: string; css: string }> = {
  default: { name: "Výchozí (sklo + neon)", css: "" },
  windows: { name: "Windows 11", css: WINDOWS_CSS },
  web: { name: "Webový", css: WEB_CSS },
};