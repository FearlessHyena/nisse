<p align="center">
  <img src="../../crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  <a href="../../README.md">English</a> · <a href="README.da.md">Dansk</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <a href="README.fr.md">Français</a> · <a href="README.nb.md">Norsk</a> · <a href="README.fi.md">Suomi</a> · <a href="README.sv.md">Svenska</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> · <a href="README.zh-CN.md">简体中文</a> · <b>繁體中文</b>
</p>

<p align="center">
  把你的 Steam 遊戲和存檔從 Windows 遷移到 Linux，不必重新下載遊戲。
</p>

<p align="center">
  <img src="../../docs/screenshots/library.webp" alt="收藏庫：每款 Steam 遊戲及其封面、是否已在 Linux 上啟動過、上次遊玩時間" width="860">
</p>

在北歐民間傳說中，nisse 是一位戴紅帽子、照看農場的小家靈。這一位照看的是你的遊戲。

## 功能

- **遷移遊戲**：從 Windows 磁碟遷移到 Linux 上的 Steam 收藏庫。複製後會檢查每個檔案，中途停止的複製會從停下的地方繼續。同時有 Linux 版本的遊戲會保留你玩過的 Windows 版本，並為它選好 Proton，除非你把它切換到 Linux 版本。
- **還原存檔**：從 [Ludusavi](https://github.com/mtkennerly/ludusavi) 備份或直接從 Windows 磁碟還原。預覽會顯示每款遊戲將得到什麼，並在此電腦上的存檔比備份更新時發出提醒。
- **修復無法啟動的遊戲**：給遊戲一個新的 Windows 資料夾，或開啟 Windows 式檔名（"Save.dat" 和 "save.dat" 算作同一個檔案）。
- **活動**：按天列出每一項變更。還原和資料夾變更都可以復原，可以一次全部復原，也可以逐款遊戲復原。

## 安全的設計

- **先預覽。** 在你看到將會發生什麼之前，什麼都不會改變。
- **不刪除任何內容。** 被替換的存檔和資料夾會作為安全副本保留，直到你把它們移到垃圾桶。
- **Windows 磁碟只讀不寫。** Nisse 掛載的磁碟以唯讀方式掛載，並在你關閉 Nisse 時取消掛載。
- **先關閉 Steam。** 每當 Nisse 要變更 Steam 使用的東西時都會這樣做。

## 截圖

<table>
  <tr>
    <td><img src="../../docs/screenshots/migrate.webp" alt="遷移遊戲：Windows 磁碟上的遊戲及其大小"></td>
    <td><img src="../../docs/screenshots/restore.webp" alt="還原存檔：每款遊戲封面上的預覽，一則此電腦上的存檔較新的提醒"></td>
  </tr>
  <tr>
    <td align="center">從 Windows 磁碟遷移遊戲</td>
    <td align="center">還原存檔，每款遊戲都有預覽</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/game.webp" alt="遊戲頁面：它的 Proton、ProtonDB 評級、修正和歷史記錄"></td>
    <td><img src="../../docs/screenshots/activity.webp" alt="活動：按天分組的變更，可復原"></td>
  </tr>
  <tr>
    <td align="center">遊戲頁面，含修正和 ProtonDB 評級</td>
    <td align="center">按天列出的每項變更，可復原</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/home-hygge.webp" alt="手繪圖片風格 Hygge 的首頁"></td>
    <td><img src="../../docs/screenshots/library-light.webp" alt="淺色主題的收藏庫"></td>
  </tr>
  <tr>
    <td align="center">手繪圖片風格</td>
    <td align="center">淺色主題</td>
  </tr>
</table>

## 安裝

目前還沒有套件。請用 Rust 1.100 或更新版本建置 Nisse：

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

部分功能需要額外的工具。設定中會顯示缺少哪些以及如何安裝。

| 工具 | 用於 |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | 尚未在 Linux 上啟動過的遊戲（Nisse 可以下載它；需要 python3） |
| e2fsprogs (`chattr`, `lsattr`) | Windows 式檔名 |
| curl | 下載 |

## 入門

1. **遷移遊戲**：選擇你的 Windows 磁碟，勾選遊戲，預覽，開始。然後讓 Steam 驗證每款遊戲一次（內容 › 已安裝的檔案 › 驗證遊戲檔案完整性）。
2. **還原存檔**：選擇你的 Ludusavi 備份，勾選遊戲，預覽，還原。
3. 啟動每款遊戲並檢查進度。在此之前請保留備份。

為什麼不直接用 Steam 雲端？很多遊戲不使用它，使用它的遊戲也常常只同步部分進度，或者在 Windows 和 Linux 上同步的方式不同。

## 隱私

Nisse 可離線運作。它只在以下情況連網：

- **Ludusavi 的存檔位置清單**（來自 GitHub）：當你的電腦上還沒有，或你更新它時。
- **umu-launcher**（來自它的 GitHub 發布頁）：只在你點擊下載時。會驗證它的檢查碼。
- **相容性徽章**：只在你於設定中開啟時。每款遊戲的 Steam 編號會傳送給 [ProtonDB](https://www.protondb.com)，反作弊清單來自 [AreWeAntiCheatYet](https://areweanticheatyet.com)。

## 命令列

應用程式的主要功能也可以在終端機中使用。會變更檔案的命令在你加上 `--apply` 之前都只是試執行。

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

`nisse help COMMAND` 會解釋每個命令（英文）。

<details>
<summary>詳情</summary>

- `BACKUP` 是預設 "simple" 格式的 Ludusavi 備份資料夾。不支援 zip 備份和差異備份。
- 被替換的檔案保留為 `*.before-ludusavi`，被替換的前綴保留為 `<appid>.before-umu-<time>`，舊的 `drive_c` 資料夾保留為 `drive_c.no-casefold-<time>`。
- 每次做了變更的執行都會記錄在 `~/.local/state/nisse/runs/` 中。`history` 列出這些執行及其保留的副本；`undo` 只放回此後未被變更的檔案。
- `cloud-check` 將備份與 Steam 在此電腦上最後一次同步時的雲端檔案清單進行比較。Valve 沒有公開說明這份清單。
- `migrate` 不複製工作坊內容。
- 結束代碼：0 完成，1 有內容失敗，2 已建立前綴但不像 Steam 那樣不區分大小寫，130 已中斷。

</details>

## 語言

應用程式支援英語、丹麥語、芬蘭語、法語、德語、日語、韓語、挪威語、簡體和繁體中文、西班牙語和瑞典語（除英語外目前皆為機器翻譯）。命令列僅支援英語。本 README 也是機器翻譯的，歡迎指正。

## 授權

- Nisse 的原始碼採用 [GPL-3.0-or-later](../../LICENSE) 授權。
- 應用程式以 GPL-3.0-only 選項使用 [Slint](https://slint.dev)，因此建置出的 `nisse-gui` 為 GPL-3.0-only。
- 橫幅標題使用 [Fraunces](https://github.com/undercasetype/Fraunces) 字型（SIL Open Font License 1.1，`crates/nisse-gui/assets/fonts/OFL.txt`）。
- 相容性資料來自 [ProtonDB](https://www.protondb.com) 和 [AreWeAntiCheatYet](https://areweanticheatyet.com)（MIT）。

測試：[docs/TESTING.md](../TESTING.md)。
