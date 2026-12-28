use std::{collections::HashMap, fs, io, path::PathBuf, sync::{Mutex, MutexGuard}, time::Duration};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::paste::{self, PrevWindow};
use crate::store::Store;

const MAX_TYPED_CHARS: usize = 32;
const RECENT_MAX: usize = 24;
const FAVORITES_MAX: usize = 500;

/// Česká jména emoji z CLDR: znak (bez U+FE0F) \t název \t klíčová slova oddělená |
const EMOJI_CS: &str = include_str!("emoji_cs.tsv");

#[derive(Serialize)]
pub struct Entry {
    pub c: String,
    pub n: String,
    pub k: String,
    pub g: String,
}

#[derive(Serialize)]
pub struct CatGroup {
    pub id: String,
    pub label: String,
    pub icon: String,
}

#[derive(Serialize)]
pub struct Catalog {
    pub emoji: Vec<Entry>,
    pub symbols: Vec<Entry>,
    pub emoji_groups: Vec<CatGroup>,
    pub symbol_groups: Vec<CatGroup>,
}

/// (id, název, ikona záložky)
const EMOJI_GROUPS: &[(&str, &str, &str)] = &[
    ("smileys", "Smajlíci a emoce", "😀"),
    ("people", "Lidé a tělo", "🧑"),
    ("animals", "Zvířata a příroda", "🐶"),
    ("food", "Jídlo a pití", "🍔"),
    ("travel", "Cestování a místa", "🚗"),
    ("activities", "Aktivity", "⚽"),
    ("objects", "Předměty", "💡"),
    ("symbols", "Symboly", "❤"),
    ("flags", "Vlajky", "🏁"),
];

const SYMBOL_GROUPS: &[(&str, &str, &str)] = &[
    ("punct", "Uvozovky a interpunkce", "„"),
    ("space", "Mezery a neviditelné znaky", "␣"),
    ("currency", "Měny", "€"),
    ("math", "Matematika", "∑"),
    ("arrows", "Šipky", "→"),
    ("marks", "Značky", "©"),
    ("greek", "Řecká abeceda", "α"),
];

fn group_id(g: emojis::Group) -> &'static str {
    match g {
        emojis::Group::SmileysAndEmotion => "smileys",
        emojis::Group::PeopleAndBody => "people",
        emojis::Group::AnimalsAndNature => "animals",
        emojis::Group::FoodAndDrink => "food",
        emojis::Group::TravelAndPlaces => "travel",
        emojis::Group::Activities => "activities",
        emojis::Group::Objects => "objects",
        emojis::Group::Symbols => "symbols",
        emojis::Group::Flags => "flags",
    }
}

