# clipglass

Správce schránky, emoji, speciálních znaků a vlastních zkratek pro Windows 11. Nahrazuje **Win+V** a **Win+.** a má skleněný vzhled s neonem, který si můžeš upravit.

Postaveno na [Tauri 2](https://tauri.app/) (Rust + TypeScript). Všechna data zůstávají v tvém počítači.

## Co umí

- **Historie schránky**: text a obrázky, hledání (toleruje překlepy a dívá se i na části slov), oblíbené v kategoriích (řadí se přetažením).
- **Emoji** s českými názvy a vyhledáváním.
- **Speciální znaky** rozdělené do skupin, s vyhledáváním.
- **Zkratky**: napíšeš `jméno` a vloží se zvolený text.
- **Zámek heslem**: historie se šifruje (AES-256-GCM-SIV, klíč z hesla přes Argon2). Při zapnutí dostaneš obnovovací klíč pro případ, že heslo zapomeneš.
- **Režim bez převzetí fokusu**: okno se ovládá klávesami i myší, ale aplikace pod ním (třeba hra s chatem) zůstane aktivní a kliky a klávesy mimo okno nedostane.
- **Soukromí**: pozastavení sledování (tray nebo tlačítko), ignorované aplikace, názvy oken a slova, automatické mazání starých položek, limity velikosti a počtu.
- **Vzhled**: vestavěné motivy (výchozí neon sklo, Windows 11, Web), vlastní CSS a [online editor vzhledu](https://misak750.github.io/clipglass/).
- Moduly lze jednotlivě vypnout a každý má vlastní zkratku. Aplikace běží v tray, umí spuštění s Windows.

## Instalace

1. Otevři [Releases](https://github.com/MiSaK750/clipglass/releases) a stáhni `clipglass_*_x64-setup.exe`.
2. Spusť instalátor.

Instalátor zatím není podepsaný, takže Windows SmartScreen může zobrazit varování. Klikni na **Další informace → Přesto spustit**.

## Ovládání

| Zkratka | Co dělá |
| --- | --- |
| `Alt+V` | historie schránky |
| `Alt+.` | emoji |

Speciální znaky a Zkratky nemají výchozí zkratku. Nastavíš ji v **Nastavení → Moduly**.

V okně: šipky, `Enter` (vložit), `Tab` (přepnutí záložky), `Esc` (zavřít). Psaním se hledá. `Ctrl+Shift+Backspace` vrátí výchozí vzhled, kdyby tě vlastní CSS zablokovalo.

## Data a soukromí

- Nastavení je v `%APPDATA%\com.misak750.clipglass\settings.json`.
- Databáze s historií je tamtéž, nebo v cestě, kterou nastavíš. Historii lze držet jen v paměti, pak se po vypnutí smaže.
- Aplikace nepřipojuje nic k internetu.
- Tlačítko Zkopírovat u obnovovacího klíče ho nezapíše do historie. Vestavěnou historii Windows (Win+V) ale spravuje systém, vypni ji, pokud ji nechceš.

## Omezení

- Pouze Windows 11.
- Hry v exkluzivním celoobrazovkovém režimu okno skryjí.
- V režimu bez převzetí fokusu se v hledání neskládají mrtvé klávesy (např. čárka s písmenem).
- Hra, která čte klávesnici nebo myš přímo (raw input), může vstup vidět i při zapnutém režimu bez fokusu.

## Sestavení ze zdrojů

Potřebuješ [Node.js](https://nodejs.org/), [Rust](https://rustup.rs/), Microsoft C++ Build Tools a WebView2 (je součástí Windows 11).

```
npm install
npm run tauri dev
```

Instalátor:

```
npm run tauri build -- --bundles nsis
```

Hotový soubor je v `src-tauri\target\release\bundle\nsis\`.

## Editor vzhledu

[misak750.github.io/clipglass](https://misak750.github.io/clipglass/) je samostatná stránka bez instalace. Vzhled (CSS) si v ní upravíš a živě uvidíš, pak ho vložíš do aplikace. Obsahuje i nápovědu, kterou můžeš dát AI, aby ti CSS napsala.

## Licence

[MIT](LICENSE) © MiSaK750
