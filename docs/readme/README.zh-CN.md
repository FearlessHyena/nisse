<p align="center">
  <img src="../../crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  <a href="../../README.md">English</a> · <a href="README.da.md">Dansk</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <a href="README.fr.md">Français</a> · <a href="README.nb.md">Norsk</a> · <a href="README.fi.md">Suomi</a> · <a href="README.sv.md">Svenska</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> · <b>简体中文</b> · <a href="README.zh-TW.md">繁體中文</a>
</p>

<p align="center">
  把你的 Steam 游戏和存档从 Windows 迁移到 Linux，无需重新下载游戏。
</p>

<p align="center">
  <img src="../../docs/screenshots/library.webp" alt="游戏库：每个 Steam 游戏及其封面、是否已在 Linux 上启动过、上次游玩时间" width="860">
</p>

在北欧民间传说中，nisse 是一位戴红帽子、照看农场的小家灵。这一位照看的是你的游戏。

## 功能

- **迁移游戏**：从 Windows 磁盘迁移到 Linux 上的 Steam 库。复制后会检查每个文件，中途停止的复制会从停下的地方继续。同时有 Linux 版本的游戏会保留你玩过的 Windows 版本，并为它选好 Proton，除非你把它切换到 Linux 版本。
- **恢复存档**：从 [Ludusavi](https://github.com/mtkennerly/ludusavi) 备份或直接从 Windows 磁盘恢复。预览会显示每个游戏将得到什么，并在此电脑上的存档比备份更新时发出提醒。
- **修复无法启动的游戏**：给游戏一个新的 Windows 文件夹，或开启 Windows 式文件名（"Save.dat" 和 "save.dat" 算作同一个文件）。
- **活动**：按天列出每一项更改。恢复和文件夹更改都可以撤销，可以一次全部撤销，也可以逐个游戏撤销。

## 安全的设计

- **先预览。** 在你看到将会发生什么之前，什么都不会改变。
- **不删除任何内容。** 被替换的存档和文件夹会作为安全副本保留，直到你把它们移到回收站。
- **Windows 磁盘只读不写。** Nisse 挂载的磁盘以只读方式挂载，并在你关闭 Nisse 时卸载。
- **先关闭 Steam。** 每当 Nisse 要更改 Steam 使用的东西时都会这样做。

## 截图

<table>
  <tr>
    <td><img src="../../docs/screenshots/migrate.webp" alt="迁移游戏：Windows 磁盘上的游戏及其大小"></td>
    <td><img src="../../docs/screenshots/restore.webp" alt="恢复存档：每个游戏封面上的预览，一条此电脑上的存档较新的提醒"></td>
  </tr>
  <tr>
    <td align="center">从 Windows 磁盘迁移游戏</td>
    <td align="center">恢复存档，每个游戏都有预览</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/game.webp" alt="游戏页面：它的 Proton、ProtonDB 评级、修复和历史记录"></td>
    <td><img src="../../docs/screenshots/activity.webp" alt="活动：按天分组的更改，可撤销"></td>
  </tr>
  <tr>
    <td align="center">游戏页面，带修复和 ProtonDB 评级</td>
    <td align="center">按天列出的每项更改，可撤销</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/home-hygge.webp" alt="手绘图片风格 Hygge 的主页"></td>
    <td><img src="../../docs/screenshots/library-light.webp" alt="浅色主题的游戏库"></td>
  </tr>
  <tr>
    <td align="center">手绘图片风格</td>
    <td align="center">浅色主题</td>
  </tr>
</table>

## 安装

目前还没有软件包。请用 Rust 1.100 或更新版本构建 Nisse：

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

部分功能需要额外的工具。设置中会显示缺少哪些以及如何安装。

| 工具 | 用于 |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | 尚未在 Linux 上启动过的游戏（Nisse 可以下载它；需要 python3） |
| e2fsprogs (`chattr`, `lsattr`) | Windows 式文件名 |
| curl | 下载 |

## 入门

1. **迁移游戏**：选择你的 Windows 磁盘，勾选游戏，预览，开始。然后让 Steam 验证每个游戏一次（属性 › 已安装文件 › 验证完整性）。
2. **恢复存档**：选择你的 Ludusavi 备份，勾选游戏，预览，恢复。
3. 启动每个游戏并检查进度。在此之前请保留备份。

为什么不直接用 Steam 云？很多游戏不使用它，使用它的游戏也常常只同步部分进度，或者在 Windows 和 Linux 上同步的方式不同。

## 隐私

Nisse 可离线工作。它只在以下情况联网：

- **Ludusavi 的存档位置列表**（来自 GitHub）：当你的电脑上还没有，或你更新它时。
- **umu-launcher**（来自它的 GitHub 发布页）：只在你点击下载时。会校验它的校验和。
- **兼容性徽章**：只在你于设置中开启时。每个游戏的 Steam 编号会发送给 [ProtonDB](https://www.protondb.com)，反作弊列表来自 [AreWeAntiCheatYet](https://areweanticheatyet.com)。

## 命令行

应用的主要功能也可以在终端中使用。会更改文件的命令在你加上 `--apply` 之前都只是试运行。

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

`nisse help COMMAND` 会解释每个命令（英文）。

<details>
<summary>详情</summary>

- `BACKUP` 是默认 "simple" 格式的 Ludusavi 备份文件夹。不支持 zip 备份和差异备份。
- 被替换的文件保留为 `*.before-ludusavi`，被替换的前缀保留为 `<appid>.before-umu-<time>`，旧的 `drive_c` 文件夹保留为 `drive_c.no-casefold-<time>`。
- 每次做了更改的运行都会记录在 `~/.local/state/nisse/runs/` 中。`history` 列出这些运行及其保留的副本；`undo` 只放回此后未被更改的文件。
- `cloud-check` 将备份与 Steam 在此电脑上最后一次同步时的云文件列表进行比较。Valve 没有公开说明这个列表。
- `migrate` 不复制创意工坊内容。
- 退出代码：0 完成，1 有内容失败，2 已创建前缀但不像 Steam 那样不区分大小写，130 已中断。

</details>

## 语言

应用支持英语、丹麦语、芬兰语、法语、德语、日语、韩语、挪威语、简体和繁体中文、西班牙语和瑞典语（除英语外目前均为机器翻译）。命令行仅支持英语。本 README 也是机器翻译的，欢迎指正。

## 许可证

- Nisse 的源代码采用 [GPL-3.0-or-later](../../LICENSE) 许可。
- 应用以 GPL-3.0-only 选项使用 [Slint](https://slint.dev)，因此构建出的 `nisse-gui` 为 GPL-3.0-only。
- 横幅标题使用 [Fraunces](https://github.com/undercasetype/Fraunces) 字体（SIL Open Font License 1.1，`crates/nisse-gui/assets/fonts/OFL.txt`）。
- 兼容性数据来自 [ProtonDB](https://www.protondb.com) 和 [AreWeAntiCheatYet](https://areweanticheatyet.com)（MIT）。

测试：[docs/TESTING.md](../TESTING.md)。