/// (skupina, [(znak, název, klíčová slova)])
const SYMBOLS: &[(&str, &[(&str, &str, &str)])] = &[
    (
        "punct",
        &[
            ("„", "dolní dvojitá uvozovka (česká otevírací)", "uvozovky citace"),
            ("“", "horní dvojitá uvozovka (česká zavírací)", "uvozovky citace"),
            ("”", "pravá dvojitá uvozovka (anglická zavírací)", "uvozovky citace"),
            ("‚", "dolní jednoduchá uvozovka", "uvozovky citace"),
            ("‘", "horní jednoduchá uvozovka", "uvozovky citace"),
            ("’", "pravá jednoduchá uvozovka (apostrof)", "uvozovky apostrof"),
            ("«", "levá francouzská uvozovka", "uvozovky citace"),
            ("»", "pravá francouzská uvozovka", "uvozovky citace"),
            ("‹", "levá jednoduchá francouzská uvozovka", "uvozovky"),
            ("›", "pravá jednoduchá francouzská uvozovka", "uvozovky"),
            ("…", "výpustka (tři tečky)", "elipsa tečky"),
            ("–", "pomlčka (půlčtverčíková)", "en dash rozsah"),
            ("—", "dlouhá pomlčka (čtverčíková)", "em dash"),
            ("•", "odrážka", "bullet kolečko seznam"),
            ("·", "tečka uprostřed", "střední tečka"),
            ("¶", "odstavec", "pilcrow konec odstavce"),
            ("§", "paragraf", "sekce zákon odstavec"),
            ("†", "křížek (obelisk)", "zemřel dagger"),
            ("‡", "dvojitý křížek", "dagger"),
            ("№", "číslo", "numero"),
            ("‰", "promile", "procento"),
            ("′", "čárka nad písmenem (minuta, stopa)", "prime minuta stopa"),
            ("″", "dvojitá čárka (vteřina, palec)", "prime vteřina palec"),
            ("¡", "obrácený vykřičník", "španělština"),
            ("¿", "obrácený otazník", "španělština"),
            ("‽", "interrobang", "otazník vykřičník"),
        ],
    ),
    (
        "space",
        &[
            ("\u{00A0}", "nezlomitelná mezera", "nbsp pevná mezera"),
            ("\u{202F}", "úzká nezlomitelná mezera", "tenká mezera nbsp"),
            ("\u{2009}", "tenká mezera", "thin space"),
            ("\u{2002}", "mezera půlčtverčíková (en)", "en space"),
            ("\u{2003}", "mezera čtverčíková (em)", "em space"),
            ("\u{200B}", "mezera nulové šířky", "zero width space neviditelná"),
            ("\u{200D}", "spojka nulové šířky", "zwj neviditelná"),
            ("\u{00AD}", "měkký spojovník", "soft hyphen dělení slov"),
        ],
    ),
    (
        "currency",
        &[
            ("€", "euro", "měna"),
            ("£", "libra", "měna"),
            ("$", "dolar", "měna"),
            ("¥", "jen / jüan", "měna yen"),
            ("¢", "cent", "měna"),
            ("₽", "rubl", "měna"),
            ("₴", "hřivna", "měna"),
            ("₿", "bitcoin", "měna kryptoměna"),
            ("₹", "rupie", "měna"),
            ("₩", "won", "měna"),
            ("₪", "šekel", "měna"),
            ("¤", "obecná měna", "měna"),
        ],
    ),
    (
        "math",
        &[
            ("±", "plus minus", "matematika"),
            ("×", "krát (násobení)", "matematika"),
            ("÷", "děleno", "matematika"),
            ("−", "minus (matematické)", "matematika mínus"),
            ("≠", "nerovná se", "matematika"),
            ("≈", "přibližně rovná se", "matematika"),
            ("≤", "menší nebo rovno", "matematika"),
            ("≥", "větší nebo rovno", "matematika"),
            ("∞", "nekonečno", "matematika"),
            ("√", "odmocnina", "matematika"),
            ("∑", "suma", "matematika součet"),
            ("∏", "součin", "matematika"),
            ("∫", "integrál", "matematika"),
            ("∂", "parciální derivace", "matematika"),
            ("∆", "přírůstek (delta)", "matematika delta"),
            ("∈", "je prvkem množiny", "matematika"),
            ("∅", "prázdná množina", "matematika"),
            ("°", "stupeň", "teplota úhel"),
            ("¹", "horní index 1", "mocnina"),
            ("²", "na druhou", "mocnina horní index"),
            ("³", "na třetí", "mocnina horní index"),
            ("½", "jedna polovina", "zlomek půl"),
            ("¼", "jedna čtvrtina", "zlomek"),
            ("¾", "tři čtvrtiny", "zlomek"),
            ("⅓", "jedna třetina", "zlomek"),
            ("⅔", "dvě třetiny", "zlomek"),
        ],
    ),
    (
        "arrows",
        &[
            ("←", "šipka doleva", "šipka"),
            ("→", "šipka doprava", "šipka"),
            ("↑", "šipka nahoru", "šipka"),
            ("↓", "šipka dolů", "šipka"),
            ("↔", "šipka oboustranná", "šipka"),
            ("↕", "šipka nahoru a dolů", "šipka"),
            ("⇐", "dvojitá šipka doleva", "šipka"),
            ("⇒", "dvojitá šipka doprava", "šipka implikace"),
            ("⇔", "dvojitá šipka oboustranná", "šipka ekvivalence"),
            ("↗", "šipka vpravo nahoru", "šipka"),
            ("↘", "šipka vpravo dolů", "šipka"),
            ("↩", "šipka návratu", "šipka enter return"),
            ("➜", "těžká šipka doprava", "šipka"),
        ],
    ),
    (
        "marks",
        &[
            ("©", "autorská práva", "copyright"),
            ("®", "registrovaná ochranná známka", "registered"),
            ("™", "ochranná známka", "trademark"),
            ("✓", "fajfka", "zaškrtnutí ano"),
            ("✔", "tučná fajfka", "zaškrtnutí ano"),
            ("✗", "křížek (špatně)", "ne chyba"),
            ("✘", "tučný křížek", "ne chyba"),
            ("☑", "zaškrtnuté políčko", "checkbox"),
            ("☐", "prázdné políčko", "checkbox"),
            ("★", "plná hvězda", "hvězdička"),
            ("☆", "prázdná hvězda", "hvězdička"),
            ("♥", "srdce", "láska"),
            ("♡", "prázdné srdce", "láska"),
            ("♪", "nota", "hudba"),
            ("♫", "dvojitá nota", "hudba"),
            ("☎", "telefon", ""),
            ("✉", "obálka", "email pošta"),
            ("☀", "slunce", "počasí"),
            ("☁", "mrak", "počasí"),
            ("☂", "deštník", "počasí"),
            ("⚠", "varování", "pozor výstraha"),
            ("✂", "nůžky", ""),
            ("⌘", "klávesa Command", "mac klávesa"),
            ("⇧", "klávesa Shift", "klávesa"),
            ("⌥", "klávesa Option", "mac klávesa"),
        ],
    ),
    (
        "greek",
        &[
            ("α", "alfa", "řecká"),
            ("β", "beta", "řecká"),
            ("γ", "gama", "řecká"),
            ("δ", "delta", "řecká"),
            ("ε", "epsilon", "řecká"),
            ("θ", "théta", "řecká"),
            ("λ", "lambda", "řecká"),
            ("μ", "mí", "řecká mikro"),
            ("π", "pí", "řecká"),
            ("σ", "sigma", "řecká"),
            ("φ", "fí", "řecká"),
            ("ω", "omega", "řecká"),
            ("Δ", "velká delta", "řecká"),
            ("Σ", "velká sigma", "řecká"),
            ("Ω", "velká omega (ohm)", "řecká ohm"),
        ],
    ),
];

