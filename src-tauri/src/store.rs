use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use aes_gcm_siv::{
    Aes256GcmSiv, Nonce,
    aead::{Aead, KeyInit},
};
use argon2::Argon2;
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

pub const KIND_TEXT: &str = "text";
/// content = cesta k souboru
pub const KIND_IMAGE: &str = "image";
/// content = token, samotná data jsou jen v RAM (po restartu zmizí)
pub const KIND_RAM: &str = "ram-image";

const MIN_ITEMS: usize = 50;
const MAX_ITEMS_LIMIT: usize = 50_000;
const MIN_TEXT_KB: usize = 1;
const MAX_TEXT_KB_LIMIT: usize = 10_000;
const MIN_RAM_MB: usize = 10;
const MAX_RAM_MB_LIMIT: usize = 2000;
const MIN_PASSWORD_LEN: usize = 6;
const PENDING_MAX: usize = 50;
const THUMBS_MAX: usize = 300;
const CHECK_PLAINTEXT: &str = "clipglass-ok";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS items (
    id      INTEGER PRIMARY KEY,
    kind    TEXT    NOT NULL,
    content TEXT    NOT NULL,
    used_at INTEGER NOT NULL,
    UNIQUE (kind, content)
);
CREATE INDEX IF NOT EXISTS idx_items_used ON items (used_at DESC);
CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS snippets (
    id      INTEGER PRIMARY KEY,
    abbr    TEXT    NOT NULL,
    content TEXT    NOT NULL,
    pos     INTEGER NOT NULL DEFAULT 0
);
";

const MAX_PRESETS: usize = 50;
const BUILTIN_THEMES: [&str; 3] = ["default", "windows", "web"];

const RECOVERY_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

fn new_recovery_key() -> Result<String, String> {
    let mut raw = [0u8; 20];
    getrandom::fill(&mut raw).map_err(err)?;
    let chars: Vec<char> = raw
        .iter()
        .map(|b| RECOVERY_ALPHABET[usize::from(b & 31)] as char)
        .collect();
    Ok(chars
        .chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-"))
}

fn normalize_recovery(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Uloží klíč k datům zašifrovaný obnovovacím klíčem.
fn write_recovery(conn: &Connection, key: &Key, recovery: &str) -> Result<(), String> {
    let salt = random_salt()?;
    let kek = derive_key(&normalize_recovery(recovery), &salt)?;
    let blob = encrypt(&kek, &B64.encode(key))?;
    meta_set(conn, "recovery_salt", &B64.encode(salt))?;
    meta_set(conn, "recovery_blob", &blob)
}

#[derive(Clone, Serialize, Deserialize)]
pub struct UserPreset {
    pub id: String,
    pub name: String,
    pub base: String,
    pub css: String,
}

fn preset_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("u_{nanos:x}")
}

type Key = [u8; 32];

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> Result<i64, String> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(err)?
        .as_millis() as i64)
}

fn default_max_items() -> usize {
    5000
}
fn default_max_text_kb() -> usize {
    1000
}
fn default_max_ram_mb() -> usize {
    100
}

fn default_theme() -> String {
    "default".to_string()
}

const MAX_CSS_CHARS: usize = 100_000;

#[derive(Clone, Serialize, Deserialize)]
pub struct Ui {
    /// modul → "remember" nebo id podkategorie, na které se okno otevře
    #[serde(default)]
    pub start: HashMap<String, String>,
    #[serde(default = "default_true")]
    pub wheel_chips: bool,
    /// id předvolby vzhledu (default | windows | web | id vlastního presetu)
    #[serde(default = "default_theme")]
    pub theme: String,
    /// zastaralé, používá se jen pro převod na preset
    #[serde(default)]
    pub custom_css: String,
    #[serde(default)]
    pub presets: Vec<UserPreset>,
    #[serde(default)]
    pub no_focus: bool,
    #[serde(default)]
    pub start_on_switch: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            start: HashMap::new(),
            wheel_chips: true,
            theme: default_theme(),
            custom_css: String::new(),
            presets: Vec::new(),
            no_focus: false,
            start_on_switch: false,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    pub persist: bool,
    pub db_path: PathBuf,
    #[serde(default = "default_max_items")]
    pub max_items: usize,
    #[serde(default = "default_max_text_kb")]
    pub max_text_kb: usize,
    #[serde(default = "default_max_ram_mb")]
    pub max_ram_mb: usize,
    #[serde(default)]
    pub screenshot_dir: Option<PathBuf>,
    #[serde(default)]
    pub close_after: CloseAfter,
    #[serde(default = "default_modules")]
    pub modules: HashMap<String, Module>,
    #[serde(default)]
    pub ui: Ui,
    #[serde(default)]
    pub privacy: Privacy,
    #[serde(default = "default_true")] pub first_run_done: bool
}

#[derive(Serialize)]
pub struct SettingsView {
    pub persist: bool,
    pub db_path: PathBuf,
    pub max_items: usize,
    pub max_text_kb: usize,
    pub max_ram_mb: usize,
    pub screenshot_dir: Option<PathBuf>,
    pub encrypted: bool,
    pub unlocked: bool,
    pub close_after: CloseAfter,
    pub modules: HashMap<String, Module>,
    pub ui: Ui,
    pub privacy: Privacy,
    pub paused_until: Option<i64>,
    pub paused_forever: bool,
    pub first_run_done: bool,
}

#[derive(Serialize)]
pub struct Item {
    pub id: i64,
    pub kind: String,
    pub content: String,
    pub fav: bool,
    pub fav_cat: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct CloseAfter {
    pub text: bool,
    pub image: bool,
    pub emoji: bool,
    pub symbol: bool,
}

impl Default for CloseAfter {
    fn default() -> Self {
        Self { text: true, image: true, emoji: true, symbol: true }
    }
}

fn default_true() -> bool {
    true
}

pub const MODULES: [&str; 4] = ["history", "emoji", "symbols", "snippets"];

#[derive(Clone, Serialize, Deserialize)]
pub struct Module {
    pub enabled: bool,
    /// např. "Alt+KeyV"; prázdné = bez zkratky
    pub hotkey: String,
}

fn default_modules() -> HashMap<String, Module> {
    [("history", "Alt+KeyV"), ("emoji", "Alt+Period"), ("symbols", ""), ("snippets", "")]
        .into_iter()
        .map(|(k, h)| (k.to_string(), Module { enabled: true, hotkey: h.to_string() }))
        .collect()
}

#[derive(Serialize)]
pub struct Snippet {
    pub id: i64,
    pub abbr: String,
    pub content: String,
}

pub const PAUSE_FOREVER: i64 = i64::MAX;
const SEARCH_CHARS: usize = 20_000;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Privacy {
    /// konec pozastavení (ms od 1. 1. 1970), PAUSE_FOREVER = do odvolání
    #[serde(default)]
    pub pause_until: Option<i64>,
    #[serde(default)]
    pub apps: Vec<String>,
    #[serde(default)]
    pub titles: Vec<String>,
    #[serde(default)]
    pub words: Vec<String>,
    /// None = nemazat
    #[serde(default)]
    pub auto_delete_days: Option<u32>,
}

fn norm_text(s: &str) -> String {
    s.nfd().filter(|c| !is_combining_mark(*c)).collect::<String>().to_lowercase()
}

fn head(s: &str, n: usize) -> &str {
    s.char_indices().nth(n).map_or(s, |(i, _)| &s[..i])
}

fn edit_distance_le(a: &str, b: &str, max: usize) -> Option<usize> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i];
        let mut row_min = i;
        for j in 1..=b.len() {
            let v = (prev[j] + 1)
                .min(cur[j - 1] + 1)
                .min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
            cur.push(v);
            row_min = row_min.min(v);
        }
        if row_min > max {
            return None;
        }
        prev = cur;
    }
    let d = prev[b.len()];
    (d <= max).then_some(d)
}

