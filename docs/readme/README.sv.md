<p align="center">
  <img src="../../crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  <a href="../../README.md">English</a> · <a href="README.da.md">Dansk</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <a href="README.fr.md">Français</a> · <a href="README.nb.md">Norsk</a> · <a href="README.fi.md">Suomi</a> · <b>Svenska</b> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a>
</p>

<p align="center">
  Flytta dina Steam-spel och deras sparfiler från Windows till Linux, utan att ladda ner spelen igen.
</p>

<p align="center">
  <img src="../../docs/screenshots/library.webp" alt="Biblioteket: varje Steam-spel med omslag, om det har startats på Linux och när det senast spelades" width="860">
</p>

I nordisk folktro är en nisse ett litet husväsen i röd luva som sköter om gården. Den här sköter om dina spel.

## Funktioner

- **Flytta spel** från en Windows-enhet till ditt Steam-bibliotek på Linux. Varje fil kontrolleras efter kopieringen, och en stoppad kopiering fortsätter där den slutade. Spel som också har en Linux-version behåller Windows-versionen du spelade, med Proton valt åt dem, om du inte byter dem till Linux.
- **Återställ sparfiler** från en [Ludusavi](https://github.com/mtkennerly/ludusavi)-backup eller direkt från en Windows-enhet. Förhandsvisningen visar vad varje spel får, och varnar när sparfilen på den här datorn är nyare än backupen.
- **Laga spel som inte startar**: ge ett spel en ny Windows-mapp, eller slå på filnamn i Windows-stil (där "Save.dat" och "save.dat" är samma fil).
- **Aktivitet** listar varje ändring per dag. Återställningar och mappändringar kan ångras, alla på en gång eller ett spel i taget.

## Säker från grunden

- **Förhandsvisning först.** Inget ändras förrän du har sett vad som kommer att hända.
- **Inget raderas.** Ersatta sparfiler och mappar behålls som säkerhetskopior tills du flyttar dem till papperskorgen.
- **Windows-enheter läses bara.** En enhet som Nisse monterar monteras skrivskyddad och avmonteras när du stänger Nisse.
- **Steam stängs först** varje gång Nisse ändrar något som Steam använder.

## Skärmbilder

<table>
  <tr>
    <td><img src="../../docs/screenshots/migrate.webp" alt="Flytta spel: spelen på en Windows-enhet, med sina storlekar"></td>
    <td><img src="../../docs/screenshots/restore.webp" alt="Återställ sparfiler: varje spels förhandsvisning på omslaget, en varning om att sparfilen på den här datorn är nyare"></td>
  </tr>
  <tr>
    <td align="center">Flytta spel från en Windows-enhet</td>
    <td align="center">Återställ sparfiler, med förhandsvisning per spel</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/game.webp" alt="Ett spels sida: dess Proton, dess ProtonDB-betyg, fixar och historik"></td>
    <td><img src="../../docs/screenshots/activity.webp" alt="Aktivitet: ändringar per dag, med ångra"></td>
  </tr>
  <tr>
    <td align="center">Ett spels sida, med fixar och ProtonDB-betyg</td>
    <td align="center">Varje ändring per dag, med ångra</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/home-hygge.webp" alt="Hemskärmen i den målade bildstilen Hygge"></td>
    <td><img src="../../docs/screenshots/library-light.webp" alt="Biblioteket i det ljusa temat"></td>
  </tr>
  <tr>
    <td align="center">Målad bildstil</td>
    <td align="center">Ljust tema</td>
  </tr>
</table>

## Installera

Det finns inga paket än. Bygg Nisse med Rust 1.100 eller nyare:

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

Vissa funktioner behöver extra verktyg. Inställningar visar vilka som saknas och hur du installerar dem.

| Verktyg | Behövs för |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | spel du inte har startat på Linux än (Nisse kan ladda ner det; behöver python3) |
| e2fsprogs (`chattr`, `lsattr`) | filnamn i Windows-stil |
| curl | nedladdningar |

## Kom igång

1. **Flytta spel**: välj din Windows-enhet, bocka för spelen, förhandsvisa, starta. Låt sedan Steam verifiera varje spel en gång (Egenskaper › Installerade filer › Verifiera integriteten).
2. **Återställ sparfiler**: välj din Ludusavi-backup, bocka för spelen, förhandsvisa, återställ.
3. Starta varje spel och kontrollera dina framsteg. Behåll backupen tills du har gjort det.

Varför inte bara Steam Cloud? Många spel använder det inte, och de som gör det synkar ofta bara en del av dina framsteg, eller synkar olika på Windows och Linux.

## Integritet

Nisse fungerar offline. Han går bara ut på nätet för:

- **Ludusavis lista över sparplatser** (från GitHub), om den inte finns på din dator än eller om du uppdaterar den.
- **umu-launcher** (från dess GitHub-utgåvor), bara när du klickar på Ladda ner. Dess kontrollsumma verifieras.
- **Kompatibilitetsmärken**, bara om du slår på dem i Inställningar: varje spels Steam-nummer skickas till [ProtonDB](https://www.protondb.com), och fuskskyddslistan kommer från [AreWeAntiCheatYet](https://areweanticheatyet.com).

## Kommandorad

Appens huvudfunktioner fungerar också i terminalen. Kommandon som ändrar filer är provkörningar tills du lägger till `--apply`.

```sh
nisse doctor
nisse migrate DRIVE [APPID... | --all] [--to LIBRARY] [--linux-version APPID...] [--apply]
nisse restore BACKUP [--only GAME...] [--saves-only] [--create-prefix [--proton DIR]] [--json] [--apply]
nisse restore-drive DRIVE [--user NAME] [--path GAME=PATH] [same options as restore]
nisse cloud-check BACKUP [--only GAME...]
nisse history [RUN]
nisse undo RUN [--folders] [--apply]
nisse prefix create APPID --proton DIR [--move-existing]
nisse prefix casefold (APPID... | --all) [--apply]
```

`nisse help COMMAND` förklarar vart och ett (på engelska).

<details>
<summary>Detaljer</summary>

- `BACKUP` är en Ludusavi-backupmapp i standardformatet "simple". Zip- och differentiella backuper stöds inte.
- Ersatta filer behålls som `*.before-ludusavi`, ersatta prefix som `<appid>.before-umu-<time>`, gamla `drive_c`-mappar som `drive_c.no-casefold-<time>`.
- Varje körning som ändrar något loggas i `~/.local/state/nisse/runs/`. `history` listar körningarna och deras behållna kopior; `undo` lägger bara tillbaka filer som inte har ändrats sedan dess.
- `cloud-check` jämför en backup med Steams lista över molnfiler från den senaste synkningen på den här datorn. Valve dokumenterar inte den listan.
- `migrate` kopierar inte Workshop-innehåll.
- Slutkoder: 0 klart, 1 något misslyckades, 2 prefix skapat men inte skiftlägesokänsligt som Steams, 130 avbrutet.

</details>

## Språk

Appen finns på engelska, danska, finska, franska, tyska, japanska, koreanska, norska, förenklad och traditionell kinesiska, spanska och svenska (alla utom engelska maskinöversatta tills vidare). Kommandoraden finns bara på engelska. Den här README-filen är också maskinöversatt; rättelser är välkomna.

## Licens

- Nisses källkod är under [GPL-3.0-or-later](../../LICENSE).
- Appen använder [Slint](https://slint.dev) under dess GPL-3.0-only-alternativ, så det byggda `nisse-gui` är GPL-3.0-only.
- Banderollernas rubriker använder typsnittet [Fraunces](https://github.com/undercasetype/Fraunces) (SIL Open Font License 1.1, `crates/nisse-gui/assets/fonts/OFL.txt`).
- Kompatibilitetsdata kommer från [ProtonDB](https://www.protondb.com) och [AreWeAntiCheatYet](https://areweanticheatyet.com) (MIT).

Tester: [docs/TESTING.md](../TESTING.md).