// ---------- seznamy znaků uložené v JSON (poslední, oblíbené) ----------

struct CharList {
    file: PathBuf,
    max: usize,
    items: Mutex<Vec<String>>,
}

impl CharList {
    fn load(app: &AppHandle, name: &str, max: usize) -> Result<Self, String> {
        let file = app.path().app_config_dir().map_err(|e| e.to_string())?.join(name);
        let items = match fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str::<Vec<String>>(&text).unwrap_or_else(|e| {
                eprintln!("poškozený {name}: {e}");
                Vec::new()
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                eprintln!("{name} nelze číst: {e}");
                Vec::new()
            }
        };
        Ok(Self { file, max, items: Mutex::new(items) })
    }

    fn list(&self) -> Vec<String> {
        self.items.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn write(&self, items: &[String]) -> Result<(), String> {
        let json = serde_json::to_string(items).map_err(|e| e.to_string())?;
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        fs::write(&self.file, json).map_err(|e| e.to_string())
    }

    fn push_front(&self, text: &str) -> Result<Vec<String>, String> {
        let mut items = self.items.lock().unwrap_or_else(|e| e.into_inner());
        items.retain(|t| t != text);
        items.insert(0, text.to_string());
        items.truncate(self.max);
        self.write(&items)?;
        Ok(items.clone())
    }
}

pub struct Recents(CharList);

impl Recents {
    pub fn init(app: &AppHandle) -> Result<Self, String> {
        CharList::load(app, "recent.json", RECENT_MAX).map(Self)
    }
}

fn groups(src: &[(&str, &str, &str)]) -> Vec<CatGroup> {
    src.iter()
        .map(|(id, label, icon)| CatGroup {
            id: id.to_string(),
            label: label.to_string(),
            icon: icon.to_string(),
        })
        .collect()
}

fn czech_map() -> HashMap<&'static str, (&'static str, &'static str)> {
    EMOJI_CS
        .lines()
        .filter_map(|line| {
            let mut p = line.splitn(3, '\t');
            Some((p.next()?, (p.next()?, p.next().unwrap_or(""))))
        })
        .collect()
}