/// Relevance: 1000 přesná shoda, 900 začátek, 800/700 obsahuje frázi, 600 všechna slova,
/// 400 a méně = podobná slova (překlepy). None = nevyhovuje.
fn score_text(hay: &str, q: &str, words: &[String]) -> Option<u32> {
    if hay == q {
        return Some(1000);
    }
    if hay.starts_with(q) {
        return Some(900);
    }
    if let Some(pos) = hay.find(q) {
        let boundary = hay[..pos].chars().next_back().map_or(true, |c| !c.is_alphanumeric());
        let base = if boundary { 800 } else { 700 };
        return Some(base - pos.min(100) as u32);
    }
    if words.len() > 1 && words.iter().all(|w| hay.contains(w.as_str())) {
        return Some(600);
    }
    let tokens: Vec<&str> = hay
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .take(500)
        .collect();
    let mut total = 0usize;
    for w in words {
        if hay.contains(w.as_str()) {
            continue;
        }
        let len = w.chars().count();
        if len < 4 {
            return None; // krátká slova bez překlepů
        }
        let max = if len >= 8 { 2 } else { 1 };
        total += tokens.iter().filter_map(|t| edit_distance_le(w, t, max)).min()?;
    }
    Some(400u32.saturating_sub(50 * total as u32).max(100))
}

fn clean_list(src: Vec<String>, lower: bool) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for s in src {
        let t = s.trim();
        if t.is_empty() {
            continue;
        }
        if t.chars().count() > 200 {
            return Err("Položka může mít nejvýš 200 znaků".into());
        }
        let t = if lower { t.to_lowercase() } else { t.to_string() };
        if !out.iter().any(|x| x.to_lowercase() == t.to_lowercase()) {
            out.push(t);
        }
    }
    if out.len() > 200 {
        return Err("Nejvýš 200 položek v seznamu".into());
    }
    Ok(out)
}

const MAX_SNIPPET_ABBR: usize = 60;
const MAX_SNIPPET_CHARS: usize = 20_000;

// ---------- šifrování ----------
// AES-256-GCM-SIV s pevným nonce: stejný text dá stejný šifrovaný zápis (kvůli
// UNIQUE a posunu duplicit nahoru), různé texty jsou bezpečně oddělené.

fn derive_key(password: &str, salt: &[u8]) -> Result<Key, String> {
    let mut key = [0u8; 32];
    Argon2::default()
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(err)?;
    Ok(key)
}

fn cipher(key: &Key) -> Result<Aes256GcmSiv, String> {
    Aes256GcmSiv::new_from_slice(key).map_err(err)
}

fn encrypt(key: &Key, plain: &str) -> Result<String, String> {
    let ct = cipher(key)?
        .encrypt(Nonce::from_slice(&[0u8; 12]), plain.as_bytes())
        .map_err(|_| "šifrování selhalo".to_string())?;
    Ok(B64.encode(ct))
}

fn decrypt(key: &Key, data: &str) -> Result<String, String> {
    let raw = B64.decode(data).map_err(err)?;
    let plain = cipher(key)?
        .decrypt(Nonce::from_slice(&[0u8; 12]), raw.as_ref())
        .map_err(|_| "dešifrování selhalo (špatné heslo nebo poškozená data)".to_string())?;
    String::from_utf8(plain).map_err(err)
}

fn random_salt() -> Result<[u8; 16], String> {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(err)?;
    Ok(salt)
}

// ---------- databáze ----------

fn ensure_column(conn: &Connection, table: &str, column: &str, ddl: &str) -> Result<(), String> {
    let exists: i64 = conn
        .query_row(
            &format!("SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name = ?1"),
            params![column],
            |r| r.get(0),
        )
        .map_err(err)?;
    if exists == 0 {
        conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {column} {ddl}"), [])
            .map_err(err)?;
    }
    Ok(())
}

fn open(s: &Settings) -> Result<Connection, String> {
    let opened = if s.persist {
        if let Some(dir) = s.db_path.parent() {
            fs::create_dir_all(dir).map_err(err)?;
        }
        Connection::open(&s.db_path)
    } else {
        Connection::open_in_memory()
    };
    let conn = opened.map_err(err)?;
    conn.execute_batch(SCHEMA).map_err(err)?;
    ensure_column(&conn, "items", "fav", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(&conn, "items", "fav_cat", "TEXT")?;
    ensure_column(&conn, "items", "fav_pos", "INTEGER NOT NULL DEFAULT 0")?;
    // obrázky jen v RAM po restartu už nemají data
    conn.execute("DELETE FROM items WHERE kind = ?1", params![KIND_RAM])
        .map_err(err)?;
    Ok(conn)
}

fn meta_get(conn: &Connection, key: &str) -> Result<Option<String>, String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| {
        r.get(0)
    })
    .optional()
    .map_err(err)
}

fn meta_set(conn: &Connection, key: &str, value: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )
    .map(|_| ())
    .map_err(err)
}

fn prune(conn: &Connection, max_items: usize) -> Result<(), String> {
    conn.execute(
        "DELETE FROM items WHERE fav = 0 AND id NOT IN
         (SELECT id FROM items WHERE fav = 0 ORDER BY used_at DESC, id DESC LIMIT ?1)",
        params![max_items as i64],
    )
    .map(|_| ())
    .map_err(err)
}

/// Přepíše obsah všech řádků (šifrování / dešifrování) v jedné transakci.
/// Tokeny obrázků v RAM se nešifrují.
fn convert_all(tx: &Transaction, f: impl Fn(&str) -> Result<String, String>) -> Result<(), String> {
    let rows: Vec<(i64, String)> = {
        let mut stmt = tx
            .prepare("SELECT id, content FROM items WHERE kind <> ?1")
            .map_err(err)?;
        let mapped = stmt
            .query_map(params![KIND_RAM], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(err)?;
        let collected = mapped.collect::<Result<Vec<_>, _>>().map_err(err)?;
        collected
    };
    for (id, text) in rows {
        let out = f(&text)?;
        tx.execute("UPDATE items SET content = ?1 WHERE id = ?2", params![out, id])
            .map_err(err)?;
    }

    let snippets: Vec<(i64, String, String)> = {
        let mut stmt = tx.prepare("SELECT id, abbr, content FROM snippets").map_err(err)?;
        let mapped = stmt
            .query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })
            .map_err(err)?;
        let collected = mapped.collect::<Result<Vec<_>, _>>().map_err(err)?;
        collected
    };
    for (id, abbr, content) in snippets {
        tx.execute(
            "UPDATE snippets SET abbr = ?1, content = ?2 WHERE id = ?3",
            params![f(&abbr)?, f(&content)?, id],
        )
        .map_err(err)?;
    }
    Ok(())
}

