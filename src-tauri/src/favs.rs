use std::{
    fs, io,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::picker::{FavChar, Favorites};
use crate::store::Store;

const MAX_CATS: usize = 50;
const MAX_NAME_CHARS: usize = 40;

const UNCAT: &str = "_uncat";

#[derive(Clone, Serialize, Deserialize)]
pub struct FavCat {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct FavCats {
    #[serde(default)]
    pub history: Vec<FavCat>,
    #[serde(default)]
    pub emoji: Vec<FavCat>,
    #[serde(default)]
    pub symbols: Vec<FavCat>,
}

impl FavCats {
    fn scope(&self, scope: &str) -> Result<&Vec<FavCat>, String> {
        match scope {
            "history" => Ok(&self.history),
            "emoji" => Ok(&self.emoji),
            "symbols" => Ok(&self.symbols),
            other => Err(format!("Neznámý rozsah: {other}")),
        }
    }

    fn scope_mut(&mut self, scope: &str) -> Result<&mut Vec<FavCat>, String> {
        match scope {
            "history" => Ok(&mut self.history),
            "emoji" => Ok(&mut self.emoji),
            "symbols" => Ok(&mut self.symbols),
            other => Err(format!("Neznámý rozsah: {other}")),
        }
    }

    /// „Nezařazené“ je v každém seznamu jako speciální položka, aby šlo přesouvat jako kategorie.
    fn ensure_uncat(&mut self) {
        for list in [&mut self.history, &mut self.emoji, &mut self.symbols] {
            if !list.iter().any(|c| c.id == UNCAT) {
                list.push(FavCat { id: UNCAT.to_string(), name: "Nezařazené".to_string() });
            }
        }
    }
}

pub struct FavState {
    file: PathBuf,
    cats: Mutex<FavCats>,
}

impl FavState {
    pub fn init(app: &AppHandle) -> Result<Self, String> {
        let file = app
            .path()
            .app_config_dir()
            .map_err(|e| e.to_string())?
            .join("fav_categories.json");
        let mut cats = match fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str::<FavCats>(&text).unwrap_or_else(|e| {
                eprintln!("poškozený fav_categories.json: {e}");
                FavCats::default()
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => FavCats::default(),
            Err(e) => {
                eprintln!("fav_categories.json nelze číst: {e}");
                FavCats::default()
            }
        };
        cats.ensure_uncat();
        Ok(Self { file, cats: Mutex::new(cats) })
    }

    fn guard(&self) -> MutexGuard<'_, FavCats> {
        self.cats.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn has(&self, scope: &str, id: &str) -> Result<bool, String> {
        Ok(self.guard().scope(scope)?.iter().any(|c| c.id == id))
    }

    /// Upraví kopii, zapíše ji a až potom ji vezme za platnou.
    fn edit(&self, f: impl FnOnce(&mut FavCats) -> Result<(), String>) -> Result<FavCats, String> {
        let mut current = self.guard();
        let mut next = current.clone();
        next.ensure_uncat();
        f(&mut next)?;
        let json = serde_json::to_string_pretty(&next).map_err(|e| e.to_string())?;
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        fs::write(&self.file, json).map_err(|e| e.to_string())?;
        *current = next.clone();
        Ok(next)
    }
}

fn clean_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("Název kategorie nesmí být prázdný".into());
    }
    if n.chars().count() > MAX_NAME_CHARS {
        return Err(format!("Název může mít nejvýš {MAX_NAME_CHARS} znaků"));
    }
    Ok(n.to_string())
}

fn new_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("c{nanos:x}")
}

#[tauri::command]
pub fn get_fav_cats(state: State<FavState>) -> FavCats {
    state.guard().clone()
}

#[tauri::command]
pub fn fav_cat_create(
    scope: String,
    name: String,
    state: State<FavState>,
) -> Result<FavCats, String> {
    let name = clean_name(&name)?;
    state.edit(|c| {
        let list = c.scope_mut(&scope)?;
        if list.len() >= MAX_CATS {
            return Err(format!("Nejvýš {MAX_CATS} kategorií"));
        }
        if list.iter().any(|x| x.name.to_lowercase() == name.to_lowercase()) {
            return Err("Kategorie s tímto názvem už existuje".into());
        }
        list.push(FavCat { id: new_id(), name });
        Ok(())
    })
}

#[tauri::command]
pub fn fav_cat_rename(
    scope: String,
    id: String,
    name: String,
    state: State<FavState>,
) -> Result<FavCats, String> {
    let name = clean_name(&name)?;
    if id == UNCAT {
        return Err("Kategorii Nezařazené nejde přejmenovat ani smazat".into());
    }
    state.edit(|c| {
        let list = c.scope_mut(&scope)?;
        if list.iter().any(|x| x.id != id && x.name.to_lowercase() == name.to_lowercase()) {
            return Err("Kategorie s tímto názvem už existuje".into());
        }
        let cat = list.iter_mut().find(|x| x.id == id).ok_or("Kategorie neexistuje")?;
        cat.name = name;
        Ok(())
    })
}

/// Přesune kategorii před kategorii `before` (None = na konec).
#[tauri::command]
pub fn fav_cat_move(
    scope: String,
    id: String,
    before: Option<String>,
    state: State<FavState>,
) -> Result<FavCats, String> {
    state.edit(|c| {
        let list = c.scope_mut(&scope)?;
        let from = list.iter().position(|x| x.id == id).ok_or("Kategorie neexistuje")?;
        let cat = list.remove(from);
        let to = match &before {
            Some(b) => list
                .iter()
                .position(|x| &x.id == b)
                .ok_or("Cílová kategorie neexistuje")?,
            None => list.len(),
        };
        list.insert(to, cat);
        Ok(())
    })
}

/// Smaže kategorii, její položky se vrátí mezi Nezařazené.
#[tauri::command]
pub fn fav_cat_delete(
    scope: String,
    id: String,
    state: State<FavState>,
    store: State<Store>,
    favs: State<Favorites>,
) -> Result<FavCats, String> {
    if id == UNCAT {
        return Err("Kategorii Nezařazené nejde přejmenovat ani smazat".into());
    }
    let cats = state.edit(|c| {
        let list = c.scope_mut(&scope)?;
        let pos = list.iter().position(|x| x.id == id).ok_or("Kategorie neexistuje")?;
        list.remove(pos);
        Ok(())
    })?;
    if scope == "history" {
        store.uncategorize(&id)?;
    } else {
        favs.uncategorize(&id)?;
    }
    Ok(cats)
}

#[tauri::command]
pub fn fav_item_move(
    id: i64,
    cat: Option<String>,
    before: Option<i64>,
    state: State<FavState>,
    store: State<Store>,
) -> Result<(), String> {
    let cat = cat.filter(|c| c != UNCAT);
    if let Some(c) = &cat {
        if !state.has("history", c)? {
            return Err("Kategorie neexistuje".into());
        }
    }
    store.move_favorite(id, cat.as_deref(), before)
}

#[tauri::command]
pub fn fav_char_move(
    scope: String,
    text: String,
    cat: Option<String>,
    before: Option<String>,
    state: State<FavState>,
    favs: State<Favorites>,
) -> Result<Vec<FavChar>, String> {
    let cat = cat.filter(|c| c != UNCAT);
    if scope == "history" {
        return Err("Neplatný rozsah".into());
    }
    if let Some(c) = &cat {
        if !state.has(&scope, c)? {
            return Err("Kategorie neexistuje".into());
        }
    }
    favs.move_to(&text, cat, before.as_deref())
}