fn valid_char(text: &str) -> Result<(), String> {
    if text.is_empty() || text.chars().count() > MAX_TYPED_CHARS {
        return Err("Neplatný znak".into());
    }
    Ok(())
}

// ---------- příkazy ----------

#[tauri::command]
pub fn get_catalog() -> Catalog {
    let cs = czech_map();
    let emoji = emojis::iter()
        .map(|e| {
            let key = e.as_str().replace('\u{FE0F}', "");
            // anglický název nechávám v klíčových slovech, takže jde hledat česky i anglicky
            let (n, k) = match cs.get(key.as_str()) {
                Some((name, words)) => (
                    name.to_string(),
                    format!("{} {}", words.replace('|', " "), e.name()),
                ),
                None => (e.name().to_string(), String::new()),
            };
            Entry { c: e.as_str().to_string(), n, k, g: group_id(e.group()).to_string() }
        })
        .collect();

    let symbols = SYMBOLS
        .iter()
        .flat_map(|(g, list)| {
            list.iter().map(move |(c, n, k)| Entry {
                c: c.to_string(),
                n: n.to_string(),
                k: k.to_string(),
                g: g.to_string(),
            })
        })
        .collect();

    Catalog {
        emoji,
        symbols,
        emoji_groups: groups(EMOJI_GROUPS),
        symbol_groups: groups(SYMBOL_GROUPS),
    }
}

#[tauri::command]
pub fn get_recent(recents: State<Recents>) -> Vec<String> {
    recents.0.list()
}

#[derive(Clone, Serialize, Deserialize)]
pub struct FavChar {
    pub c: String,
    #[serde(default)]
    pub cat: Option<String>,
}

/// Starší verze ukládala jen řetězce.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawFav {
    Old(String),
    New(FavChar),
}

pub struct Favorites {
    file: PathBuf,
    items: Mutex<Vec<FavChar>>,
}