/// Smaže záznamy obrázků, jejichž soubor už neexistuje.
fn purge_missing(conn: &Connection, key: Option<&Key>) -> Result<(), String> {
    let rows: Vec<(i64, String)> = {
        let mut stmt = conn
            .prepare("SELECT id, content FROM items WHERE kind = ?1")
            .map_err(err)?;
        let mapped = stmt
            .query_map(params![KIND_IMAGE], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(err)?;
        let collected = mapped.collect::<Result<Vec<_>, _>>().map_err(err)?;
        collected
    };
    for (id, stored) in rows {
        let path = match key {
            Some(k) => match decrypt(k, &stored) {
                Ok(p) => p,
                Err(_) => continue,
            },
            None => stored,
        };
        // Ok(false) = soubor opravdu neexistuje; chyba přístupu záznam nemaže
        if matches!(Path::new(&path).try_exists(), Ok(false)) {
            conn.execute("DELETE FROM items WHERE id = ?1", params![id])
                .map_err(err)?;
        }
    }
    Ok(())
}

pub struct Store {
    conn: Mutex<Connection>,
    settings: Mutex<Settings>,
    settings_file: PathBuf,
    key: Mutex<Option<Key>>,
    pending: Mutex<Vec<(String, String)>>,
    ram: Mutex<HashMap<String, Vec<u8>>>,
    claimed: Mutex<HashSet<String>>,
    thumbs: Mutex<HashMap<String, String>>,
    ignore_until: Mutex<Option<Instant>>,
    hide_block_until: Mutex<Option<Instant>>,
    /// true během dialogu, aby se okno neschovalo při ztrátě fokusu
    pub suppress_hide: AtomicBool,
    last_source: Mutex<Option<String>>,
}

impl Store {
    pub fn init(app: &AppHandle) -> Result<Self, String> {
        let settings_file = app
            .path()
            .app_config_dir()
            .map_err(err)?
            .join("settings.json");
        let default = Settings {
            persist: true,
            db_path: app.path().app_data_dir().map_err(err)?.join("history.db"),
            max_items: default_max_items(),
            max_text_kb: default_max_text_kb(),
            max_ram_mb: default_max_ram_mb(),
            screenshot_dir: None,
            close_after: CloseAfter::default(),
            modules: default_modules(),
            ui: Ui::default(),
            privacy: Privacy::default(),
            first_run_done: false,
        };

        let mut settings = match fs::read_to_string(&settings_file) {
            Ok(text) => serde_json::from_str::<Settings>(&text).unwrap_or_else(|e| {
                eprintln!("poškozený settings.json, používám výchozí: {e}");
                default.clone()
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => default.clone(),
            Err(e) => {
                eprintln!("settings.json nelze číst: {e}");
                default.clone()
            }
        };
        if settings.screenshot_dir.is_none() {
            settings.screenshot_dir = app.path().picture_dir().ok().map(|p| p.join("Screenshots"));
        }

        if !settings.ui.custom_css.is_empty() {
            let base = if BUILTIN_THEMES.contains(&settings.ui.theme.as_str()) {
                settings.ui.theme.clone()
            } else {
                default_theme()
            };
            let id = preset_id();
            settings.ui.presets.push(UserPreset {
                id: id.clone(),
                name: "Moje CSS".to_string(),
                base,
                css: std::mem::take(&mut settings.ui.custom_css),
            });
            settings.ui.theme = id;
        }

        let conn = match open(&settings) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("nelze otevřít databázi, používám paměť: {e}");
                open(&Settings {
                    persist: false,
                    ..settings.clone()
                })?
            }
        };

        Ok(Self {
            conn: Mutex::new(conn),
            settings: Mutex::new(settings),
            settings_file,
            key: Mutex::new(None),
            pending: Mutex::new(Vec::new()),
            ram: Mutex::new(HashMap::new()),
            claimed: Mutex::new(HashSet::new()),
            thumbs: Mutex::new(HashMap::new()),
            ignore_until: Mutex::new(None),
            suppress_hide: AtomicBool::new(false),
            hide_block_until: Mutex::new(None),
            last_source: Mutex::new(None),
        })
    }

    // pořadí zamykání: conn → key / ram; settings a pending se nedrží současně s nimi
    fn conn(&self) -> MutexGuard<'_, Connection> {
        lock(&self.conn)
    }
    fn cfg(&self) -> MutexGuard<'_, Settings> {
        lock(&self.settings)
    }
    fn key(&self) -> MutexGuard<'_, Option<Key>> {
        lock(&self.key)
    }
    fn pending(&self) -> MutexGuard<'_, Vec<(String, String)>> {
        lock(&self.pending)
    }

    pub fn no_focus(&self) -> bool {
        self.cfg().ui.no_focus
    }

    pub fn module_enabled(&self, name: &str) -> bool {
        self.cfg().modules.get(name).map_or(true, |m| m.enabled)
    }

    pub fn complete_setup(&self) -> Result<(), String> {
        let mut s = self.settings();
        s.first_run_done = true;
        self.save(&s)?;
        *self.cfg() = s;
        Ok(())
    }

    pub fn settings(&self) -> Settings {
        self.cfg().clone()
    }

    pub fn max_text_bytes(&self) -> usize {
        self.cfg().max_text_kb * 1024
    }

    pub fn screenshot_dir(&self) -> Option<PathBuf> {
        self.cfg().screenshot_dir.clone()
    }

    pub fn view(&self) -> Result<SettingsView, String> {
        let s = self.settings();
        let now = now_ms()?;
        let (paused_until, paused_forever) = match s.privacy.pause_until {
            Some(u) if u == PAUSE_FOREVER => (None, true),
            Some(u) if u > now => (Some(u), false),
            _ => (None, false),
        };
        let encrypted = meta_get(&self.conn(), "salt")?.is_some();
        let unlocked = encrypted && self.key().is_some();
        Ok(SettingsView {
            persist: s.persist,
            db_path: s.db_path,
            max_items: s.max_items,
            max_text_kb: s.max_text_kb,
            max_ram_mb: s.max_ram_mb,
            screenshot_dir: s.screenshot_dir,
            close_after: s.close_after,
            modules: s.modules,
            ui: s.ui,
            privacy: s.privacy,
            paused_until,
            paused_forever,
            encrypted,
            unlocked,
            first_run_done: s.first_run_done,
        })
    }

    /// Nový obnovovací klíč (starý přestane platit). Jen u odemčené databáze.
    pub fn regenerate_recovery(&self) -> Result<String, String> {
        let conn = self.conn();
        if meta_get(&conn, "salt")?.is_none() {
            return Err("Databáze není chráněná heslem".into());
        }
        let key: Option<Key> = *self.key();
        let key = key.ok_or("Databáze je zamčená")?;
        let recovery = new_recovery_key()?;
        write_recovery(&conn, &key, &recovery)?;
        Ok(recovery)
    }

    /// Obnoví přístup obnovovacím klíčem, nastaví nové heslo a vrátí nový obnovovací klíč.
    pub fn recover_password(&self, recovery_key: &str, new_password: &str) -> Result<String, String> {
        if new_password.chars().count() < MIN_PASSWORD_LEN {
            return Err(format!("Heslo musí mít aspoň {MIN_PASSWORD_LEN} znaků"));
        }
        let mut conn = self.conn();
        let (Some(rsalt), Some(blob), Some(check)) = (
            meta_get(&conn, "recovery_salt")?,
            meta_get(&conn, "recovery_blob")?,
            meta_get(&conn, "check")?,
        ) else {
            return Err("Obnovovací klíč není nastaven".into());
        };
        let salt = B64.decode(rsalt).map_err(err)?;
        let kek = derive_key(&normalize_recovery(recovery_key), &salt)?;
        let old_b64 = decrypt(&kek, &blob).map_err(|_| "Špatný obnovovací klíč".to_string())?;
        let old_key: Key = B64
            .decode(old_b64)
            .map_err(err)?
            .try_into()
            .map_err(|_| "Poškozený obnovovací klíč".to_string())?;
        match decrypt(&old_key, &check) {
            Ok(plain) if plain == CHECK_PLAINTEXT => {}
            _ => return Err("Obnovovací klíč nesedí k této databázi".into()),
        }

        let new_salt = random_salt()?;
        let new_key = derive_key(new_password, &new_salt)?;
        let new_recovery = new_recovery_key()?;
        let tx = conn.transaction().map_err(err)?;
        convert_all(&tx, |stored| encrypt(&new_key, &decrypt(&old_key, stored)?))?;
        meta_set(&tx, "salt", &B64.encode(new_salt))?;
        meta_set(&tx, "check", &encrypt(&new_key, CHECK_PLAINTEXT)?)?;
        write_recovery(&tx, &new_key, &new_recovery)?;
        tx.commit().map_err(err)?;

        *self.key() = Some(new_key);
        drop(conn);
        self.flush_pending();
        Ok(new_recovery)
    }

    fn save(&self, s: &Settings) -> Result<(), String> {
        let json = serde_json::to_string_pretty(s).map_err(err)?;
        if let Some(dir) = self.settings_file.parent() {
            fs::create_dir_all(dir).map_err(err)?;
        }
        fs::write(&self.settings_file, json).map_err(err)
    }

    /// Nejdřív otevře novou databázi, až potom přepne (při chybě zůstane stará).
    pub fn apply(&self, new: Settings) -> Result<(), String> {
        let conn = open(&new)?;
        self.save(&new)?;
        *self.conn() = conn;
        *self.key() = None;
        self.pending().clear();
        lock(&self.ram).clear();
        lock(&self.thumbs).clear();
        lock(&self.claimed).clear();
        *self.cfg() = new;
        Ok(())
    }

    pub fn set_limits(
        &self,
        max_items: usize,
        max_text_kb: usize,
        max_ram_mb: usize,
    ) -> Result<(), String> {
        if !(MIN_ITEMS..=MAX_ITEMS_LIMIT).contains(&max_items) {
            return Err(format!(
                "Počet položek musí být {MIN_ITEMS}–{MAX_ITEMS_LIMIT}"
            ));
        }
        if !(MIN_TEXT_KB..=MAX_TEXT_KB_LIMIT).contains(&max_text_kb) {
            return Err(format!(
                "Velikost textu musí být {MIN_TEXT_KB}–{MAX_TEXT_KB_LIMIT} KB"
            ));
        }
        if !(MIN_RAM_MB..=MAX_RAM_MB_LIMIT).contains(&max_ram_mb) {
            return Err(format!(
                "Paměť pro obrázky musí být {MIN_RAM_MB}–{MAX_RAM_MB_LIMIT} MB"
            ));
        }
        let mut s = self.settings();
        s.max_items = max_items;
        s.max_text_kb = max_text_kb;
        s.max_ram_mb = max_ram_mb;
        self.save(&s)?;
        *self.cfg() = s;

        let conn = self.conn();
        self.prune_and_sync(&conn, max_items)?;
        self.evict_ram(&conn, "")
    }

    pub fn set_screenshot_dir(&self, dir: PathBuf) -> Result<(), String> {
        if !dir.is_dir() {
            return Err("Vybraná složka neexistuje".into());
        }
        let mut s = self.settings();
        s.screenshot_dir = Some(dir);
        self.save(&s)?;
        *self.cfg() = s;
        Ok(())
    }

    pub fn select_theme(&self, id: &str) -> Result<(), String> {
        let mut s = self.settings();
        if !BUILTIN_THEMES.contains(&id) && !s.ui.presets.iter().any(|p| p.id == id) {
            return Err("Vzhled neexistuje".into());
        }
        s.ui.theme = id.to_string();
        self.save(&s)?;
        *self.cfg() = s;
        Ok(())
    }

    /// id None = nový preset (a hned se vybere)
    pub fn save_preset(
        &self,
        id: Option<&str>,
        name: &str,
        base: &str,
        css: &str,
    ) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return Err("Název presetu musí mít 1–40 znaků".into());
        }
        if !BUILTIN_THEMES.contains(&base) {
            return Err("Neplatný základ vzhledu".into());
        }
        if css.chars().count() > MAX_CSS_CHARS {
            return Err(format!("CSS může mít nejvýš {MAX_CSS_CHARS} znaků"));
        }
        let mut s = self.settings();
        if s
            .ui
            .presets
            .iter()
            .any(|p| Some(p.id.as_str()) != id && p.name.to_lowercase() == name.to_lowercase())
        {
            return Err("Preset s tímto názvem už existuje".into());
        }
        match id {
            Some(id) => {
                let p = s
                    .ui
                    .presets
                    .iter_mut()
                    .find(|p| p.id == id)
                    .ok_or("Preset neexistuje")?;
                p.name = name.to_string();
                p.base = base.to_string();
                p.css = css.to_string();
            }
            None => {
                if s.ui.presets.len() >= MAX_PRESETS {
                    return Err(format!("Nejvýš {MAX_PRESETS} vlastních presetů"));
                }
                let new_id = preset_id();
                s.ui.presets.push(UserPreset {
                    id: new_id.clone(),
                    name: name.to_string(),
                    base: base.to_string(),
                    css: css.to_string(),
                });
                s.ui.theme = new_id;
            }
        }
        self.save(&s)?;
        *self.cfg() = s;
        Ok(())
    }

    pub fn delete_preset(&self, id: &str) -> Result<(), String> {
        let mut s = self.settings();
        let before = s.ui.presets.len();
        s.ui.presets.retain(|p| p.id != id);
        if s.ui.presets.len() == before {
            return Err("Preset neexistuje".into());
        }
        if s.ui.theme == id {
            s.ui.theme = default_theme();
        }
        self.save(&s)?;
        *self.cfg() = s;
        Ok(())
    }

    // ---------- položky ----------

    fn prune_and_sync(&self, conn: &Connection, max_items: usize) -> Result<(), String> {
        prune(conn, max_items)?;
        self.sync_ram(conn)
    }

    /// Zahodí data obrázků v RAM, ke kterým už neexistuje záznam v databázi.
    fn sync_ram(&self, conn: &Connection) -> Result<(), String> {
        let mut stmt = conn
            .prepare("SELECT content FROM items WHERE kind = ?1")
            .map_err(err)?;
        let live = stmt
            .query_map(params![KIND_RAM], |r| r.get::<_, String>(0))
            .map_err(err)?
            .collect::<Result<HashSet<_>, _>>()
            .map_err(err)?;
        lock(&self.ram).retain(|token, _| live.contains(token));
        Ok(())
    }

    /// Při překročení limitu maže nejstarší obrázky z RAM (kromě `keep`).
    fn evict_ram(&self, conn: &Connection, keep: &str) -> Result<(), String> {
        let limit = self.cfg().max_ram_mb * 1_048_576;
        let mut ram = lock(&self.ram);
        let mut total: usize = ram.values().map(Vec::len).sum();
        if total <= limit {
            return Ok(());
        }
        let oldest: Vec<(i64, String)> = {
            let mut stmt = conn
                .prepare(
                    "SELECT id, content FROM items WHERE kind = ?1 ORDER BY used_at ASC, id ASC",
                )
                .map_err(err)?;
            let mapped = stmt
                .query_map(params![KIND_RAM], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(err)?;
            let collected = mapped.collect::<Result<Vec<_>, _>>().map_err(err)?;
            collected
        };
        for (id, token) in oldest {
            if total <= limit {
                break;
            }
            if token == keep {
                continue;
            }
            if let Some(bytes) = ram.remove(&token) {
                total -= bytes.len();
            }
            conn.execute("DELETE FROM items WHERE id = ?1", params![id])
                .map_err(err)?;
        }
        Ok(())
    }

    /// Nová položka, nebo posun existující nahoru. U zamčené databáze počká ve frontě.
    pub fn add(&self, kind: &str, content: &str) -> Result<(), String> {
        let max_items = self.cfg().max_items;
        let now = now_ms()?;

        let conn = self.conn();
        let encrypted = kind != KIND_RAM && meta_get(&conn, "salt")?.is_some();
        let stored = if encrypted {
            let key: Option<Key> = *self.key();
            let Some(key) = key else {
                let mut queue = self.pending();
                if queue.len() >= PENDING_MAX {
                    queue.remove(0);
                }
                queue.push((kind.to_string(), content.to_string()));
                return Ok(());
            };
            encrypt(&key, content)?
        } else {
            content.to_string()
        };

        conn.execute(
            "INSERT INTO items (kind, content, used_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (kind, content) DO UPDATE SET used_at = excluded.used_at",
            params![kind, stored, now],
        )
        .map_err(err)?;
        self.prune_and_sync(&conn, max_items)?;
        self.purge_old(&conn)
    }

    fn flush_pending(&self) {
        let queued = std::mem::take(&mut *self.pending());
        for (kind, content) in queued {
            if let Err(e) = self.add(&kind, &content) {
                eprintln!("uložení čekající položky selhalo: {e}");
            }
        }
    }

    pub fn touch(&self, id: i64) -> Result<(), String> {
        let now = now_ms()?;
        self.conn()
            .execute(
                "UPDATE items SET used_at = ?1 WHERE id = ?2",
                params![now, id],
            )
            .map(|_| ())
            .map_err(err)
    }

    pub fn delete(&self, id: i64) -> Result<(), String> {
        let conn = self.conn();
        conn.execute("DELETE FROM items WHERE id = ?1", params![id]).map_err(err)?;
        self.sync_ram(&conn)
    }

    /// Hledání se filtruje v Rustu kvůli správnému Unicode (č/Č apod.).
    /// `filter`: all | text | image | fav
    /// Bez hledání řadí podle času. S hledáním podle relevance: přesné shody nahoře,
    /// pod nimi shody obsahující frázi, všechna slova a nakonec podobná slova (překlepy).
    /// `filter`: all | text | image | fav
    pub fn list(
        &self,
        query: &str,
        offset: usize,
        limit: usize,
        filter: &str,
    ) -> Result<Vec<Item>, String> {
        let cond = match filter {
            "all" => "",
            "text" => "WHERE kind = 'text'",
            "image" => "WHERE kind IN ('image', 'ram-image')",
            "fav" => "WHERE fav = 1",
            other => return Err(format!("Neznámý filtr: {other}")),
        };
        let order = if filter == "fav" {
            "fav_pos ASC, id DESC"
        } else {
            "used_at DESC, id DESC"
        };
        let conn = self.conn();
        let key: Option<Key> = if meta_get(&conn, "salt")?.is_some() {
            match *self.key() {
                Some(k) => Some(k),
                None => return Ok(Vec::new()), // zamčeno
            }
        } else {
            None
        };

        if offset == 0 {
            purge_missing(&conn, key.as_ref())?;
            self.purge_old(&conn)?;
        }

        let decode = |kind: &str, stored: String| -> Result<String, String> {
            match &key {
                Some(k) if kind != KIND_RAM => decrypt(k, &stored),
                _ => Ok(stored),
            }
        };
        type Raw = (i64, String, String, bool, Option<String>);
        fn map_raw(r: &rusqlite::Row) -> rusqlite::Result<Raw> {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0, r.get(4)?))
        }

        let q = norm_text(query.trim());
        if q.is_empty() {
            let sql = format!(
                "SELECT id, kind, content, fav, fav_cat FROM items {cond} ORDER BY {order} LIMIT ?1 OFFSET ?2"
            );
            let mut stmt = conn.prepare(&sql).map_err(err)?;
            let rows = stmt
                .query_map(params![limit as i64, offset as i64], map_raw)
                .map_err(err)?;
            let mut out = Vec::new();
            for row in rows {
                let (id, kind, stored, fav, fav_cat) = row.map_err(err)?;
                let content = decode(&kind, stored)?;
                out.push(Item { id, kind, content, fav, fav_cat });
            }
            return Ok(out);
        }

        let words: Vec<String> = q.split_whitespace().map(str::to_string).collect();
        let sql = format!("SELECT id, kind, content FROM items {cond} ORDER BY {order}");
        let mut stmt = conn.prepare(&sql).map_err(err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })
            .map_err(err)?;
        // (skóre, pořadí podle času, id); obsah se kvůli paměti hned zahazuje
        let mut scored: Vec<(u32, usize, i64)> = Vec::new();
        for (ord, row) in rows.enumerate() {
            let (id, kind, stored) = row.map_err(err)?;
            if kind == KIND_RAM {
                continue; // obrázky v RAM nemají co hledat
            }
            let content = decode(&kind, stored)?;
            if let Some(s) = score_text(&norm_text(head(&content, SEARCH_CHARS)), &q, &words) {
                scored.push((s, ord, id));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));

        let mut out = Vec::new();
        for (_, _, id) in scored.into_iter().skip(offset).take(limit) {
            let (id, kind, stored, fav, fav_cat) = conn
                .query_row(
                    "SELECT id, kind, content, fav, fav_cat FROM items WHERE id = ?1",
                    params![id],
                    map_raw,
                )
                .map_err(err)?;
            let content = decode(&kind, stored)?;
            out.push(Item { id, kind, content, fav, fav_cat });
        }
        Ok(out)
    }

    pub fn get(&self, id: i64) -> Result<(String, String), String> {
        let conn = self.conn();
        let (kind, stored): (String, String) = conn
            .query_row(
                "SELECT kind, content FROM items WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(err)?;
        let content = if kind != KIND_RAM && meta_get(&conn, "salt")?.is_some() {
            let key: Option<Key> = *self.key();
            decrypt(&key.ok_or("Databáze je zamčená")?, &stored)?
        } else {
            stored
        };
        Ok((kind, content))
    }

    pub fn clear(&self) -> Result<(), String> {
        self.conn().execute("DELETE FROM items WHERE fav = 0", []).map_err(err)?;
        lock(&self.ram).clear();
        lock(&self.thumbs).clear();
        Ok(())
    }

    pub fn toggle_favorite(&self, id: i64) -> Result<bool, String> {
        let conn = self.conn();
        let (kind, fav): (String, i64) = conn
            .query_row(
                "SELECT kind, fav FROM items WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(err)?;
        if kind == KIND_RAM {
            return Err("Obrázek jen v paměti nejde dát do oblíbených (po restartu by zmizel)".into());
        }
        let now = if fav == 0 { 1 } else { 0 };
        let res = if now == 1 {
            conn.execute(
                "UPDATE items SET fav = 1, fav_cat = NULL,
                    fav_pos = COALESCE((SELECT MIN(fav_pos) FROM items WHERE fav = 1), 1) - 1
                WHERE id = ?1",
                params![id],
            )
        } else {
            conn.execute(
                "UPDATE items SET fav = 0, fav_cat = NULL WHERE id = ?1",
                params![id],
            )
        };
        res.map_err(err)?;
        Ok(now == 1)
    }

    // ---------- obrázky ----------

    pub fn has_ram(&self, token: &str) -> bool {
        lock(&self.ram).contains_key(token)
    }

    pub fn ram_bytes(&self, token: &str) -> Option<Vec<u8>> {
        lock(&self.ram).get(token).cloned()
    }

    /// Uloží obrázek do RAM (`png` = None jen posune existující nahoru) a hlídá limit.
    pub fn add_ram_image(&self, token: &str, png: Option<Vec<u8>>) -> Result<(), String> {
        let limit = self.cfg().max_ram_mb * 1_048_576;
        match png {
            Some(png) => {
                if png.len() > limit {
                    return Err(format!(
                        "Obrázek ({} MB) je větší než limit paměti",
                        (png.len() + 1_048_575) / 1_048_576
                    ));
                }
                lock(&self.ram).insert(token.to_string(), png);
            }
            None => {
                if !self.has_ram(token) {
                    return Err("Obrázek už v paměti není".into());
                }
            }
        }
        self.add(KIND_RAM, token)?;
        let conn = self.conn();
        self.evict_ram(&conn, token)
    }

    pub fn set_ui(&self, ui: Ui) -> Result<(), String> {
        for (k, v) in &ui.start {
            if !MODULES.contains(&k.as_str()) || v.is_empty() || v.chars().count() > 32 {
                return Err("Neplatné nastavení otevření".into());
            }
        }
        let mut s = self.settings();
        s.ui = ui;
        self.save(&s)?;
        *self.cfg() = s;
        Ok(())
    }

    /// Obrázek z RAM nahradí odkazem na soubor (zachová jeho pozici v seznamu).
    pub fn promote_ram_image(&self, token: &str, path: &str) -> Result<(), String> {
        let mut conn = self.conn();
        let stored_path = if meta_get(&conn, "salt")?.is_some() {
            let key: Option<Key> = *self.key();
            match key {
                Some(k) => encrypt(&k, path)?,
                None => return Ok(()), // zamčeno → obrázek zůstane v paměti
            }
        } else {
            path.to_string()
        };
        let used_at: i64 = conn
            .query_row(
                "SELECT used_at FROM items WHERE kind = ?1 AND content = ?2",
                params![KIND_RAM, token],
                |r| r.get(0),
            )
            .map_err(err)?;

        let tx = conn.transaction().map_err(err)?;
        tx.execute(
            "DELETE FROM items WHERE kind = ?1 AND content = ?2",
            params![KIND_RAM, token],
        )
        .map_err(err)?;
        tx.execute(
            "INSERT INTO items (kind, content, used_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (kind, content) DO UPDATE SET used_at = excluded.used_at",
            params![KIND_IMAGE, stored_path, used_at],
        )
        .map_err(err)?;
        tx.commit().map_err(err)?;

        lock(&self.ram).remove(token);
        Ok(())
    }

    /// true, pokud soubor ještě nikdo nezabral (jeden soubor = jeden obrázek).
    pub fn claim_path(&self, path: &str) -> bool {
        lock(&self.claimed).insert(path.to_lowercase())
    }

    /// Ignoruje změny schránky způsobené námi samými.
    pub fn suppress_clipboard(&self, d: Duration) {
        *lock(&self.ignore_until) = Some(Instant::now() + d);
    }

    pub fn is_suppressed(&self) -> bool {
        matches!(*lock(&self.ignore_until), Some(t) if Instant::now() < t)
    }

    pub fn thumbnail(&self, id: i64) -> Result<String, String> {
        let (kind, content) = self.get(id)?;
        let cache_key = match kind.as_str() {
            KIND_IMAGE => {
                let mtime = fs::metadata(&content)
                    .and_then(|m| m.modified())
                    .map_err(err)?
                    .duration_since(UNIX_EPOCH)
                    .map_err(err)?
                    .as_millis();
                format!("{content}|{mtime}")
            }
            KIND_RAM => content.clone(),
            other => return Err(format!("Položka typu {other} nemá náhled")),
        };
        if let Some(hit) = lock(&self.thumbs).get(&cache_key) {
            return Ok(hit.clone());
        }

        let img = if kind == KIND_IMAGE {
            image::open(&content).map_err(err)?
        } else {
            let bytes = self.ram_bytes(&content).ok_or("Obrázek už v paměti není")?;
            image::load_from_memory(&bytes).map_err(err)?
        };
        let url = crate::images::thumbnail_data_url(&img)?;

        let mut cache = lock(&self.thumbs);
        if cache.len() >= THUMBS_MAX {
            cache.clear();
        }
        cache.insert(cache_key, url.clone());
        Ok(url)
    }

    // ---------- heslo ----------

    pub fn set_password(&self, password: &str) -> Result<String, String> {
        if !self.settings().persist {
            return Err("Heslo má smysl jen při ukládání do souboru".into());
        }
        if password.chars().count() < MIN_PASSWORD_LEN {
            return Err(format!("Heslo musí mít aspoň {MIN_PASSWORD_LEN} znaků"));
        }
        let mut conn = self.conn();
        if meta_get(&conn, "salt")?.is_some() {
            return Err("Heslo je už nastavené, nejdřív ho vypni".into());
        }

        let salt = random_salt()?;
        let key = derive_key(password, &salt)?;
        let recovery = new_recovery_key()?;

        let tx = conn.transaction().map_err(err)?;
        convert_all(&tx, |plain| encrypt(&key, plain))?;
        meta_set(&tx, "salt", &B64.encode(salt))?;
        meta_set(&tx, "check", &encrypt(&key, CHECK_PLAINTEXT)?)?;
        write_recovery(&tx, &key, &recovery)?;
        tx.commit().map_err(err)?;

        *self.key() = Some(key);
        Ok(recovery)
    }

    pub fn unlock(&self, password: &str) -> Result<(), String> {
        {
            let conn = self.conn();
            let (Some(salt), Some(check)) = (meta_get(&conn, "salt")?, meta_get(&conn, "check")?)
            else {
                return Err("Databáze není chráněná heslem".into());
            };
            let salt = B64.decode(salt).map_err(err)?;
            let key = derive_key(password, &salt)?;
            match decrypt(&key, &check) {
                Ok(plain) if plain == CHECK_PLAINTEXT => {}
                _ => return Err("Špatné heslo".into()),
            }
            *self.key() = Some(key);
        }
        self.flush_pending();
        Ok(())
    }

    pub fn lock(&self) {
        *self.key() = None;
    }

    /// Ověří heslo a trvale dešifruje databázi.
    pub fn remove_password(&self, password: &str) -> Result<(), String> {
        self.unlock(password)?;
        let mut conn = self.conn();
        let key: Option<Key> = *self.key();
        let key = key.ok_or("Databáze je zamčená")?;

        let tx = conn.transaction().map_err(err)?;
        convert_all(&tx, |stored| decrypt(&key, stored))?;
        tx.execute(
            "DELETE FROM meta WHERE key IN ('salt', 'check', 'recovery_salt', 'recovery_blob')",
            [],
        )
        .map_err(err)?;
        tx.commit().map_err(err)?;

        *self.key() = None;
        Ok(())
    }

    pub fn close_after(&self) -> CloseAfter {
        self.cfg().close_after.clone()
    }

    pub fn set_close_after(&self, c: CloseAfter) -> Result<(), String> {
        let mut s = self.settings();
        s.close_after = c;
        self.save(&s)?;
        *self.cfg() = s;
        Ok(())
    }

    /// Po tuto dobu se okno neskryje při ztrátě fokusu.
    pub fn block_hide_for(&self, d: Duration) {
        *lock(&self.hide_block_until) = Some(Instant::now() + d);
    }

    pub fn hide_blocked(&self) -> bool {
        matches!(*lock(&self.hide_block_until), Some(t) if Instant::now() < t)
    }

    pub fn modules(&self) -> HashMap<String, Module> {
        self.cfg().modules.clone()
    }

    pub fn set_modules(&self, modules: HashMap<String, Module>) -> Result<(), String> {
        let mut s = self.settings();
        s.modules = modules;
        self.save(&s)?;
        *self.cfg() = s;
        Ok(())
    }

    /// Přesune oblíbenou položku do kategorie `cat` (None = Nezařazené) před položku `before`
    /// (None = na konec).
    pub fn move_favorite(
        &self,
        id: i64,
        cat: Option<&str>,
        before: Option<i64>,
    ) -> Result<(), String> {
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(err)?;
        let mut ids: Vec<i64> = {
            let mut stmt = tx
                .prepare("SELECT id FROM items WHERE fav = 1 ORDER BY fav_pos ASC, id DESC")
                .map_err(err)?;
            let mapped = stmt.query_map([], |r| r.get::<_, i64>(0)).map_err(err)?;
            let collected = mapped.collect::<Result<Vec<_>, _>>().map_err(err)?;
            collected
        };
        let from = ids.iter().position(|x| *x == id).ok_or("Položka není v oblíbených")?;
        ids.remove(from);
        let to = match before {
            Some(b) => ids
                .iter()
                .position(|x| *x == b)
                .ok_or("Cílová položka není v oblíbených")?,
            None => ids.len(),
        };
        ids.insert(to, id);
        for (pos, i) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE items SET fav_pos = ?1 WHERE id = ?2",
                params![pos as i64, i],
            )
            .map_err(err)?;
        }
        tx.execute("UPDATE items SET fav_cat = ?1 WHERE id = ?2", params![cat, id])
            .map_err(err)?;
        tx.commit().map_err(err)
    }

    /// Smazaná kategorie → její položky se vrátí mezi Nezařazené.
    pub fn uncategorize(&self, cat_id: &str) -> Result<(), String> {
        self.conn()
            .execute("UPDATE items SET fav_cat = NULL WHERE fav_cat = ?1", params![cat_id])
            .map(|_| ())
            .map_err(err)
    }

    // ---------- zkratky (snippety) ----------

    fn seal(&self, conn: &Connection, plain: &str) -> Result<String, String> {
        if meta_get(conn, "salt")?.is_none() {
            return Ok(plain.to_string());
        }
        let key: Option<Key> = *self.key();
        encrypt(&key.ok_or("Databáze je zamčená")?, plain)
    }

    fn unseal(&self, conn: &Connection, stored: &str) -> Result<String, String> {
        if meta_get(conn, "salt")?.is_none() {
            return Ok(stored.to_string());
        }
        let key: Option<Key> = *self.key();
        decrypt(&key.ok_or("Databáze je zamčená")?, stored)
    }

    pub fn list_snippets(&self) -> Result<Vec<Snippet>, String> {
        let conn = self.conn();
        let encrypted = meta_get(&conn, "salt")?.is_some();
        let key: Option<Key> = *self.key();
        if encrypted && key.is_none() {
            return Ok(Vec::new()); // zamčeno
        }
        let mut stmt = conn
            .prepare("SELECT id, abbr, content FROM snippets ORDER BY pos ASC, id ASC")
            .map_err(err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })
            .map_err(err)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, a, c) = row.map_err(err)?;
            let (abbr, content) = match &key {
                Some(k) if encrypted => (decrypt(k, &a)?, decrypt(k, &c)?),
                _ => (a, c),
            };
            out.push(Snippet { id, abbr, content });
        }
        Ok(out)
    }

    pub fn save_snippet(&self, id: Option<i64>, abbr: &str, content: &str) -> Result<(), String> {
        let abbr = abbr.trim();
        if abbr.is_empty() || abbr.chars().count() > MAX_SNIPPET_ABBR {
            return Err(format!("Zkratka musí mít 1–{MAX_SNIPPET_ABBR} znaků"));
        }
        if content.trim().is_empty() || content.chars().count() > MAX_SNIPPET_CHARS {
            return Err(format!("Text musí mít 1–{MAX_SNIPPET_CHARS} znaků"));
        }
        let conn = self.conn();
        let a = self.seal(&conn, abbr)?;
        let c = self.seal(&conn, content)?;
        match id {
            Some(id) => {
                let n = conn
                    .execute(
                        "UPDATE snippets SET abbr = ?1, content = ?2 WHERE id = ?3",
                        params![a, c, id],
                    )
                    .map_err(err)?;
                if n == 0 {
                    return Err("Zkratka už neexistuje".into());
                }
            }
            None => {
                conn.execute(
                    "INSERT INTO snippets (abbr, content, pos)
                    VALUES (?1, ?2, COALESCE((SELECT MAX(pos) FROM snippets), 0) + 1)",
                    params![a, c],
                )
                .map_err(err)?;
            }
        }
        Ok(())
    }

    pub fn delete_snippet(&self, id: i64) -> Result<(), String> {
        self.conn()
            .execute("DELETE FROM snippets WHERE id = ?1", params![id])
            .map(|_| ())
            .map_err(err)
    }

    pub fn snippet_text(&self, id: i64) -> Result<String, String> {
        let conn = self.conn();
        let stored: String = conn
            .query_row("SELECT content FROM snippets WHERE id = ?1", params![id], |r| r.get(0))
            .map_err(err)?;
        self.unseal(&conn, &stored)
    }

    pub fn is_paused(&self) -> bool {
        match self.cfg().privacy.pause_until {
            Some(u) => u == PAUSE_FOREVER || now_ms().map_or(false, |n| n < u),
            None => false,
        }
    }

    /// kind: "off" | "forever" | počet minut (5, 15, 30, 60, 120, 240, 480, 1440)
    pub fn set_pause(&self, kind: &str) -> Result<(), String> {
        let until = match kind {
            "off" => None,
            "forever" => Some(PAUSE_FOREVER),
            m => {
                let min: i64 = m.parse().map_err(|_| "Neplatná doba pozastavení".to_string())?;
                if ![5, 15, 30, 60, 120, 240, 480, 1440].contains(&min) {
                    return Err("Neplatná doba pozastavení".into());
                }
                Some(now_ms()? + min * 60_000)
            }
        };
        let mut s = self.settings();
        s.privacy.pause_until = until;
        self.save(&s)?;
        *self.cfg() = s;
        Ok(())
    }

    pub fn set_privacy_lists(
        &self,
        apps: Vec<String>,
        titles: Vec<String>,
        words: Vec<String>,
    ) -> Result<(), String> {
        let mut s = self.settings();
        s.privacy.apps = clean_list(apps, true)?;
        s.privacy.titles = clean_list(titles, false)?;
        s.privacy.words = clean_list(words, false)?;
        self.save(&s)?;
        *self.cfg() = s;
        Ok(())
    }

    pub fn set_auto_delete(&self, days: Option<u32>) -> Result<(), String> {
        if let Some(d) = days {
            if !(1..=3650).contains(&d) {
                return Err("Počet dní musí být 1–3650".into());
            }
        }
        let mut s = self.settings();
        s.privacy.auto_delete_days = days;
        self.save(&s)?;
        *self.cfg() = s;
        let conn = self.conn();
        self.purge_old(&conn)
    }

    /// Smaže položky starší než nastavený počet dní. Oblíbené zůstávají.
    fn purge_old(&self, conn: &Connection) -> Result<(), String> {
        let Some(days) = self.cfg().privacy.auto_delete_days else {
            return Ok(());
        };
        let cutoff = now_ms()? - i64::from(days) * 86_400_000;
        conn.execute(
            "DELETE FROM items WHERE fav = 0 AND used_at < ?1",
            params![cutoff],
        )
        .map_err(err)?;
        self.sync_ram(conn)
    }

    pub fn set_last_source(&self, exe: &str) {
        *lock(&self.last_source) = Some(exe.to_string());
    }

    pub fn last_source(&self) -> Option<String> {
        lock(&self.last_source).clone()
    }

    /// Zdrojová aplikace nebo okno je na seznamu ignorovaných.
    pub fn blocked_source(&self, exe: Option<&str>, titles: &[String]) -> bool {
        let p = self.cfg().privacy.clone();
        if let Some(e) = exe {
            if p.apps.iter().any(|a| a.eq_ignore_ascii_case(e)) {
                return true;
            }
        }
        let lowered: Vec<String> = titles.iter().map(|t| t.to_lowercase()).collect();
        p.titles.iter().any(|t| {
            let t = t.to_lowercase();
            lowered.iter().any(|x| x.contains(&t))
        })
    }

    /// Text obsahuje ignorované slovo nebo odkaz.
    pub fn blocked_text(&self, text: &str) -> bool {
        let words = self.cfg().privacy.words.clone();
        let lowered = text.to_lowercase();
        words.iter().any(|w| lowered.contains(&w.to_lowercase()))
    }
}

