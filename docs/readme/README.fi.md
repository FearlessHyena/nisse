<p align="center">
  <img src="../../crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  <a href="../../README.md">English</a> · <a href="README.da.md">Dansk</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <a href="README.fr.md">Français</a> · <a href="README.nb.md">Norsk</a> · <b>Suomi</b> · <a href="README.sv.md">Svenska</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a>
</p>

<p align="center">
  Siirrä Steam-pelisi ja niiden tallennukset Windowsista Linuxiin lataamatta pelejä uudelleen.
</p>

<p align="center">
  <img src="../../docs/screenshots/library.webp" alt="Kirjasto: jokainen Steam-peli kansikuvineen, onko se käynnistetty Linuxissa ja milloin sitä viimeksi pelattiin" width="860">
</p>

Pohjoismaisessa kansanperinteessä nisse on pieni punalakkinen kodinhaltija, joka huolehtii tilasta. Tämä huolehtii peleistäsi.

## Ominaisuudet

- **Siirrä pelit** Windows-asemalta Steam-kirjastoosi Linuxissa. Jokainen tiedosto tarkistetaan kopioinnin jälkeen, ja pysäytetty kopiointi jatkuu siitä, mihin se jäi. Pelit, joista on myös Linux-versio, säilyttävät pelaamasi Windows-version ja niille valitun Protonin, ellet vaihda niitä Linux-versioon.
- **Palauta tallennukset** [Ludusavi](https://github.com/mtkennerly/ludusavi)-varmuuskopiosta tai suoraan Windows-asemalta. Esikatselu näyttää, mitä kukin peli saa, ja varoittaa, kun tämän PC:n tallennus on varmuuskopiota uudempi.
- **Korjaa pelit, jotka eivät käynnisty**: anna pelille uusi Windows-kansio tai ota käyttöön Windows-tyyliset tiedostonimet (joissa "Save.dat" ja "save.dat" ovat sama tiedosto).
- **Toiminta** näyttää jokaisen muutoksen päivittäin. Palautukset ja kansiomuutokset voi kumota, kaikki kerralla tai peli kerrallaan.

## Turvallinen alusta asti

- **Ensin esikatselu.** Mikään ei muutu, ennen kuin olet nähnyt, mitä tapahtuu.
- **Mitään ei poisteta.** Korvatut tallennukset ja kansiot säilytetään turvakopioina, kunnes siirrät ne roskakoriin.
- **Windows-asemilta vain luetaan.** Nissen liittämä asema liitetään vain luku -tilassa ja irrotetaan, kun suljet Nissen.
- **Steam suljetaan ensin** aina, kun Nisse muuttaa jotain, mitä Steam käyttää.

## Kuvakaappaukset

<table>
  <tr>
    <td><img src="../../docs/screenshots/migrate.webp" alt="Siirrä pelit: Windows-aseman pelit kokoineen"></td>
    <td><img src="../../docs/screenshots/restore.webp" alt="Palauta tallennukset: kunkin pelin esikatselu kansikuvassa, yksi varoitus siitä, että tämän PC:n tallennus on uudempi"></td>
  </tr>
  <tr>
    <td align="center">Siirrä pelit Windows-asemalta</td>
    <td align="center">Palauta tallennukset, esikatselu pelikohtaisesti</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/game.webp" alt="Pelin sivu: sen Proton, sen ProtonDB-arvio, korjaukset ja historia"></td>
    <td><img src="../../docs/screenshots/activity.webp" alt="Toiminta: muutokset päivittäin ryhmiteltyinä, kumoamisen kanssa"></td>
  </tr>
  <tr>
    <td align="center">Pelin sivu korjauksineen ja ProtonDB-arvioineen</td>
    <td align="center">Jokainen muutos päivittäin, kumottavissa</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/home-hygge.webp" alt="Aloitusnäkymä maalatussa Hygge-kuvatyylissä"></td>
    <td><img src="../../docs/screenshots/library-light.webp" alt="Kirjasto vaaleassa teemassa"></td>
  </tr>
  <tr>
    <td align="center">Maalattu kuvatyyli</td>
    <td align="center">Vaalea teema</td>
  </tr>
</table>

## Asennus

Paketteja ei vielä ole. Käännä Nisse Rust 1.100:lla tai uudemmalla:

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

Jotkin ominaisuudet tarvitsevat lisätyökaluja. Asetukset näyttää, mitkä puuttuvat ja miten ne asennetaan.

| Työkalu | Tarvitaan |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | peleihin, joita et ole vielä käynnistänyt Linuxissa (Nisse voi ladata sen; tarvitsee python3:n) |
| e2fsprogs (`chattr`, `lsattr`) | Windows-tyylisiin tiedostonimiin |
| curl | latauksiin |

## Alkuun

1. **Siirrä pelit**: valitse Windows-asemasi, valitse pelit, esikatsele, aloita. Anna sitten Steamin tarkistaa jokainen peli kerran (Ominaisuudet › Asennetut tiedostot › Tarkista eheys).
2. **Palauta tallennukset**: valitse Ludusavi-varmuuskopiosi, valitse pelit, esikatsele, palauta.
3. Käynnistä jokainen peli ja tarkista edistymisesi. Säilytä varmuuskopio siihen asti.

Miksei vain Steam Cloud? Monet pelit eivät käytä sitä, ja ne, jotka käyttävät, synkronoivat usein vain osan edistymisestäsi tai synkronoivat eri tavalla Windowsissa ja Linuxissa.

## Yksityisyys

Nisse toimii ilman verkkoa. Hän menee verkkoon vain näitä varten:

- **Ludusavin lista tallennuspaikoista** (GitHubista), jos se ei ole vielä PC:lläsi tai päivität sen.
- **umu-launcher** (sen GitHub-julkaisuista), vain kun napsautat Lataa. Sen tarkistussumma tarkistetaan.
- **Yhteensopivuusmerkit**, vain jos otat ne käyttöön Asetuksissa: kunkin pelin Steam-numero lähetetään [ProtonDB](https://www.protondb.com):lle, ja huijauksenestolista tulee [AreWeAntiCheatYet](https://areweanticheatyet.com)ista.

## Komentorivi

Sovelluksen pääominaisuudet toimivat myös päätteessä. Tiedostoja muuttavat komennot ovat kuivaharjoituksia, kunnes lisäät `--apply`.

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

`nisse help COMMAND` selittää jokaisen (englanniksi).

<details>
<summary>Lisätiedot</summary>

- `BACKUP` on Ludusavin varmuuskopiokansio oletusmuodossa "simple". Zip- ja differentiaalisia varmuuskopioita ei tueta.
- Korvatut tiedostot säilytetään nimellä `*.before-ludusavi`, korvatut prefixit nimellä `<appid>.before-umu-<time>`, vanhat `drive_c`-kansiot nimellä `drive_c.no-casefold-<time>`.
- Jokainen ajo, joka muuttaa jotain, kirjataan kansioon `~/.local/state/nisse/runs/`. `history` listaa ajot ja niiden säilytetyt kopiot; `undo` palauttaa vain tiedostot, jotka eivät ole muuttuneet sen jälkeen.
- `cloud-check` vertaa varmuuskopiota Steamin pilvitiedostojen listaan tämän PC:n viimeisimmästä synkronoinnista. Valve ei dokumentoi tätä listaa.
- `migrate` ei kopioi Workshop-sisältöä.
- Paluukoodit: 0 valmis, 1 jokin epäonnistui, 2 prefix tehty mutta ei kirjainkoosta riippumaton kuten Steamin, 130 keskeytetty.

</details>

## Kielet

Sovellus on saatavilla englanniksi, tanskaksi, suomeksi, ranskaksi, saksaksi, japaniksi, koreaksi, norjaksi, yksinkertaistetuksi ja perinteiseksi kiinaksi, espanjaksi ja ruotsiksi (kaikki paitsi englanti toistaiseksi konekäännettyjä). Komentorivi on vain englanniksi. Myös tämä README on konekäännetty; korjaukset ovat tervetulleita.

## Lisenssi

- Nissen lähdekoodi on [GPL-3.0-or-later](../../LICENSE)-lisenssin alainen.
- Sovellus käyttää [Slint](https://slint.dev)iä sen GPL-3.0-only-vaihtoehdolla, joten käännetty `nisse-gui` on GPL-3.0-only.
- Bannerien otsikot käyttävät [Fraunces](https://github.com/undercasetype/Fraunces)-fonttia (SIL Open Font License 1.1, `crates/nisse-gui/assets/fonts/OFL.txt`).
- Yhteensopivuustiedot tulevat [ProtonDB](https://www.protondb.com):stä ja [AreWeAntiCheatYet](https://areweanticheatyet.com)ista (MIT).

Testit: [docs/TESTING.md](../TESTING.md).
