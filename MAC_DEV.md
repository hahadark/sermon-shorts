# 설교 쇼츠 편집기 Rust판 — 맥에서 이어서 개발하기

이 문서는 PC(Windows)에서 하던 Rust판 개발을 **맥에서 이어서** 하기 위한 인계 문서입니다.
이제 **Rust판만** 개발합니다(Electron판 `main` 가지는 손대지 않음). 사용자에게 하는 보고·질문은 모두 **한국어**로 합니다.

## 1. 지금 상태 (2026-11-18 기준)
- 저장소: `https://github.com/hahadark/sermon-shorts` 의 **`rust` 가지** (최신 커밋 `05730b7` 이후).
- 공개된 최신판: **Rust 0.5.0** (태그 `rust-v0.5.0` Latest = 세 파일, 자동 업데이트 파일은 `rust-v0.5.0+update`, 2026-11-30). 0.4.1(전체 ZIP)·0.4.3(바뀐 부분만: Windows core+assets 33.8MB) 업데이터로 실제 받기·바꿔 끼우기 확인. **맥은 바뀐 부분만 받기가 거의 안 줄어든다**: 릴리스마다 다시 서명해 ffmpeg·ffprobe·ss-stt-apple 크기는 같아도 해시가 달라져 tools 덩어리까지 받는다(Apple 칩 약 73MB ≈ 전체 ZIP). 고치려면 서명이 같은 결과를 내게 하거나 tools 를 서명된 채로 이전 판에서 가져오기. (아래는 11/18 당시 기록)
  - 바뀐 부분만 받는 업데이트(`src/delta.rs`, 릴리스마다 core·assets·tools 덩어리 ZIP + `…-files.json`)
  - AI 편집 대화 칸을 접으면 오른쪽에 다시 펼치는 띠, 입력 칸을 비워 두고 [보내기] → 처음에는 구간 3곳 추천 / 다듬기를 골라 두었으면 한번에 적용
- 사용자 보고: **"맥에서 엄청 이상해졌다"** → 맥에서 확인(11/18 저녁): 증상은 **미리보기 자막이 말과 안 맞고, 자막이 나오다 만다**(Windows 도 같음 = 엔진 문제, 맥 고유 아님).
  - 원인: 손으로 올린 유튜브 자막(브루 등으로 만든 줄 단위, 낱말 시각 없음)을 `chat_plan::words_from_json3` 가 0.05초 간격으로 줄 앞에 몰아 넣었다(자동 자막용 계산). 그래서 자막이 말보다 먼저 떴다 사라지고(말하는 동안 자막 표시 30%), 남긴 구간 끝 문장이 잘렸다.
  - 고침(커밋 「손으로 올린 유튜브 자막…」): 한 조각에 낱말이 여럿이면 그 자막 시간(다음 자막 시작까지)에 음절 수대로 나눠 놓고, 자막 작성자가 나눈 줄(줄바꿈·자막 끝)을 편집기 `br` 로. 자동 자막은 그대로, 예전 편집 위치 되찾기(`source_fetch::sub_words`)는 예전 방식(`words_from_json3_legacy`). 실제 261115 설교로 재 보니 말하는 동안 자막 표시 30% → 100%, 0.5초 넘는 자막 빈칸 18 → 0, 말 도중 끝나는 구간 3/6 → 1/6. 시험 `tests/json3_words.rs`.
  - 이미 만든 편집(예전 시각)은 그대로라, 새 판에서 AI 편집 대화로 영상을 다시 불러와 [이 구간으로 만들기]/[이 편집 다시 적용]을 하면 새 시각으로 다시 만들어진다.
  - 그 밖에 맥에서 본 것: 왼쪽 칸(미리보기·디자인 탭) 내용이 칸 오른쪽 테두리 밖으로 잘림(창 1440×900 급). 소리 장치·재생 프레임(30fps, 끊김 0)은 정상.