// ---------- příkazy ----------

#[tauri::command]
pub fn get_settings(store: State<Store>) -> Result<SettingsView, String> {
    store.view()
}

#[tauri::command]
pub fn set_persist(persist: bool, store: State<Store>) -> Result<SettingsView, String> {
    let mut s = store.settings();
    s.persist = persist;
    store.apply(s)?;
    store.view()
}

#[tauri::command]
pub fn set_limits(
    max_items: usize,
    max_text_kb: usize,
    max_ram_mb: usize,
    store: State<Store>,
) -> Result<SettingsView, String> {
    store.set_limits(max_items, max_text_kb, max_ram_mb)?;
    store.view()
}

#[tauri::command]
pub fn clear_history(store: State<Store>) -> Result<(), String> {
    store.clear()
}

#[tauri::command]
pub async fn get_thumbnail(id: i64, store: State<'_, Store>) -> Result<String, String> {
    store.thumbnail(id)
}

#[derive(Serialize)]
pub struct WithRecovery {
    pub view: SettingsView,
    pub recovery_key: String,
}

#[tauri::command]
pub async fn set_password(
    password: String,
    store: State<'_, Store>,
) -> Result<WithRecovery, String> {
    let recovery_key = store.set_password(&password)?;
    Ok(WithRecovery { view: store.view()?, recovery_key })
}

