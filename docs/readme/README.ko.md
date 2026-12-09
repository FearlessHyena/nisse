<p align="center">
  <img src="../../crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  <a href="../../README.md">English</a> · <a href="README.da.md">Dansk</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <a href="README.fr.md">Français</a> · <a href="README.nb.md">Norsk</a> · <a href="README.fi.md">Suomi</a> · <a href="README.sv.md">Svenska</a> · <a href="README.ja.md">日本語</a> · <b>한국어</b> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a>
</p>

<p align="center">
  Steam 게임과 세이브를 게임을 다시 다운로드하지 않고 Windows에서 Linux로 옮깁니다.
</p>

<p align="center">
  <img src="../../docs/screenshots/library.webp" alt="라이브러리: 모든 Steam 게임과 표지, Linux에서 실행했는지 여부, 마지막으로 플레이한 때" width="860">
</p>

북유럽 민담에서 니세는 빨간 모자를 쓰고 농장을 돌보는 작은 집 요정입니다. 이 니세는 여러분의 게임을 돌봅니다.

## 기능

- **게임 이전**: Windows 드라이브에서 Linux의 Steam 라이브러리로. 복사한 뒤 모든 파일을 확인하고, 멈춘 복사는 멈춘 곳에서 이어집니다. Linux 버전도 있는 게임은 Linux로 바꾸지 않는 한, 플레이하던 Windows 버전을 그대로 두고 Proton을 골라 줍니다.
- **세이브 복원**: [Ludusavi](https://github.com/mtkennerly/ludusavi) 백업에서, 또는 Windows 드라이브에서 바로. 미리 보기로 게임마다 무엇이 들어가는지 보여 주고, 이 PC의 세이브가 백업보다 최근이면 경고합니다.
- **실행되지 않는 게임 고치기**: 게임에 새 Windows 폴더를 주거나, Windows 방식 파일 이름("Save.dat"와 "save.dat"가 같은 파일)을 켭니다.
- **활동**: 모든 변경을 날짜별로 보여 줍니다. 복원과 폴더 변경은 한꺼번에 또는 게임별로 되돌릴 수 있습니다.

## 안전한 설계

- **미리 보기 먼저.** 무슨 일이 일어날지 보기 전에는 아무것도 바뀌지 않습니다.
- **아무것도 삭제하지 않습니다.** 바뀐 세이브와 폴더는 휴지통으로 옮기기 전까지 안전 사본으로 보관됩니다.
- **Windows 드라이브는 읽기만 합니다.** Nisse가 마운트하는 드라이브는 읽기 전용으로 마운트되고, Nisse를 닫으면 마운트가 해제됩니다.
- **Steam을 먼저 닫습니다.** Nisse가 Steam이 쓰는 것을 바꿀 때마다 그렇습니다.

## 스크린샷

<table>
  <tr>
    <td><img src="../../docs/screenshots/migrate.webp" alt="게임 이전: Windows 드라이브의 게임과 크기"></td>
    <td><img src="../../docs/screenshots/restore.webp" alt="세이브 복원: 각 게임 표지 위의 미리 보기, 이 PC의 세이브가 더 최근이라는 경고 하나"></td>
  </tr>
  <tr>
    <td align="center">Windows 드라이브에서 게임 이전</td>
    <td align="center">게임별 미리 보기와 함께 세이브 복원</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/game.webp" alt="게임 페이지: Proton, ProtonDB 평가, 수정과 기록"></td>
    <td><img src="../../docs/screenshots/activity.webp" alt="활동: 날짜별로 묶은 변경과 되돌리기"></td>
  </tr>
  <tr>
    <td align="center">수정과 ProtonDB 평가가 있는 게임 페이지</td>
    <td align="center">날짜별 모든 변경, 되돌리기 가능</td>
  </tr>
  <tr>
    <td><img src="../../docs/screenshots/home-hygge.webp" alt="그림 스타일 Hygge의 홈 화면"></td>
    <td><img src="../../docs/screenshots/library-light.webp" alt="밝은 테마의 라이브러리"></td>
  </tr>
  <tr>
    <td align="center">그림 스타일</td>
    <td align="center">밝은 테마</td>
  </tr>
</table>

## 설치

아직 패키지가 없습니다. Rust 1.100 이상으로 Nisse를 빌드하세요:

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

일부 기능에는 추가 도구가 필요합니다. 설정에서 무엇이 없는지와 설치 방법을 보여 줍니다.

| 도구 | 필요한 곳 |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | Linux에서 아직 실행하지 않은 게임 (Nisse가 다운로드 가능, python3 필요) |
| e2fsprogs (`chattr`, `lsattr`) | Windows 방식 파일 이름 |
| curl | 다운로드 |

## 시작하기

1. **게임 이전**: Windows 드라이브를 고르고, 게임을 선택하고, 미리 보고, 시작합니다. 그런 다음 Steam에서 각 게임을 한 번 검사하세요 (속성 › 설치된 파일 › 무결성 검사).
2. **세이브 복원**: Ludusavi 백업을 고르고, 게임을 선택하고, 미리 보고, 복원합니다.
3. 각 게임을 실행해 진행 상황을 확인하세요. 확인할 때까지 백업은 보관하세요.

그냥 Steam 클라우드를 쓰면 안 되나요? 많은 게임이 쓰지 않고, 쓰는 게임도 진행 상황의 일부만 동기화하거나 Windows와 Linux에서 다르게 동기화하는 경우가 많습니다.

## 개인 정보

Nisse는 오프라인으로 동작합니다. 온라인에 접속하는 것은 다음 경우뿐입니다:

- **Ludusavi의 세이브 위치 목록** (GitHub에서): 아직 PC에 없거나 업데이트할 때.
- **umu-launcher** (GitHub 릴리스에서): 다운로드를 누를 때만. 체크섬을 확인합니다.
- **호환성 배지**: 설정에서 켠 경우에만. 각 게임의 Steam 번호가 [ProtonDB](https://www.protondb.com)로 가고, 안티치트 목록은 [AreWeAntiCheatYet](https://areweanticheatyet.com)에서 옵니다.

## 명령줄

앱의 주요 기능은 터미널에서도 쓸 수 있습니다. 파일을 바꾸는 명령은 `--apply`를 붙이기 전까지 시험 실행입니다.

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

`nisse help COMMAND`가 각 명령을 설명합니다 (영어).

<details>
<summary>자세히</summary>

- `BACKUP`은 기본 "simple" 형식의 Ludusavi 백업 폴더입니다. zip 백업과 차등 백업은 지원하지 않습니다.
- 바뀐 파일은 `*.before-ludusavi`로, 바뀐 프리픽스는 `<appid>.before-umu-<time>`로, 예전 `drive_c` 폴더는 `drive_c.no-casefold-<time>`로 보관됩니다.
- 무언가를 바꾼 모든 실행은 `~/.local/state/nisse/runs/`에 기록됩니다. `history`는 실행과 보관한 사본을 보여 주고, `undo`는 그 뒤로 바뀌지 않은 파일만 되돌립니다.
- `cloud-check`는 백업을 이 PC에서 마지막으로 동기화했을 때의 Steam 클라우드 파일 목록과 비교합니다. Valve는 이 목록을 문서화하지 않습니다.
- `migrate`는 창작마당 콘텐츠를 복사하지 않습니다.
- 종료 코드: 0 완료, 1 무언가 실패, 2 프리픽스는 만들었지만 Steam처럼 대소문자를 구분하지 않게 되지 않음, 130 중단됨.

</details>

## 언어

앱은 영어, 덴마크어, 핀란드어, 프랑스어, 독일어, 일본어, 한국어, 노르웨이어, 간체·번체 중국어, 스페인어, 스웨덴어로 제공됩니다 (영어 외에는 아직 기계 번역). 명령줄은 영어만 지원합니다. 이 README도 기계 번역입니다. 수정은 언제든 환영합니다.

## 라이선스

- Nisse의 소스 코드는 [GPL-3.0-or-later](../../LICENSE)입니다.
- 앱은 [Slint](https://slint.dev)를 GPL-3.0-only 옵션으로 사용하므로, 빌드한 `nisse-gui`는 GPL-3.0-only입니다.
- 배너 제목에는 [Fraunces](https://github.com/undercasetype/Fraunces) 글꼴(SIL Open Font License 1.1, `crates/nisse-gui/assets/fonts/OFL.txt`)을 씁니다.
- 호환성 데이터는 [ProtonDB](https://www.protondb.com)와 [AreWeAntiCheatYet](https://areweanticheatyet.com)(MIT)에서 가져옵니다.

테스트: [docs/TESTING.md](../TESTING.md).
