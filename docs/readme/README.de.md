<p align="center">
  <img src="../../crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  <a href="../../README.md">English</a> · <a href="README.da.md">Dansk</a> · <b>Deutsch</b> · <a href="README.es.md">Español</a> · <a href="README.fr.md">Français</a> · <a href="README.nb.md">Norsk</a> · <a href="README.fi.md">Suomi</a> · <a href="README.sv.md">Svenska</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a>
</p>

<p align="center">
  Zieh deine Steam-Spiele und ihre Spielstände von Windows auf Linux um, ohne die Spiele neu herunterzuladen.
</p>

<p align="center">
  <img src="../../docs/screenshots/library.webp" alt="Die Bibliothek: jedes Steam-Spiel mit Cover, ob es auf Linux gestartet wurde und wann es zuletzt gespielt wurde" width="860">
</p>

In der nordischen Folklore ist ein Nisse ein kleiner Hausgeist mit roter Mütze, der sich um den Hof kümmert. Dieser hier kümmert sich um deine Spiele.

## Funktionen

- **Spiele umziehen** von einem Windows-Laufwerk in deine Steam-Bibliothek auf Linux. Jede Datei wird nach dem Kopieren geprüft, und eine angehaltene Kopie macht dort weiter, wo sie aufgehört hat. Spiele, die auch eine Linux-Version haben, behalten die Windows-Version, die du gespielt hast, mit passend gewähltem Proton, außer du stellst sie auf Linux um.
- **Spielstände wiederherstellen** aus einer [Ludusavi](https://github.com/mtkennerly/ludusavi)-Sicherung oder direkt von einem Windows-Laufwerk. Die Vorschau zeigt, was jedes Spiel bekommt, und warnt, wenn der Spielstand auf diesem PC neuer ist als die Sicherung.
- **Spiele reparieren, die nicht starten**: Gib einem Spiel einen frischen Windows-Ordner oder schalte Windows-Dateinamen ein (bei denen "Save.dat" und "save.dat" dieselbe Datei sind).
- **Aktivität** listet jede Änderung nach Tagen. Wiederherstellungen und Ordneränderungen lassen sich rückgängig machen, alle auf einmal oder Spiel für Spiel.

## Sicher gebaut

- **Erst die Vorschau.** Nichts ändert sich, bevor du gesehen hast, was passieren wird.
- **Nichts wird gelöscht.** Ersetzte Spielstände und Ordner werden als Sicherheitskopien aufbewahrt, bis du sie in den Papierkorb verschiebst.
- **Windows-Laufwerke werden nur gelesen.** Ein Laufwerk, das Nisse einhängt, wird schreibgeschützt eingehängt und beim Schließen von Nisse wieder ausgehängt.
- **Steam wird zuerst geschlossen**, wann immer Nisse etwas ändert, das Steam benutzt.

## Bildschirmfotos

<table>
  <tr>
    <td><img src="../../docs/screenshots/migrate.webp" alt="Spiele umziehen: die Spiele auf einem Windows-Laufwerk mit ihren Größen"></td>
    <td><img src="../../docs/screenshots/restore.webp" alt="Spielstände wiederherstellen: die Vorschau jedes Spiels auf seinem Cover, eine Warnung, dass der Spielstand auf diesem PC neuer ist"></td>
  </tr>
  <tr>
    <td align="center">Spiele von einem Windows-Laufwerk umziehen</td>
    <td align="center">Spielstände wiederherstellen, mit Vorschau pro Spiel</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/game.webp" alt="Die Seite eines Spiels: sein Proton, seine ProtonDB-Bewertung, Reparaturen und Verlauf"></td>
    <td><img src="../../docs/screenshots/activity.webp" alt="Aktivität: Änderungen nach Tagen, mit Rückgängig"></td>
  </tr>
  <tr>
    <td align="center">Die Seite eines Spiels, mit Reparaturen und ProtonDB-Bewertung</td>
    <td align="center">Jede Änderung nach Tagen, mit Rückgängig</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/home-hygge.webp" alt="Der Startbildschirm im gemalten Bildstil Hygge"></td>
    <td><img src="../../docs/screenshots/library-light.webp" alt="Die Bibliothek im hellen Farbschema"></td>
  </tr>
  <tr>
    <td align="center">Gemalter Bildstil</td>
    <td align="center">Helles Farbschema</td>
  </tr>
</table>

## Installation

Es gibt noch keine Pakete. Baue Nisse mit Rust 1.100 oder neuer:

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

Manche Funktionen brauchen zusätzliche Werkzeuge. Die Einstellungen zeigen, welche fehlen und wie man sie installiert.

| Werkzeug | Gebraucht für |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | Spiele, die du auf Linux noch nicht gestartet hast (Nisse kann es herunterladen; braucht python3) |
| e2fsprogs (`chattr`, `lsattr`) | Windows-Dateinamen |
| curl | Downloads |

## Erste Schritte

1. **Spiele umziehen**: Wähle dein Windows-Laufwerk, hake die Spiele an, Vorschau, starten. Lass Steam danach jedes Spiel einmal prüfen (Eigenschaften › Installierte Dateien › Integrität prüfen).
2. **Spielstände wiederherstellen**: Wähle deine Ludusavi-Sicherung, hake die Spiele an, Vorschau, wiederherstellen.
3. Starte jedes Spiel und prüfe deinen Fortschritt. Behalte die Sicherung, bis du das getan hast.

Warum nicht einfach die Steam Cloud? Viele Spiele nutzen sie nicht, und die, die es tun, synchronisieren oft nur einen Teil deines Fortschritts oder unter Windows und Linux unterschiedlich.

## Datenschutz

Nisse arbeitet offline. Er geht nur online für:

- **Ludusavis Liste der Speicherorte** (von GitHub), wenn sie noch nicht auf deinem PC ist oder du sie aktualisierst.
- **umu-launcher** (aus seinen GitHub-Releases), nur wenn du auf Herunterladen klickst. Seine Prüfsumme wird kontrolliert.
- **Kompatibilitätsabzeichen**, nur wenn du sie in den Einstellungen einschaltest: Die Steam-Nummer jedes Spiels geht an [ProtonDB](https://www.protondb.com), und die Anti-Cheat-Liste kommt von [AreWeAntiCheatYet](https://areweanticheatyet.com).

## Befehlszeile

Die wichtigsten Funktionen der App gibt es auch im Terminal. Befehle, die Dateien ändern, sind Probeläufe, bis du `--apply` anhängst.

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

`nisse help COMMAND` erklärt jeden Befehl (auf Englisch).

<details>
<summary>Details</summary>

- `BACKUP` ist ein Ludusavi-Sicherungsordner im Standardformat "simple". Zip- und differenzielle Sicherungen werden nicht unterstützt.
- Ersetzte Dateien werden als `*.before-ludusavi` aufbewahrt, ersetzte Prefixe als `<appid>.before-umu-<time>`, alte `drive_c`-Ordner als `drive_c.no-casefold-<time>`.
- Jeder Lauf, der etwas ändert, wird in `~/.local/state/nisse/runs/` protokolliert. `history` listet die Läufe und ihre aufbewahrten Kopien; `undo` legt nur Dateien zurück, die seitdem unverändert sind.
- `cloud-check` vergleicht eine Sicherung mit Steams Liste der Cloud-Dateien aus der letzten Synchronisation auf diesem PC. Valve dokumentiert diese Liste nicht.
- `migrate` kopiert keine Workshop-Inhalte.
- Exit-Codes: 0 fertig, 1 etwas ist fehlgeschlagen, 2 Prefix angelegt, aber nicht wie bei Steam ohne Unterscheidung von Groß- und Kleinschreibung, 130 abgebrochen.

</details>

## Sprachen

Die App gibt es auf Englisch, Dänisch, Finnisch, Französisch, Deutsch, Japanisch, Koreanisch, Norwegisch, vereinfachtem und traditionellem Chinesisch, Spanisch und Schwedisch (alle außer Englisch vorerst maschinell übersetzt). Die Befehlszeile gibt es nur auf Englisch. Auch diese README ist maschinell übersetzt; Korrekturen sind willkommen.

## Lizenz

- Nisses Quellcode steht unter der [GPL-3.0-or-later](../../LICENSE).
- Die App nutzt [Slint](https://slint.dev) unter dessen Option GPL-3.0-only, daher ist das gebaute `nisse-gui` GPL-3.0-only.
- Bannertitel nutzen die Schrift [Fraunces](https://github.com/undercasetype/Fraunces) (SIL Open Font License 1.1, `crates/nisse-gui/assets/fonts/OFL.txt`).
- Kompatibilitätsdaten kommen von [ProtonDB](https://www.protondb.com) und [AreWeAntiCheatYet](https://areweanticheatyet.com) (MIT).

Tests: [docs/TESTING.md](../TESTING.md).