#[tauri::command]
pub async fn regenerate_recovery(store: State<'_, Store>) -> Result<String, String> {
    store.regenerate_recovery()
}

#[tauri::command]
pub async fn recover_password(
    recovery_key: String,
    new_password: String,
    store: State<'_, Store>,
) -> Result<WithRecovery, String> {
    let recovery_key = store.recover_password(&recovery_key, &new_password)?;
    Ok(WithRecovery { view: store.view()?, recovery_key })
}

#[tauri::command]
pub async fn unlock(password: String, store: State<'_, Store>) -> Result<SettingsView, String> {
    store.unlock(&password)?;
    store.view()
}

#[tauri::command]
pub fn lock_history(store: State<Store>) -> Result<SettingsView, String> {
    store.lock();
    store.view()
}

#[tauri::command]
pub async fn remove_password(
    password: String,
    store: State<'_, Store>,
) -> Result<SettingsView, String> {
    store.remove_password(&password)?;
    store.view()
}

#[tauri::command]
pub fn delete_item(id: i64, store: State<Store>) -> Result<(), String> {
    store.delete(id)
}

#[tauri::command]
pub fn set_close_after(
    text: bool,
    image: bool,
    emoji: bool,
    symbol: bool,
    store: State<Store>,
) -> Result<SettingsView, String> {
    store.set_close_after(CloseAfter { text, image, emoji, symbol })?;
    store.view()
}