impl Favorites {
    pub fn init(app: &AppHandle) -> Result<Self, String> {
        let file = app
            .path()
            .app_config_dir()
            .map_err(|e| e.to_string())?
            .join("favorites.json");
        let items = match fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str::<Vec<RawFav>>(&text)
                .map(|v| {
                    v.into_iter()
                        .map(|r| match r {
                            RawFav::Old(c) => FavChar { c, cat: None },
                            RawFav::New(f) => f,
                        })
                        .collect::<Vec<FavChar>>()
                })
                .unwrap_or_else(|e| {
                    eprintln!("poškozený favorites.json: {e}");
                    Vec::new()
                }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                eprintln!("favorites.json nelze číst: {e}");
                Vec::new()
            }
        };
        Ok(Self { file, items: Mutex::new(items) })
    }

    fn guard(&self) -> MutexGuard<'_, Vec<FavChar>> {
        self.items.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn list(&self) -> Vec<FavChar> {
        self.guard().clone()
    }

    /// Zapíše novou verzi a teprve potom ji vezme za platnou.
    fn commit(
        &self,
        current: &mut MutexGuard<'_, Vec<FavChar>>,
        next: Vec<FavChar>,
    ) -> Result<Vec<FavChar>, String> {
        let json = serde_json::to_string(&next).map_err(|e| e.to_string())?;
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        fs::write(&self.file, json).map_err(|e| e.to_string())?;
        **current = next.clone();
        Ok(next)
    }

    pub fn toggle(&self, c: &str) -> Result<Vec<FavChar>, String> {
        let mut current = self.guard();
        let mut next = current.clone();
        if let Some(pos) = next.iter().position(|f| f.c == c) {
            next.remove(pos);
        } else {
            if next.len() >= FAVORITES_MAX {
                return Err(format!("Maximální počet oblíbených je {FAVORITES_MAX}"));
            }
            next.insert(0, FavChar { c: c.to_string(), cat: None });
        }
        self.commit(&mut current, next)
    }

    /// Přesune znak do kategorie `cat` (None = Nezařazené) před znak `before` (None = na konec).
    pub fn move_to(
        &self,
        c: &str,
        cat: Option<String>,
        before: Option<&str>,
    ) -> Result<Vec<FavChar>, String> {
        let mut current = self.guard();
        let mut next = current.clone();
        let from = next.iter().position(|f| f.c == c).ok_or("Znak není v oblíbených")?;
        let mut item = next.remove(from);
        item.cat = cat;
        let to = match before {
            Some(b) => next.iter().position(|f| f.c == b).ok_or("Cílový znak neexistuje")?,
            None => next.len(),
        };
        next.insert(to, item);
        self.commit(&mut current, next)
    }

    pub fn uncategorize(&self, cat_id: &str) -> Result<(), String> {
        let mut current = self.guard();
        let mut next = current.clone();
        for f in next.iter_mut() {
            if f.cat.as_deref() == Some(cat_id) {
                f.cat = None;
            }
        }
        self.commit(&mut current, next).map(|_| ())
    }
}

/// Napíše znak přímo do původního okna (bez zásahu do schránky).
/// `kind` je "emoji" nebo "symbol", podle toho se řídí zavření okna.
#[tauri::command]
pub async fn type_text(
    text: String,
    kind: String,
    app: AppHandle,
    prev: State<'_, PrevWindow>,
    recents: State<'_, Recents>,
    store: State<'_, Store>,
) -> Result<Vec<String>, String> {
    valid_char(&text)?;
    let close = {
        let c = store.close_after();
        match kind.as_str() {
            "emoji" => c.emoji,
            "symbol" => c.symbol,
            other => return Err(format!("Neznámý typ znaku: {other}")),
        }
    };
    if !close {
        store.block_hide_for(Duration::from_millis(800));
    }

    let typed = paste::type_into_previous(&prev, &text);
    if close {
        crate::hide_window(&app);
    }
    typed?;
    recents.0.push_front(&text)
}

#[tauri::command]
pub fn get_favorites(favorites: State<Favorites>) -> Vec<FavChar> {
    favorites.list()
}

#[tauri::command]
pub fn toggle_favorite(text: String, favorites: State<Favorites>) -> Result<Vec<FavChar>, String> {
    valid_char(&text)?;
    favorites.toggle(&text)
}

/// Napíše text zkratky do původního okna (nové řádky jako Enter).
#[tauri::command]
pub async fn snippet_insert(
    id: i64,
    app: AppHandle,
    prev: State<'_, PrevWindow>,
    store: State<'_, Store>,
) -> Result<(), String> {
    let text = store.snippet_text(id)?;
    let close = store.close_after().text;
    if !close {
        store.block_hide_for(Duration::from_millis(800));
    }
    let typed = paste::type_into_previous(&prev, &text);
    if close {
        crate::hide_window(&app);
    }
    typed
}