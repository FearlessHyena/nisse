<p align="center">
  <img src="../../crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  <a href="../../README.md">English</a> · <a href="README.da.md">Dansk</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <b>Français</b> · <a href="README.nb.md">Norsk</a> · <a href="README.fi.md">Suomi</a> · <a href="README.sv.md">Svenska</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a>
</p>

<p align="center">
  Passez vos jeux Steam et leurs sauvegardes de Windows à Linux, sans retélécharger les jeux.
</p>

<p align="center">
  <img src="../../docs/screenshots/library.webp" alt="La bibliothèque : chaque jeu Steam avec sa jaquette, s'il a été lancé sur Linux et quand il a été joué pour la dernière fois" width="860">
</p>

Dans le folklore nordique, un nisse est un petit esprit de la maison au bonnet rouge qui veille sur la ferme. Celui-ci veille sur vos jeux.

## Fonctionnalités

- **Migrer des jeux** d'un disque Windows vers votre bibliothèque Steam sous Linux. Chaque fichier est vérifié après la copie, et une copie arrêtée reprend là où elle s'était arrêtée. Les jeux qui ont aussi une version Linux gardent la version Windows à laquelle vous jouiez, avec un Proton choisi pour eux, sauf si vous les passez à Linux.
- **Restaurer des sauvegardes** depuis une copie de sauvegarde [Ludusavi](https://github.com/mtkennerly/ludusavi) ou directement depuis un disque Windows. L'aperçu montre ce que reçoit chaque jeu, et prévient quand la sauvegarde de ce PC est plus récente que la copie.
- **Réparer les jeux qui ne démarrent pas** : donnez à un jeu un dossier Windows neuf, ou activez les noms de fichiers à la Windows (où « Save.dat » et « save.dat » sont le même fichier).
- **Activité** liste chaque changement par jour. Les restaurations et les changements de dossier peuvent être annulés, tous d'un coup ou jeu par jeu.

## Sûr par conception

- **D'abord l'aperçu.** Rien ne change avant que vous ayez vu ce qui va se passer.
- **Rien n'est supprimé.** Les sauvegardes et dossiers remplacés sont gardés comme copies de sécurité jusqu'à ce que vous les mettiez à la corbeille.
- **Les disques Windows sont seulement lus.** Un disque que Nisse monte l'est en lecture seule, et il est démonté quand vous fermez Nisse.
- **Steam est fermé d'abord** chaque fois que Nisse change quelque chose que Steam utilise.

## Captures d'écran

<table>
  <tr>
    <td><img src="../../docs/screenshots/migrate.webp" alt="Migrer des jeux : les jeux d'un disque Windows, avec leur taille"></td>
    <td><img src="../../docs/screenshots/restore.webp" alt="Restaurer : l'aperçu de chaque jeu sur sa jaquette, un avertissement que la sauvegarde de ce PC est plus récente"></td>
  </tr>
  <tr>
    <td align="center">Migrer des jeux depuis un disque Windows</td>
    <td align="center">Restaurer des sauvegardes, avec un aperçu par jeu</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/game.webp" alt="La page d'un jeu : son Proton, sa note ProtonDB, ses corrections et son historique"></td>
    <td><img src="../../docs/screenshots/activity.webp" alt="Activité : les changements regroupés par jour, avec annulation"></td>
  </tr>
  <tr>
    <td align="center">La page d'un jeu, avec corrections et note ProtonDB</td>
    <td align="center">Chaque changement par jour, avec annulation</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/home-hygge.webp" alt="L'écran d'accueil dans le style d'images peint Hygge"></td>
    <td><img src="../../docs/screenshots/library-light.webp" alt="La bibliothèque dans le thème clair"></td>
  </tr>
  <tr>
    <td align="center">Style d'images peint</td>
    <td align="center">Thème clair</td>
  </tr>
</table>

## Installation

Il n'y a pas encore de paquets. Compilez Nisse avec Rust 1.100 ou plus récent :

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

Certaines fonctionnalités ont besoin d'outils en plus. Réglages montre ceux qui manquent et comment les installer.

| Outil | Nécessaire pour |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | les jeux pas encore lancés sur Linux (Nisse peut le télécharger ; nécessite python3) |
| e2fsprogs (`chattr`, `lsattr`) | les noms de fichiers à la Windows |
| curl | les téléchargements |

## Premiers pas

1. **Migrer des jeux** : choisissez votre disque Windows, cochez les jeux, aperçu, lancez. Puis laissez Steam vérifier chaque jeu une fois (Propriétés › Fichiers installés › Vérifier l'intégrité).
2. **Restaurer** : choisissez votre copie de sauvegarde Ludusavi, cochez les jeux, aperçu, restaurez.
3. Lancez chaque jeu et vérifiez votre progression. Gardez la copie de sauvegarde jusque-là.

Pourquoi pas simplement Steam Cloud ? Beaucoup de jeux ne l'utilisent pas, et ceux qui l'utilisent ne synchronisent souvent qu'une partie de votre progression, ou différemment sous Windows et sous Linux.

## Vie privée

Nisse fonctionne hors ligne. Il ne se connecte que pour :

- **La liste des emplacements de sauvegarde de Ludusavi** (depuis GitHub), si elle n'est pas encore sur votre PC ou si vous la mettez à jour.
- **umu-launcher** (depuis ses versions GitHub), seulement quand vous cliquez sur Télécharger. Sa somme de contrôle est vérifiée.
- **Les badges de compatibilité**, seulement si vous les activez dans Réglages : le numéro Steam de chaque jeu part vers [ProtonDB](https://www.protondb.com), et la liste anti-triche vient de [AreWeAntiCheatYet](https://areweanticheatyet.com).

## Ligne de commande

Les fonctions principales de l'app marchent aussi depuis le terminal. Les commandes qui modifient des fichiers sont des simulations tant que vous n'ajoutez pas `--apply`.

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

`nisse help COMMAND` explique chacune (en anglais).

<details>
<summary>Détails</summary>

- `BACKUP` est un dossier de copie de sauvegarde Ludusavi au format par défaut « simple ». Les copies zip et différentielles ne sont pas prises en charge.
- Les fichiers remplacés sont gardés en `*.before-ludusavi`, les préfixes remplacés en `<appid>.before-umu-<time>`, les anciens dossiers `drive_c` en `drive_c.no-casefold-<time>`.
- Chaque exécution qui change quelque chose est journalisée dans `~/.local/state/nisse/runs/`. `history` liste les exécutions et leurs copies gardées ; `undo` ne remet que les fichiers inchangés depuis.
- `cloud-check` compare une copie de sauvegarde avec la liste des fichiers cloud de Steam lors de sa dernière synchronisation sur ce PC. Valve ne documente pas cette liste.
- `migrate` ne copie pas le contenu du Workshop.
- Codes de sortie : 0 terminé, 1 un échec, 2 préfixe créé mais pas insensible à la casse comme celui de Steam, 130 interrompu.

</details>

## Langues

L'app existe en anglais, danois, finnois, français, allemand, japonais, coréen, norvégien, chinois simplifié et traditionnel, espagnol et suédois (toutes sauf l'anglais traduites automatiquement pour l'instant). La ligne de commande est en anglais seulement. Ce README est lui aussi traduit automatiquement ; les corrections sont les bienvenues.

## Licence

- Le code source de Nisse est sous [GPL-3.0-or-later](../../LICENSE).
- L'app utilise [Slint](https://slint.dev) sous son option GPL-3.0-only, donc le `nisse-gui` compilé est GPL-3.0-only.
- Les titres des bannières utilisent la police [Fraunces](https://github.com/undercasetype/Fraunces) (SIL Open Font License 1.1, `crates/nisse-gui/assets/fonts/OFL.txt`).
- Les données de compatibilité viennent de [ProtonDB](https://www.protondb.com) et [AreWeAntiCheatYet](https://areweanticheatyet.com) (MIT).

Tests : [docs/TESTING.md](../TESTING.md).