fn pick_folder(
    app: &AppHandle,
    store: &Store,
    start: Option<PathBuf>,
) -> Result<Option<PathBuf>, String> {
    let mut dialog = app.dialog().file();
    if let Some(dir) = start {
        dialog = dialog.set_directory(dir);
    }
    if let Some(w) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&w);
    }
    store.suppress_hide.store(true, Ordering::SeqCst);
    let picked = dialog.blocking_pick_folder();
    store.suppress_hide.store(false, Ordering::SeqCst);
    picked.map(|p| p.into_path().map_err(err)).transpose()
}

/// Vybere složku, soubor se v ní jmenuje history.db (existující se znovu použije).
#[tauri::command]
pub async fn choose_db_path(
    app: AppHandle,
    store: State<'_, Store>,
) -> Result<SettingsView, String> {
    let current = store.settings();
    let start = current.db_path.parent().map(Path::to_path_buf);
    let Some(folder) = pick_folder(&app, &store, start)? else {
        return store.view(); // zrušeno
    };
    let mut s = current;
    s.db_path = folder.join("history.db");
    s.persist = true;
    store.apply(s)?;
    store.view()
}

#[tauri::command]
pub async fn choose_screenshot_dir(
    app: AppHandle,
    store: State<'_, Store>,
) -> Result<SettingsView, String> {
    let start = store.screenshot_dir();
    let Some(folder) = pick_folder(&app, &store, start)? else {
        return store.view(); // zrušeno
    };
    store.set_screenshot_dir(folder)?;
    store.view()
}

