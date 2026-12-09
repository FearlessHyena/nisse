<p align="center">
  <img src="../../crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  <a href="../../README.md">English</a> · <a href="README.da.md">Dansk</a> · <a href="README.de.md">Deutsch</a> · <b>Español</b> · <a href="README.fr.md">Français</a> · <a href="README.nb.md">Norsk</a> · <a href="README.fi.md">Suomi</a> · <a href="README.sv.md">Svenska</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a>
</p>

<p align="center">
  Lleva tus juegos de Steam y sus partidas guardadas de Windows a Linux, sin volver a descargar los juegos.
</p>

<p align="center">
  <img src="../../docs/screenshots/library.webp" alt="La biblioteca: cada juego de Steam con su portada, si se abrió en Linux y cuándo se jugó por última vez" width="860">
</p>

En el folclore nórdico, un nisse es un pequeño espíritu de la casa con gorro rojo que cuida de la granja. Este cuida de tus juegos.

## Funciones

- **Migrar juegos** de una unidad de Windows a tu biblioteca de Steam en Linux. Cada archivo se comprueba tras copiarlo, y una copia detenida sigue donde se quedó. Los juegos que también tienen versión para Linux conservan la versión de Windows que jugabas, con Proton elegido para ellos, salvo que los cambies a Linux.
- **Restaurar partidas** desde una copia de seguridad de [Ludusavi](https://github.com/mtkennerly/ludusavi) o directamente desde una unidad de Windows. La vista previa muestra lo que recibe cada juego y avisa cuando la partida de este PC es más reciente que la copia.
- **Arreglar juegos que no arrancan**: dale a un juego una carpeta de Windows nueva, o activa los nombres de archivo al estilo Windows (donde "Save.dat" y "save.dat" son el mismo archivo).
- **Actividad** muestra cada cambio por día. Las restauraciones y los cambios de carpeta se pueden deshacer, todos a la vez o juego a juego.

## Seguro por diseño

- **Primero la vista previa.** Nada cambia hasta que has visto lo que va a pasar.
- **No se borra nada.** Las partidas y carpetas sustituidas se guardan como copias de reserva hasta que las mandas a la papelera.
- **Las unidades de Windows solo se leen.** Una unidad que monta Nisse se monta en solo lectura y se desmonta al cerrar Nisse.
- **Primero se cierra Steam** siempre que Nisse cambia algo que Steam usa.

## Capturas

<table>
  <tr>
    <td><img src="../../docs/screenshots/migrate.webp" alt="Migrar juegos: los juegos de una unidad de Windows, con sus tamaños"></td>
    <td><img src="../../docs/screenshots/restore.webp" alt="Restaurar partidas: la vista previa de cada juego en su portada, un aviso de que la partida de este PC es más reciente"></td>
  </tr>
  <tr>
    <td align="center">Migra juegos desde una unidad de Windows</td>
    <td align="center">Restaura partidas, con vista previa por juego</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/game.webp" alt="La página de un juego: su Proton, su valoración en ProtonDB, arreglos e historial"></td>
    <td><img src="../../docs/screenshots/activity.webp" alt="Actividad: cambios agrupados por día, con deshacer"></td>
  </tr>
  <tr>
    <td align="center">La página de un juego, con arreglos y su valoración en ProtonDB</td>
    <td align="center">Cada cambio por día, con deshacer</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/home-hygge.webp" alt="La pantalla de inicio con el estilo pintado Hygge"></td>
    <td><img src="../../docs/screenshots/library-light.webp" alt="La biblioteca con el tema claro"></td>
  </tr>
  <tr>
    <td align="center">Estilo de imágenes pintado</td>
    <td align="center">Tema claro</td>
  </tr>
</table>

## Instalación

Aún no hay paquetes. Compila Nisse con Rust 1.100 o más reciente:

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

Algunas funciones necesitan herramientas extra. Ajustes muestra cuáles faltan y cómo instalarlas.

| Herramienta | Necesaria para |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | juegos que aún no has abierto en Linux (Nisse puede descargarlo; necesita python3) |
| e2fsprogs (`chattr`, `lsattr`) | nombres de archivo al estilo Windows |
| curl | descargas |

## Primeros pasos

1. **Migrar juegos**: elige tu unidad de Windows, marca los juegos, vista previa, empezar. Después deja que Steam verifique cada juego una vez (Propiedades › Archivos instalados › Verificar integridad).
2. **Restaurar partidas**: elige tu copia de seguridad de Ludusavi, marca los juegos, vista previa, restaurar.
3. Abre cada juego y comprueba tu progreso. Conserva la copia de seguridad hasta haberlo hecho.

¿Por qué no simplemente Steam Cloud? Muchos juegos no lo usan, y los que lo usan a menudo sincronizan solo parte de tu progreso, o lo hacen de forma distinta en Windows y en Linux.

## Privacidad

Nisse funciona sin conexión. Solo se conecta para:

- **La lista de ubicaciones de partidas de Ludusavi** (desde GitHub), si aún no está en tu PC o la actualizas.
- **umu-launcher** (desde sus versiones en GitHub), solo cuando pulsas Descargar. Se comprueba su suma de verificación.
- **Insignias de compatibilidad**, solo si las activas en Ajustes: el número de Steam de cada juego va a [ProtonDB](https://www.protondb.com), y la lista de antitrampas viene de [AreWeAntiCheatYet](https://areweanticheatyet.com).

## Línea de comandos

Las funciones principales de la app también funcionan desde la terminal. Los comandos que cambian archivos son simulacros hasta que añades `--apply`.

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

`nisse help COMMAND` explica cada uno (en inglés).

<details>
<summary>Detalles</summary>

- `BACKUP` es una carpeta de copia de seguridad de Ludusavi en el formato predeterminado "simple". Las copias zip y diferenciales no son compatibles.
- Los archivos sustituidos se guardan como `*.before-ludusavi`, los prefijos sustituidos como `<appid>.before-umu-<time>` y las carpetas `drive_c` antiguas como `drive_c.no-casefold-<time>`.
- Cada ejecución que cambia algo queda registrada en `~/.local/state/nisse/runs/`. `history` lista las ejecuciones y sus copias guardadas; `undo` solo devuelve archivos que no han cambiado desde entonces.
- `cloud-check` compara una copia de seguridad con la lista de archivos en la nube de Steam de su última sincronización en este PC. Valve no documenta esa lista.
- `migrate` no copia el contenido del Workshop.
- Códigos de salida: 0 hecho, 1 algo falló, 2 prefijo creado pero sin distinguir mayúsculas como el de Steam, 130 interrumpido.

</details>

## Idiomas

La app está en inglés, danés, finés, francés, alemán, japonés, coreano, noruego, chino simplificado y tradicional, español y sueco (todos salvo el inglés traducidos a máquina por ahora). La línea de comandos solo está en inglés. Este README también está traducido a máquina; las correcciones son bienvenidas.

## Licencia

- El código fuente de Nisse está bajo [GPL-3.0-or-later](../../LICENSE).
- La app usa [Slint](https://slint.dev) con su opción GPL-3.0-only, así que el `nisse-gui` compilado es GPL-3.0-only.
- Los títulos de los banners usan la fuente [Fraunces](https://github.com/undercasetype/Fraunces) (SIL Open Font License 1.1, `crates/nisse-gui/assets/fonts/OFL.txt`).
- Los datos de compatibilidad vienen de [ProtonDB](https://www.protondb.com) y [AreWeAntiCheatYet](https://areweanticheatyet.com) (MIT).

Pruebas: [docs/TESTING.md](../TESTING.md).
