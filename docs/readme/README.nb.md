<p align="center">
  <img src="../../crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  <a href="../../README.md">English</a> · <a href="README.da.md">Dansk</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <a href="README.fr.md">Français</a> · <b>Norsk</b> · <a href="README.fi.md">Suomi</a> · <a href="README.sv.md">Svenska</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a>
</p>

<p align="center">
  Flytt Steam-spillene dine og lagringene deres fra Windows til Linux, uten å laste ned spillene på nytt.
</p>

<p align="center">
  <img src="../../docs/screenshots/library.webp" alt="Biblioteket: hvert Steam-spill med omslag, om det er startet på Linux og når det sist ble spilt" width="860">
</p>

I nordisk folketro er en nisse et lite husvesen med rød lue som passer på gården. Denne passer på spillene dine.

## Funksjoner

- **Flytt spill** fra en Windows-disk til Steam-biblioteket ditt på Linux. Hver fil sjekkes etter kopiering, og en stoppet kopiering fortsetter der den slapp. Spill som også har en Linux-versjon, beholder Windows-versjonen du spilte, med Proton valgt for dem, med mindre du bytter dem til Linux.
- **Gjenopprett lagringer** fra en [Ludusavi](https://github.com/mtkennerly/ludusavi)-sikkerhetskopi eller rett fra en Windows-disk. Forhåndsvisningen viser hva hvert spill får, og varsler når lagringen på denne PC-en er nyere enn sikkerhetskopien.
- **Fiks spill som ikke starter**: gi et spill en ny Windows-mappe, eller slå på filnavn i Windows-stil (der "Save.dat" og "save.dat" er samme fil).
- **Aktivitet** viser hver endring per dag. Gjenopprettinger og mappeendringer kan angres, alle på én gang eller ett spill om gangen.

## Trygg fra starten

- **Forhåndsvisning først.** Ingenting endres før du har sett hva som vil skje.
- **Ingenting slettes.** Erstattede lagringer og mapper beholdes som sikkerhetskopier til du flytter dem til papirkurven.
- **Windows-disker blir bare lest.** En disk Nisse monterer, monteres skrivebeskyttet og avmonteres når du lukker Nisse.
- **Steam lukkes først** hver gang Nisse endrer noe Steam bruker.

## Skjermbilder

<table>
  <tr>
    <td><img src="../../docs/screenshots/migrate.webp" alt="Flytt spill: spillene på en Windows-disk, med størrelsene"></td>
    <td><img src="../../docs/screenshots/restore.webp" alt="Gjenopprett lagringer: hvert spills forhåndsvisning på omslaget, ett varsel om at lagringen på denne PC-en er nyere"></td>
  </tr>
  <tr>
    <td align="center">Flytt spill fra en Windows-disk</td>
    <td align="center">Gjenopprett lagringer, med forhåndsvisning per spill</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/game.webp" alt="Et spills side: Proton, ProtonDB-vurdering, rettinger og historikk"></td>
    <td><img src="../../docs/screenshots/activity.webp" alt="Aktivitet: endringer gruppert per dag, med angre"></td>
  </tr>
  <tr>
    <td align="center">Et spills side, med rettinger og ProtonDB-vurdering</td>
    <td align="center">Hver endring per dag, med angre</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/home-hygge.webp" alt="Hjemskjermen i den malte bildestilen Hygge"></td>
    <td><img src="../../docs/screenshots/library-light.webp" alt="Biblioteket i det lyse temaet"></td>
  </tr>
  <tr>
    <td align="center">Malt bildestil</td>
    <td align="center">Lyst tema</td>
  </tr>
</table>

## Installer

Det finnes ingen pakker ennå. Bygg Nisse med Rust 1.100 eller nyere:

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

Noen funksjoner trenger ekstra verktøy. Innstillinger viser hvilke som mangler og hvordan du installerer dem.

| Verktøy | Trengs for |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | spill du ikke har startet på Linux ennå (Nisse kan laste det ned; trenger python3) |
| e2fsprogs (`chattr`, `lsattr`) | filnavn i Windows-stil |
| curl | nedlastinger |

## Kom i gang

1. **Flytt spill**: velg Windows-disken din, huk av spillene, forhåndsvis, start. La så Steam bekrefte hvert spill én gang (Egenskaper › Installerte filer › Bekreft integriteten).
2. **Gjenopprett lagringer**: velg Ludusavi-sikkerhetskopien din, huk av spillene, forhåndsvis, gjenopprett.
3. Start hvert spill og sjekk fremgangen din. Behold sikkerhetskopien til du har gjort det.

Hvorfor ikke bare Steam Cloud? Mange spill bruker det ikke, og de som gjør det, synkroniserer ofte bare deler av fremgangen din, eller synkroniserer ulikt på Windows og Linux.

## Personvern

Nisse fungerer uten nett. Han går bare på nett for:

- **Ludusavis liste over lagringsplasser** (fra GitHub), hvis den ikke er på PC-en din ennå eller du oppdaterer den.
- **umu-launcher** (fra GitHub-utgivelsene), bare når du klikker Last ned. Sjekksummen kontrolleres.
- **Kompatibilitetsmerker**, bare hvis du slår dem på i Innstillinger: hvert spills Steam-nummer sendes til [ProtonDB](https://www.protondb.com), og juksebeskyttelseslisten kommer fra [AreWeAntiCheatYet](https://areweanticheatyet.com).

## Kommandolinje

Appens hovedfunksjoner fungerer også i terminalen. Kommandoer som endrer filer, er prøvekjøringer til du legger til `--apply`.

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

`nisse help COMMAND` forklarer hver enkelt (på engelsk).

<details>
<summary>Detaljer</summary>

- `BACKUP` er en Ludusavi-sikkerhetskopimappe i standardformatet "simple". Zip- og differensielle sikkerhetskopier støttes ikke.
- Erstattede filer beholdes som `*.before-ludusavi`, erstattede prefikser som `<appid>.before-umu-<time>`, gamle `drive_c`-mapper som `drive_c.no-casefold-<time>`.
- Hver kjøring som endrer noe, logges i `~/.local/state/nisse/runs/`. `history` viser kjøringene og kopiene de beholdt; `undo` legger bare tilbake filer som er uendret siden.
- `cloud-check` sammenligner en sikkerhetskopi med Steams liste over skyfiler fra siste synkronisering på denne PC-en. Valve dokumenterer ikke den listen.
- `migrate` kopierer ikke Workshop-innhold.
- Avslutningskoder: 0 ferdig, 1 noe mislyktes, 2 prefiks laget, men ikke uavhengig av store og små bokstaver som Steams, 130 avbrutt.

</details>

## Språk

Appen finnes på engelsk, dansk, finsk, fransk, tysk, japansk, koreansk, norsk, forenklet og tradisjonell kinesisk, spansk og svensk (alle unntatt engelsk maskinoversatt foreløpig). Kommandolinjen finnes bare på engelsk. Denne README-en er også maskinoversatt; rettelser er velkomne.

## Lisens

- Nisses kildekode er under [GPL-3.0-or-later](../../LICENSE).
- Appen bruker [Slint](https://slint.dev) under GPL-3.0-only-valget, så den bygde `nisse-gui` er GPL-3.0-only.
- Bannertitlene bruker skriften [Fraunces](https://github.com/undercasetype/Fraunces) (SIL Open Font License 1.1, `crates/nisse-gui/assets/fonts/OFL.txt`).
- Kompatibilitetsdata kommer fra [ProtonDB](https://www.protondb.com) og [AreWeAntiCheatYet](https://areweanticheatyet.com) (MIT).

Tester: [docs/TESTING.md](../TESTING.md).