#[tauri::command]
pub fn toggle_favorite_item(id: i64, store: State<Store>) -> Result<bool, String> {
    store.toggle_favorite(id)
}

/// Po potvrzení přesune soubor do Koše a smaže záznam. Vrací false, když uživatel zrušil.
#[tauri::command]
pub async fn delete_item_and_file(
    id: i64,
    app: AppHandle,
    store: State<'_, Store>,
) -> Result<bool, String> {
    let (kind, path) = store.get(id)?;
    if kind != KIND_IMAGE {
        return Err("Soubor lze smazat jen u obrázku uloženého jako soubor".into());
    }
    let file = PathBuf::from(&path);
    if !file.is_file() || !crate::images::is_image_file(&file) {
        return Err("Soubor už neexistuje nebo to není obrázek".into());
    }

    let mut dialog = app
        .dialog()
        .message(format!(
            "Opravdu smazat tento soubor?\n\n{path}\n\n\
             Soubor se přesune do Koše a zmizí i z historie. \
             Aplikace, které ho používají, ho už na původním místě nenajdou."
        ))
        .title("Smazat soubor ze složky")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Smazat soubor".into(),
            "Zrušit".into(),
        ));
    if let Some(w) = app.get_webview_window("main") {
        dialog = dialog.parent(&w);
    }

    store.suppress_hide.store(true, Ordering::SeqCst);
    let confirmed = dialog.blocking_show();
    store.suppress_hide.store(false, Ordering::SeqCst);
    if !confirmed {
        return Ok(false);
    }

    trash::delete(&file).map_err(err)?;
    store.delete(id)?;
    Ok(true)
}