## 2. 맥 개발 환경 만들기
```bash
# Rust (한 번만)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source "$HOME/.cargo/env"
# 개발 실행에 쓸 ffmpeg·yt-dlp (앱 묶음에는 들어 있지만 cargo run 은 PATH 에서 찾는다)
brew install ffmpeg yt-dlp
# 소스
git clone -b rust https://github.com/hahadark/sermon-shorts.git sermon-shorts-rs
cd sermon-shorts-rs
cargo build --release
cargo run --release            # 개발 실행 (assets 는 저장소의 assets/ 를 쓴다)
```
- ffmpeg 찾는 순서(`media::find_tool`): 실행 파일 옆 `bin/` → 실행 파일 옆 → `../Resources/bin/`(앱 묶음) → `PATH`.
- `assets/google-client.json`(구글 OAuth 클라이언트)은 **저장소에 없음**(비밀). 없으면 유튜브 올리기 로그인만 안 되고 나머지는 된다. 릴리즈 빌드는 GitHub Actions 가 비밀(`GOOGLE_CLIENT_JSON`)로 넣는다. 맥에서 직접 필요하면 사용자에게 받는다(PC 백업: `F:\aside\sermon-shorts-secrets\google-client.json`). 절대 커밋·출력하지 말 것.

## 3. 맥에서 실제 앱처럼 시험하기
```bash
bash tools/mac_bundle.sh arm64 arm64      # Intel 맥이면: bash tools/mac_bundle.sh x64 intel
open dist/SermonShorts.app
bash tools/mac_smoke.sh dist/SermonShorts.app smoke   # 빈 사용자 자료로 화면 찍기 + 시험 영상 내보내기
```
- `mac_bundle.sh` 는 `dist/SermonShorts.app` 과 ZIP·DMG 를 만든다. ffmpeg·ffprobe 는 jellyfin-ffmpeg 8.1.3-2 portable GPL 빌드를 받아(SHA-256 확인) 넣는다. **`--enable-nonfree` 빌드는 나눠 줄 수 없으므로 쓰지 않는다**(0.6.0 까지 쓰던 ffmpeg-static 의 맥 빌드가 그랬다). 판을 바꾸면 `mac_bundle.sh` 의 판·SHA-256, `licenses/FFMPEG-SOURCE.txt`, `docs/THIRD_PARTY_NOTICES.md` 를 함께 고치고 `bash tools/mac_ffmpeg_check.sh dist/SermonShorts.app smoke/ffmpeg` 로 확인한다(맥 CI 도 돈다). 다음 릴리스 노트의 '포함' 줄에는 Mac ffmpeg 를 jellyfin-ffmpeg 8.1.3-2 로 적는다.
- 서명: 환경 변수 `MAC_SIGN_HASH`(+`MAC_SIGN_KEYCHAIN`)가 있으면 그 인증서로, 없으면 임시 서명(-). **릴리즈 빌드는 GitHub Actions 가 늘 같은 인증서("SermonShorts Code Signing")로 서명**해서 업데이트해도 맥이 같은 앱으로 알아본다(폴더·키체인 허락 유지). 로컬 임시 서명 빌드는 실행할 때마다 다른 앱으로 보일 수 있으니, 키체인·폴더 허락을 묻는 문제를 시험할 때는 이 점을 감안한다. 인증서(p12)는 PC `F:\aside\sermon-shorts-secrets\mac-sign\` 에 있다(필요하면 사용자에게 받는다).
- 사용자 자료(맥): `~/Library/Application Support/SermonShorts` (설정 `settings.json`, 자동 저장, 테마, 칸 크기 `layout.json`, 업데이트 `rust-update/`). 시험할 때는 실제 자료를 건드리지 않게 `SS_USER_DATA_DIR=$(mktemp -d)` 를 쓴다.

## 4. 자동 시험
- `cargo test --release` : 계산 시험. 아래 시험은 **공개 저장소에 없는 실제 설교 자막 자료**(`.gitignore` 의 tests/fixtures/*)가 필요해 맥 새 복제본에서는 실패한다 — 정상. 맥 CI 는 공개 자료로 되는 것만 돈다:
  `cargo test --release --test bgm_parity --test llm_parity --test settings_parity --test snap_parity --test ytmeta_parity --test mac_crypt_parity --test delta`
- 내보내기 비교 검사 `tests/export_compare.rs`: ffmpeg 로 만든 12초 시험 영상(설교 자료 불필요)을 실제로 내보내 길이·해상도·초당 프레임·소리 형식·SRT·자막마다 나온 시각과 자리·소리(컷·싱크)를 편집 계산과 기준 `tests/fixtures/export_baseline.json` 에 견준다. ffmpeg 가 없으면 건너뜀. 내보내기를 일부러 바꿨을 때만 `SS_UPDATE_BASELINE=1 cargo test --release --test export_compare` 로 기준을 다시 쓴다. (Electron 판과 그림 단위 비교는 PC 의 `tools/parity.ps1`, ffmpeg 인자 비교는 `tests/export_args_parity.rs`)
- 영상 맞춤 '맞추기(contain)' 내보내기 자리 검사 `tests/contain_fit.rs`(맥 CI: export_compare 에 묶여 돈다), 지운 말이 옛 컷 값으로 새지 않는지 `tests/deleted_pad.rs`(맥·Windows CI: snap_parity 에 묶여 돈다). 미리보기와 내보내기를 실제 앱에서 견주기: `--test wysiwyg`(`SS_TEST_SEEK` 원본 초, `SS_SHOT2`·`SS_SHOT3` 화면, 보고 JSON 에 무대 자리·출력 시각, 옆에 mp4). 프로젝트 일부만 내보내기: `cargo run --release --example export_clip`.
- 화면 시험: 앱을 `--test <이름> --report <경로>` 로 띄우면 `src/ui_tests.rs` 의 단계대로 실제 입력을 넣고 결과 JSON 을 쓴다. Windows 묶음 실행기 `tools/ui_tests.ps1` 은 PC 경로(F:\…)를 써서 맥에서는 그대로 못 돈다. 맥에서는 `tools/mac_smoke.sh` 처럼 프로젝트를 만들어 개별로 돌린다.
  예: `SS_USER_DATA_DIR=$(mktemp -d) SS_TEST_YTFAKE=1 dist/SermonShorts.app/Contents/MacOS/SermonShorts --project p.sshorts --test editflow --report r.json`
  (`SS_TEST_YTFAKE=1` 은 실제 유튜브 업로드를 막는다 — **시험에서 반드시**.)
- 시험용 환경 변수: `SS_USER_DATA_DIR`, `SS_RUNTIME_DIR`, `SS_TEST_YES`(예/아니요를 늘 예), `SS_TEST_LLM_ANSWERS`(가짜 AI 답 JSON), `SS_TEST_SAVE_DIR`(저장 창 대신 이 폴더), `SS_NO_UPDATE`, `SS_UPDATE_FEED`·`SS_UPDATE_DEST`·`SS_UPDATE_FORCE`(업데이트 시험), `SS_SHOT2`/`SS_SHOT3`(시험 중 화면 찍기), `SS_BROWSER`(교인 자료 그리기용 Chrome/Edge 경로).
- 푸시하면 GitHub Actions **"Rust Mac"**(`.github/workflows/rust-mac.yml`)이 Apple 칩·Intel 맥에서 빌드·계산 시험·앱 묶음·서명·실행 시험·덩어리 만들기를 하고 결과물을 올린다.

## 5. 맥에서 알아 둘 것 (지금까지 고친 것·남은 것)
- **한글 입력(IME)**: 맥 한글 입력기는 글자를 끝내는 첫 Enter 를 앱에 넘기지 않는다. 그래서 고치는 칸은 Enter 없이 다른 곳을 눌러도 적용되게 했다(`ui_captions.rs`, 시험 `wordblur`). egui-winit 은 맥에서 조합 중 다른 곳을 누르면 아무 사건도 안 보낸다 — 조합 중 글자는 칸 안에 들어 있으므로 떠날 때 적용하면 된다.
- **단축키**: Ctrl 은 맥에서 ⌘(egui `Modifiers::COMMAND`).
- **키체인**: 비밀 값 암호 키는 `/usr/bin/security` 로 키체인 항목 `SermonShorts Safe Storage` 에서 읽는다(`src/secret.rs` 의 `mac_key`, Electron safeStorage 와 같은 방식). 사용자가 "허용"만 누르면 매번 묻고 "항상 허용"을 누르면 다시 안 묻는다.
- **업데이트**: 앱이 `.app` 을 바꿔 끼운다(`updater.rs` 의 `mac_swap_script`, 격리 표시 제거·서명 확인). DMG 안이나 격리 위치(AppTranslocation)에서 실행 중이면 바꾸지 못하고 내려받기 안내만 한다. 0.4.1 다음 판부터 바뀐 부분만 받는다.
- **예/아니요 창**: `style::confirm` (한국어 단추).
- **고른 곳에 저장** (`src/savefile.rs`): 프로젝트·SRT·교인 자료·테마는 같은 폴더 임시 파일 → 바꿔 끼우기, 내보낸 영상은 ffmpeg 가 임시 폴더에 만든 뒤 앱이 옮긴다(다른 디스크면 복사). 영상 만들기 전에 그 자리에 쓸 수 있는지 먼저 본다. 맥은 개인정보 보호(데스크탑·문서·다운로드·외장 디스크 접근)가 막으면 EPERM(os error 1) → '시스템 설정 → 개인정보 보호 및 보안 → 파일 및 폴더' 안내. 실제 맥에서 막힌 경우는 아직 확인 못 함.
- **맥 내장 받아쓰기(자막 엔진)**: macOS 26 이상은 위스퍼 없이 애플 SpeechAnalyzer 로 자막을 만든다(`tools/mac_stt/main.swift` → 앱 묶음 `Resources/bin/ss-stt-apple`, `stt.rs` 의 `use_apple`). transcribe.py 와 같은 인자·결과 JSON. 실측(2026-11-18, M 맥): 20분 설교 7.6초, 말소리의 99% 가 낱말 시각 안, 낱말 사이 틈의 89% 가 실제 무음. '음·어' 같은 군말은 거의 받아 적지 않는다(군말 빼기가 찾을 것이 적다). 맥 받아쓰기가 실패하면 설치된 위스퍼로. `SS_STT_ENGINE=whisper|apple` 로 고정 가능. 도우미는 macOS 26 SDK 로만 만들어진다(맥 CI 에서 Xcode 26 고름, 없으면 빼고 묶음).
- **맥 묶음 크기**: yt-dlp 는 묶지 않는다(첫 유튜브 사용 때 앱이 runtime/bin 에 받음, 시스템 점검에서는 '아직 안 받음'=꼭 필요 아님). 실행 파일은 strip -x. Apple 칩 기준 앱 192→151MB, DMG 117→78MB. 받은 yt-dlp 에 실행 권한을 주도록 고침(예전에는 맥에서 업데이트·403 재시도로 받은 yt-dlp 가 Permission denied).
- **부드러운 미리보기**: 맥은 `h264_videotoolbox` 로 미리보기용 영상을 만든다(`src/proxy.rs`). 실제 맥에서 속도·품질 확인 안 됨.
- **교인 자료 그리기**: PC 에 있는 Chrome/Edge 를 헤드리스로 빌려 쓴다(`src/matrender.rs`). 맥에는 Chrome 이 있어야 PDF·PNG 가 된다. 음성으로 듣기는 맥 `say` + 한국어 음성(Yuna).
- **화면 크기**: 레티나(배율 2)에서 칸 너비·글자 크기, 창 최소 크기 1280×760, 칸 크기 손잡이(`ui_panes.rs`)를 확인할 것.
- **정밀 인식 (AI 편집 대화)**: 유튜브 자막으로 구간을 고른 뒤, 받아 온 영상 부분만 맥 받아쓰기(없으면 위스퍼)로 다시 알아듣고 `src/retime.rs` 가 유튜브 자막 편집(남김·지움·컷)을 인식 단어로 옮긴다. 맥 받아쓰기 결과로는 아직 실제 맥에서 확인 못 함 — 대화에서 구간을 반영한 뒤 끝 글에 '단어 시각은 맥 받아쓰기로 다시 맞췄습니다 (…% 일치)' 가 나오는지 볼 것.

- 아직 실제 맥에서 확인 못 한 것: 업데이트 뒤 허락 유지, 키체인 공유, 부드러운 미리보기, 교인 자료 PDF, 음성 싱크 내보내기.

## 6. 코드 지도
- `src/main.rs` 앱 상태·창 배치, `ui_frame.rs` 위쪽 막대·메뉴, `ui_side.rs` 왼쪽(미리보기·디자인 탭), `ui_captions.rs` 자막 칸, `ui_trim.rs`·`ui_trim_words.rs` 세부 조정, `ui_chat.rs` AI 편집 대화, `ui_export.rs` 내보내기·완성 영상 창, `ui_materials.rs` 교인 자료, `ui_settings.rs` 설정, `ui_theme_editor.rs` 테마 편집기, `ui_update.rs` 업데이트 알림, `ui_panes.rs` 칸 크기, `ui_proxy.rs` 부드러운 미리보기, `ui_tests.rs` 화면 시험 단계.
- 라이브러리(`src/lib.rs`): `player.rs` 재생, `export.rs` 내보내기(ffmpeg), `edl.rs` 구간 계산, `template.rs` 화면 그리기, `youtube.rs` 유튜브·yt-dlp, `stt.rs` 음성 인식, `llm.rs`·`chat.rs` AI, `updater.rs`·`delta.rs` 업데이트, `secret.rs` 비밀 값, `sync.rs` 음성 싱크, `word_trim.rs` 단어별 조정.
- 프로젝트 파일(.sshorts)은 Electron판과 같은 JSON (`project.rs` 가 모르는 항목은 그대로 보존).

## 7. 일하는 규칙
- 커밋: `git -c user.name=hahadark -c user.email="$(git log -1 --format=%ae)" commit …`, 끝난 단위마다 커밋하고 `rust` 가지에 푸시. 푸시 전에 `git pull --rebase origin rust`(PC 에서도 올릴 수 있음).
- **릴리즈는 사용자가 "릴리즈"라고 할 때만.** 순서(2026-11-19부터, PC 없이 됨): `Cargo.toml`·`Cargo.lock` 버전 올림 + `docs/release-notes/X.Y.Z.md` 작성 → 커밋·푸시 → `git tag rust-vX.Y.Z && git push origin rust-vX.Y.Z`. 그러면 `.github/workflows/rust-release.yml` 이 맥(Apple 칩)·Windows 를 빌드·시험하고 올린다(약 15~25분). **보이는 릴리스 `rust-vX.Y.Z`(Latest)에는 세 파일만**(`SermonShorts-X.Y.Z-Windows-Setup.exe`·`-Windows-Portable.zip`·`-Mac-AppleSilicon.dmg`, 사관님 결정 2026-11-30: 이용자가 뭘 받을지 헷갈리지 않게). 자동 업데이트가 찾는 파일(묶음 ZIP·`SHA256SUMS-rust.txt`·`…-files.json`·core/assets/tools 덩어리)은 **`rust-vX.Y.Z+update`** 릴리스(정식, Latest 아님)에 올리고 예전 +update 릴리스는 지운다 — 0.4.x 업데이터는 태그를 버전으로 읽으며 '+' 뒤는 버리고, 프리릴리스는 건너뛰고, 묶음 ZIP 과 해시 목록이 같은 릴리스에 있어야 고르기 때문. Intel 맥 판·Electron 안내 파일(`latest.yml` 등)은 0.5.0 부터 만들지/올리지 않는다(0.5.0 의 +update 에만 Intel 묶음이 있음). Apple 칩 맥 서버를 못 받아 그 빌드가 취소되면 Intel 서버 교차 빌드(`mac-arm64-cross`)를 대신 올리니, 그때는 Apple 칩 맥에서 `tools/mac_smoke.sh` 로 따로 확인한다. 리허설은 `rust-vX.Y.Z-dry1` 태그(숨은 초안으로만 올림, 확인 뒤 초안·태그 삭제). 맥에서는 git 에 키체인 토큰(hahadark, 이 저장소만, 2027-11-18 만료)이 있어 바로 푸시된다. Windows 묶음은 GitHub Windows 서버(`rust-win.yml`)가 이전 릴리스 압축본의 ffmpeg·yt-dlp 로 만든다(PC 의 `tools/win_package.ps1` 과 같은 순서).
- 비밀(구글 클라이언트, 서명 인증서, 로그인 정보)은 출력·커밋 금지. 과금 API·결제 설정은 건드리지 않는다.
- 공개 저장소에 실제 설교 영상·교회 로고·구세군체·구입한 배경음악·실제 설교 자막 시험 자료를 넣지 않는다.
- 사용자에게 수동 시험을 부탁하기보다 자동 시험·화면 찍기로 확인하고 결과와 남은 문제를 보고한다.
