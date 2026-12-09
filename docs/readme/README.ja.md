<p align="center">
  <img src="../../crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  <a href="../../README.md">English</a> · <a href="README.da.md">Dansk</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <a href="README.fr.md">Français</a> · <a href="README.nb.md">Norsk</a> · <a href="README.fi.md">Suomi</a> · <a href="README.sv.md">Svenska</a> · <b>日本語</b> · <a href="README.ko.md">한국어</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a>
</p>

<p align="center">
  Steam のゲームとセーブデータを、ゲームを再ダウンロードせずに Windows から Linux へ移行します。
</p>

<p align="center">
  <img src="../../docs/screenshots/library.webp" alt="ライブラリ：Steam のすべてのゲームとカバー、Linux で起動済みかどうか、最後に遊んだ日" width="860">
</p>

北欧の民話では、ニッセは赤い帽子をかぶった小さな家の精で、農場を見守っています。このニッセが見守るのはあなたのゲームです。

## 機能

- **ゲームの移行**：Windows ドライブから Linux の Steam ライブラリへ。コピー後にすべてのファイルを確認し、止めたコピーは続きから再開します。Linux 版もあるゲームは、Linux 版に切り替えない限り、遊んでいた Windows 版のまま Proton を選んで残します。
- **セーブの復元**：[Ludusavi](https://github.com/mtkennerly/ludusavi) のバックアップから、または Windows ドライブから直接。プレビューで各ゲームに何が入るかを示し、この PC のセーブのほうが新しいときは警告します。
- **起動しないゲームの修正**：ゲームに新しい Windows フォルダーを用意するか、Windows 式のファイル名（"Save.dat" と "save.dat" が同じファイルになる）を有効にします。
- **アクティビティ**：すべての変更を日ごとに一覧表示。復元とフォルダーの変更は、まとめてでもゲームごとにでも元に戻せます。

## 安全な設計

- **まずプレビュー。** 何が起きるかを確認するまで、何も変わりません。
- **何も削除しません。** 置き換えたセーブやフォルダーは、ゴミ箱に移すまで安全コピーとして残ります。
- **Windows ドライブは読み取るだけ。** Nisse がマウントするドライブは読み取り専用でマウントされ、Nisse を閉じるとアンマウントされます。
- **先に Steam を終了。** Steam が使うものを Nisse が変更するときは毎回そうします。

## スクリーンショット

<table>
  <tr>
    <td><img src="../../docs/screenshots/migrate.webp" alt="ゲームの移行：Windows ドライブ上のゲームとそのサイズ"></td>
    <td><img src="../../docs/screenshots/restore.webp" alt="セーブの復元：各ゲームのカバーにプレビュー、この PC のセーブのほうが新しいという警告がひとつ"></td>
  </tr>
  <tr>
    <td align="center">Windows ドライブからゲームを移行</td>
    <td align="center">ゲームごとのプレビュー付きでセーブを復元</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/game.webp" alt="ゲームのページ：Proton、ProtonDB の評価、修正、履歴"></td>
    <td><img src="../../docs/screenshots/activity.webp" alt="アクティビティ：日ごとにまとめた変更と元に戻す操作"></td>
  </tr>
  <tr>
    <td align="center">修正と ProtonDB の評価があるゲームのページ</td>
    <td align="center">日ごとのすべての変更、元に戻すことも可能</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/home-hygge.webp" alt="絵画風のピクチャースタイル Hygge のホーム画面"></td>
    <td><img src="../../docs/screenshots/library-light.webp" alt="ライトテーマのライブラリ"></td>
  </tr>
  <tr>
    <td align="center">絵画風のピクチャースタイル</td>
    <td align="center">ライトテーマ</td>
  </tr>
</table>

## インストール

パッケージはまだありません。Rust 1.100 以降で Nisse をビルドしてください：

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

一部の機能には追加のツールが必要です。足りないものとそのインストール方法は設定に表示されます。

| ツール | 必要な場面 |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | Linux でまだ起動していないゲーム（Nisse がダウンロード可能。python3 が必要） |
| e2fsprogs (`chattr`, `lsattr`) | Windows 式のファイル名 |
| curl | ダウンロード |

## はじめに

1. **ゲームの移行**：Windows ドライブを選び、ゲームにチェックを入れ、プレビューして開始。その後、Steam で各ゲームを一度検証します（プロパティ › インストール済みファイル › 整合性を確認）。
2. **セーブの復元**：Ludusavi のバックアップを選び、ゲームにチェックを入れ、プレビューして復元。
3. 各ゲームを起動して進行状況を確認します。確認が済むまでバックアップは残しておいてください。

Steam クラウドだけではだめなの？多くのゲームは使っておらず、使っているゲームも進行の一部しか同期しなかったり、Windows と Linux で同期のしかたが違ったりします。

## プライバシー

Nisse はオフラインで動きます。オンラインになるのは次のときだけです：

- **Ludusavi のセーブ場所リスト**（GitHub から）：まだ PC にないときか、更新するとき。
- **umu-launcher**（GitHub のリリースから）：ダウンロードをクリックしたときだけ。チェックサムを確認します。
- **互換性バッジ**：設定で有効にした場合だけ。各ゲームの Steam 番号を [ProtonDB](https://www.protondb.com) に送り、アンチチートのリストを [AreWeAntiCheatYet](https://areweanticheatyet.com) から取得します。

## コマンドライン

アプリの主な機能はターミナルからも使えます。ファイルを変更するコマンドは、`--apply` を付けるまで試し実行です。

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

`nisse help COMMAND` で各コマンドの説明が見られます（英語）。

<details>
<summary>詳細</summary>

- `BACKUP` は既定の "simple" 形式の Ludusavi バックアップフォルダーです。zip と差分バックアップには対応していません。
- 置き換えたファイルは `*.before-ludusavi`、置き換えたプレフィックスは `<appid>.before-umu-<time>`、古い `drive_c` フォルダーは `drive_c.no-casefold-<time>` として残ります。
- 何かを変更した実行はすべて `~/.local/state/nisse/runs/` に記録されます。`history` は実行と残したコピーを一覧表示し、`undo` はその後変更されていないファイルだけを元に戻します。
- `cloud-check` は、バックアップを、この PC での最後の同期時の Steam のクラウドファイル一覧と比べます。Valve はこの一覧を文書化していません。
- `migrate` はワークショップのコンテンツをコピーしません。
- 終了コード：0 完了、1 何かが失敗、2 プレフィックスは作成したが Steam のように大文字小文字を区別しない設定になっていない、130 中断。

</details>

## 言語

アプリは英語、デンマーク語、フィンランド語、フランス語、ドイツ語、日本語、韓国語、ノルウェー語、簡体字・繁体字中国語、スペイン語、スウェーデン語に対応しています（英語以外は今のところ機械翻訳）。コマンドラインは英語のみです。この README も機械翻訳です。修正は歓迎します。

## ライセンス

- Nisse のソースコードは [GPL-3.0-or-later](../../LICENSE) です。
- アプリは [Slint](https://slint.dev) を GPL-3.0-only の選択肢で使っているため、ビルドした `nisse-gui` は GPL-3.0-only です。
- バナーのタイトルには [Fraunces](https://github.com/undercasetype/Fraunces) フォント（SIL Open Font License 1.1、`crates/nisse-gui/assets/fonts/OFL.txt`）を使っています。
- 互換性データは [ProtonDB](https://www.protondb.com) と [AreWeAntiCheatYet](https://areweanticheatyet.com)（MIT）から取得しています。

テスト：[docs/TESTING.md](../TESTING.md)。
