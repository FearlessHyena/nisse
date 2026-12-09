<p align="center">
  <img src="../../crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  <a href="../../README.md">English</a> · <b>Dansk</b> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <a href="README.fr.md">Français</a> · <a href="README.nb.md">Norsk</a> · <a href="README.fi.md">Suomi</a> · <a href="README.sv.md">Svenska</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a>
</p>

<p align="center">
  Flyt dine Steam-spil og deres gemte spil fra Windows til Linux uden at hente spillene igen.
</p>

<p align="center">
  <img src="../../docs/screenshots/library.webp" alt="Biblioteket: hvert Steam-spil med omslag, om det er startet på Linux, og hvornår det sidst blev spillet" width="860">
</p>

I nordisk folketro er en nisse et lille husvæsen med rød hue, der passer på gården. Denne passer på dine spil.

## Funktioner

- **Flyt spil** fra et Windows-drev til dit Steam-bibliotek på Linux. Hver fil tjekkes efter kopiering, og en stoppet kopiering fortsætter, hvor den slap. Spil, der også har en Linux-version, beholder den Windows-version, du spillede, med Proton valgt til dem, medmindre du skifter dem til Linux.
- **Gendan gemte spil** fra en [Ludusavi](https://github.com/mtkennerly/ludusavi)-backup eller direkte fra et Windows-drev. Forhåndsvisningen viser, hvad hvert spil får, og advarer, når det gemte spil på denne pc er nyere end backuppen.
- **Ret spil, der ikke vil starte**: giv et spil en ny Windows-mappe, eller slå filnavne i Windows-stil til (hvor "Save.dat" og "save.dat" er den samme fil).
- **Aktivitet** viser hver ændring pr. dag. Gendannelser og mappeændringer kan fortrydes, alle på én gang eller ét spil ad gangen.

## Sikker fra starten

- **Forhåndsvisning først.** Intet ændres, før du har set, hvad der vil ske.
- **Intet slettes.** Erstattede gemte spil og mapper beholdes som sikkerhedskopier, til du flytter dem til papirkurven.
- **Windows-drev bliver kun læst.** Et drev, som Nisse monterer, monteres skrivebeskyttet og afmonteres, når du lukker Nisse.
- **Steam lukkes først**, hver gang Nisse ændrer noget, Steam bruger.

## Skærmbilleder

<table>
  <tr>
    <td><img src="../../docs/screenshots/migrate.webp" alt="Flyt spil: spillene på et Windows-drev med deres størrelser"></td>
    <td><img src="../../docs/screenshots/restore.webp" alt="Gendan gemte spil: hvert spils forhåndsvisning på omslaget, én advarsel om at det gemte spil på denne pc er nyere"></td>
  </tr>
  <tr>
    <td align="center">Flyt spil fra et Windows-drev</td>
    <td align="center">Gendan gemte spil med forhåndsvisning pr. spil</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/game.webp" alt="Et spils side: dets Proton, dets ProtonDB-vurdering, rettelser og historik"></td>
    <td><img src="../../docs/screenshots/activity.webp" alt="Aktivitet: ændringer grupperet pr. dag, med fortryd"></td>
  </tr>
  <tr>
    <td align="center">Et spils side med rettelser og ProtonDB-vurdering</td>
    <td align="center">Hver ændring pr. dag, med fortryd</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/home-hygge.webp" alt="Startskærmen i den malede billedstil Hygge"></td>
    <td><img src="../../docs/screenshots/library-light.webp" alt="Biblioteket i det lyse tema"></td>
  </tr>
  <tr>
    <td align="center">Malet billedstil</td>
    <td align="center">Lyst tema</td>
  </tr>
</table>

## Installation

Der er ingen pakker endnu. Byg Nisse med Rust 1.100 eller nyere:

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

Nogle funktioner kræver ekstra værktøjer. Indstillinger viser, hvilke der mangler, og hvordan du installerer dem.

| Værktøj | Kræves til |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | spil, du ikke har startet på Linux endnu (Nisse kan hente det; kræver python3) |
| e2fsprogs (`chattr`, `lsattr`) | filnavne i Windows-stil |
| curl | downloads |

## Kom i gang

1. **Flyt spil**: vælg dit Windows-drev, sæt flueben ved spillene, forhåndsvis, start. Lad så Steam bekræfte hvert spil én gang (Egenskaber › Installerede filer › Bekræft integritet).
2. **Gendan gemte spil**: vælg din Ludusavi-backup, sæt flueben ved spillene, forhåndsvis, gendan.
3. Start hvert spil, og tjek dine fremskridt. Behold backuppen, til du har gjort det.

Hvorfor ikke bare Steam Cloud? Mange spil bruger det ikke, og dem, der gør, synkroniserer ofte kun en del af dine fremskridt eller synkroniserer forskelligt på Windows og Linux.

## Privatliv

Nisse virker offline. Han går kun på nettet for:

- **Ludusavis liste over gemmesteder** (fra GitHub), hvis den ikke er på din pc endnu, eller du opdaterer den.
- **umu-launcher** (fra dets GitHub-udgivelser), kun når du klikker på Hent. Dets kontrolsum bekræftes.
- **Kompatibilitetsmærker**, kun hvis du slår dem til i Indstillinger: hvert spils Steam-nummer sendes til [ProtonDB](https://www.protondb.com), og snydebeskyttelseslisten kommer fra [AreWeAntiCheatYet](https://areweanticheatyet.com).

## Kommandolinje

Appens hovedfunktioner virker også i terminalen. Kommandoer, der ændrer filer, er prøvekørsler, indtil du tilføjer `--apply`.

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

`nisse help COMMAND` forklarer hver af dem (på engelsk).

<details>
<summary>Detaljer</summary>

- `BACKUP` er en Ludusavi-backupmappe i standardformatet "simple". Zip- og differentielle backupper understøttes ikke.
- Erstattede filer beholdes som `*.before-ludusavi`, erstattede præfikser som `<appid>.before-umu-<time>`, gamle `drive_c`-mapper som `drive_c.no-casefold-<time>`.
- Hver kørsel, der ændrer noget, logges i `~/.local/state/nisse/runs/`. `history` viser kørslerne og deres beholdte kopier; `undo` lægger kun filer tilbage, der er uændrede siden.
- `cloud-check` sammenligner en backup med Steams liste over cloudfiler fra den seneste synkronisering på denne pc. Valve dokumenterer ikke den liste.
- `migrate` kopierer ikke Workshop-indhold.
- Afslutningskoder: 0 færdig, 1 noget mislykkedes, 2 præfiks oprettet, men ikke uafhængigt af store og små bogstaver som Steams, 130 afbrudt.

</details>

## Sprog

Appen findes på engelsk, dansk, finsk, fransk, tysk, japansk, koreansk, norsk, forenklet og traditionelt kinesisk, spansk og svensk (alle undtagen engelsk maskinoversat indtil videre). Kommandolinjen findes kun på engelsk. Denne README er også maskinoversat; rettelser er velkomne.

## Licens

- Nisses kildekode er under [GPL-3.0-or-later](../../LICENSE).
- Appen bruger [Slint](https://slint.dev) under dets GPL-3.0-only-mulighed, så den byggede `nisse-gui` er GPL-3.0-only.
- Bannertitlerne bruger skrifttypen [Fraunces](https://github.com/undercasetype/Fraunces) (SIL Open Font License 1.1, `crates/nisse-gui/assets/fonts/OFL.txt`).
- Kompatibilitetsdata kommer fra [ProtonDB](https://www.protondb.com) og [AreWeAntiCheatYet](https://areweanticheatyet.com) (MIT).

Tests: [docs/TESTING.md](../TESTING.md).