#[derive(Deserialize)]
pub struct UiPrefs {
    pub start: HashMap<String, String>,
    pub wheel_chips: bool,
    pub no_focus: bool,
    pub start_on_switch: bool,
}

#[tauri::command]
pub fn set_ui(prefs: UiPrefs, store: State<Store>) -> Result<SettingsView, String> {
    let mut ui = store.settings().ui;
    ui.start = prefs.start;
    ui.wheel_chips = prefs.wheel_chips;
    ui.no_focus = prefs.no_focus;
    ui.start_on_switch = prefs.start_on_switch;
    store.set_ui(ui)?;
    store.view()
}

#[tauri::command]
pub fn theme_select(id: String, store: State<Store>) -> Result<SettingsView, String> {
    store.select_theme(&id)?;
    store.view()
}

#[tauri::command]
pub fn preset_save(
    id: Option<String>,
    name: String,
    base: String,
    css: String,
    store: State<Store>,
) -> Result<SettingsView, String> {
    store.save_preset(id.as_deref(), &name, &base, &css)?;
    store.view()
}

#[tauri::command]
pub fn preset_delete(id: String, store: State<Store>) -> Result<SettingsView, String> {
    store.delete_preset(&id)?;
    store.view()
}

#[tauri::command]
pub fn snippet_list(store: State<Store>) -> Result<Vec<Snippet>, String> {
    store.list_snippets()
}

#[tauri::command]
pub fn snippet_save(
    id: Option<i64>,
    abbr: String,
    content: String,
    store: State<Store>,
) -> Result<Vec<Snippet>, String> {
    store.save_snippet(id, &abbr, &content)?;
    store.list_snippets()
}

#[tauri::command]
pub fn snippet_delete(id: i64, store: State<Store>) -> Result<Vec<Snippet>, String> {
    store.delete_snippet(id)?;
    store.list_snippets()
}

#[tauri::command]
pub fn set_privacy_lists(
    apps: Vec<String>,
    titles: Vec<String>,
    words: Vec<String>,
    store: State<Store>,
) -> Result<SettingsView, String> {
    store.set_privacy_lists(apps, titles, words)?;
    store.view()
}

#[tauri::command]
pub fn set_auto_delete(days: Option<u32>, store: State<Store>) -> Result<SettingsView, String> {
    store.set_auto_delete(days)?;
    store.view()
}

#[tauri::command]
pub fn get_last_source(store: State<Store>) -> Option<String> {
    store.last_source()
}