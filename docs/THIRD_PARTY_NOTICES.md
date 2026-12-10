# 함께 배포하는 제3자 구성 요소 (SermonShorts Rust판)

기준: Rust판 0.6.0 소스와 Windows·macOS(Apple 칩) 묶음 구성. 앱 코드 자체의 조건은 저장소의 [LICENSE](../LICENSE)를 따릅니다. 아래 구성 요소는 각자의 라이선스를 따르며, 이 문서는 앱 코드에 오픈소스 라이선스를 부여하지 않습니다.

## 1. 설치 파일에 든 실행 프로그램

| 구성 요소 | 들어 있는 곳 | 라이선스 | 출처 |
|---|---|---|---|
| FFmpeg·ffprobe 9.0.2 (gyan.dev full build) | Windows `bin/` | GPL v3 이상 | https://www.gyan.dev/ffmpeg/builds/ |
| FFmpeg·ffprobe 8.1.3 (jellyfin-ffmpeg 8.1.3-2 portable GPL 빌드) | macOS 앱 `Contents/Resources/bin/` | GPL v3 이상 | https://github.com/jellyfin/jellyfin-ffmpeg |
| yt-dlp 2026.10.26 (단독 실행 파일) | Windows `assets/bin/` | Unlicense. 실행 파일에 함께 묶인 의존성은 각자의 라이선스 | https://github.com/yt-dlp/yt-dlp |
| NSIS 설치·제거 프로그램 | Windows 설치판 | zlib/libpng (LZMA 압축 모듈은 CPL 1.0 + 예외) | https://nsis.sourceforge.io/License |

- FFmpeg: GPL 전문은 [FFMPEG-GPLv3.txt](FFMPEG-GPLv3.txt), 빌드 구성과 소스를 받는 곳은 [FFMPEG-SOURCE.txt](../licenses/FFMPEG-SOURCE.txt)(설치본에서는 같은 폴더). 포함한 실행 파일은 이 앱에서 수정하지 않았습니다(macOS 판은 앱 묶음에 넣으며 코드 서명만 다시 합니다). macOS 판은 Jellyfin 프로젝트가 FFmpeg 에 자체 패치를 더해 빌드한 것이며, 패치와 빌드 스크립트는 그 소스 태그에 있습니다. 빌드 구성은 `ffmpeg -version`, 라이선스 안내는 `ffmpeg -L`로 확인합니다. 원본 소스: https://ffmpeg.org/download.html · https://git.ffmpeg.org/ffmpeg.git . 빌드 제공자의 빌드·소스 안내는 위 출처에 있습니다. 이 바이너리를 다시 배포하려면 제공자에게서 대응 소스와 빌드 자료를 확보해 안내를 유지해야 합니다.
- yt-dlp: [YTDLP-LICENSE.txt](YTDLP-LICENSE.txt), 출처 [YTDLP-SOURCE.txt](../licenses/YTDLP-SOURCE.txt). 의존성 라이선스는 원 프로젝트의 `THIRD_PARTY_LICENSES`를 확인하세요. 앱은 새 판을 공식 릴리스에서 받아 쓸 수 있습니다.
- macOS 묶음에는 yt-dlp가 없습니다(아래 4번). `ss-stt-apple`(맥 내장 받아쓰기 도우미)은 이 저장소의 코드이며 macOS의 음성 인식 기능을 부릅니다.
- **JavaScript 런타임(Node.js·Deno)은 포함하지 않습니다.** 유튜브 가져오기에 필요하면 사용자가 직접 설치합니다.

## 2. 설치 파일에 든 글꼴·아이콘·데이터

- **쇼츠·화면 글꼴** (`assets/fonts/`, SIL Open Font License 1.1): Noto Sans KR, Pretendard(화면 글꼴, Copyright (c) 2021 Kil Hyung-jin. 실행 파일에도 들어 있음), 나눔고딕, 나눔손글씨 펜, 연성, 도현, 검은고딕(Black Han Sans). 저작권 표시와 전문은 같은 폴더의 `OFL-*.txt`.
- **egui 기본 글꼴** (실행 파일에 포함, `epaint_default_fonts`): Ubuntu Light — Ubuntu Font Licence 1.0 · Noto Emoji — SIL OFL 1.1 · Hack — MIT 및 Bitstream Vera License · emoji-icon-font(와 그 일부인 egui-icons) — MIT, Copyright (c) 2014 John Slegers.
- **Lucide 아이콘** (`assets/icons/`): ISC, Copyright (c) Lucide Icons and Contributors. 전문: [LICENSE-lucide.txt](../assets/icons/LICENSE-lucide.txt). https://lucide.dev
- **PDF.js 6.5.438** (`assets/pdfjs/`): Apache License 2.0, Copyright Mozilla Foundation and contributors. 전문: [LICENSE](../assets/pdfjs/LICENSE). 설교 원고 PDF의 글자를 기기 안에서 읽는 데 씁니다. https://github.com/mozilla/pdf.js
- **PDF.js 부속 CMap** (`assets/pdfjs/cmaps/`): Adobe BSD-style, Copyright 1990-2009 Adobe Systems Incorporated. 전문: [cmaps/LICENSE](../assets/pdfjs/cmaps/LICENSE).
- 교회 전용 글꼴·로고·그림은 포함하지 않습니다. 사용자가 사용 권한을 가진 것을 직접 추가합니다.

## 3. 배경음악 (앱에 포함하지 않음)

추천 목록(`assets/bgm/catalog.json`)에는 곡 이름·출처·라이선스·원래 주소만 있고, `peaks.json`에는 파형을 그리기 위한 크기 값만 있습니다. 음악은 사용자가 듣거나 고를 때 원래 사이트에서 받습니다.

- Kevin MacLeod (incompetech.com): Creative Commons Attribution 4.0. 영상 설명에 곡별 출처 문구를 적어야 합니다.
- United States Air Force Band · U.S. Marine Band 녹음 (Wikimedia Commons): 퍼블릭 도메인.
- "Clair de lune" (Debussy), 연주 Laurens Goedhart (Wikimedia Commons): Creative Commons Attribution 3.0.

## 4. 설치 파일에는 없고 필요할 때 내려받는 것

각 원 배포처에서 사용자 컴퓨터의 앱 데이터 폴더(또는 Python은 사용자 계정)에 설치하며, 그 배포처의 라이선스를 따릅니다.

| 구성 요소 | 언제 | 라이선스 |
|---|---|---|
| yt-dlp | macOS에서 처음 유튜브를 쓸 때, 업데이트할 때 | Unlicense (묶인 의존성은 각자) |
| FFmpeg (gyan.dev essentials) | Windows에서 ffmpeg가 없어 [설치]를 누를 때 | GPL |
| Python 3.12 (Windows: python.org, macOS: [python-build-standalone](https://github.com/astral-sh/python-build-standalone)) | 음성 인식 엔진 설치 때, Python이 없으면 | PSF License 등 |
| PyTorch·torchaudio | 음성 인식 엔진 설치 때 | BSD 계열 (NVIDIA용 판에 함께 오는 CUDA 구성 요소는 NVIDIA 조건) |
| faster-whisper (CTranslate2 포함) | 〃 | MIT |
| transformers, huggingface-hub | 〃 | Apache-2.0 |
| soundfile, NumPy | 〃 | BSD-3-Clause (soundfile 이 쓰는 libsndfile 은 LGPL) |
| Whisper 모델 [large-v3](https://huggingface.co/Systran/faster-whisper-large-v3)·[medium](https://huggingface.co/Systran/faster-whisper-medium) | 모델 받기, 첫 자막 생성 때 | MIT |
| 정렬 모델 [kresnik/wav2vec2-large-xlsr-korean](https://huggingface.co/kresnik/wav2vec2-large-xlsr-korean) | 자막 생성 때 | Apache-2.0 |
| Claude Code | AI 연결에서 설치를 누를 때 | Anthropic의 약관 |
| [DeepFilterNet](https://github.com/Rikorose/DeepFilterNet) deep-filter 0.5.6 (모델 포함, 약 27 MB) | [목소리] 탭에서 [AI 잡음 제거 받기]를 누를 때 | MIT 또는 Apache-2.0 (licenses 폴더의 DEEPFILTERNET.txt) |

위 Python 패키지들이 함께 설치하는 하위 의존성은 각 패키지의 라이선스를 따릅니다. 운영체제의 기능(Microsoft Edge, Windows 음성, macOS 받아쓰기·`say`)과 Chrome은 앱이 배포하지 않고 컴퓨터에 있는 것을 씁니다.

## 5. Rust 라이브러리 (실행 파일에 정적 링크)

Windows(x86_64)·macOS(arm64) 배포 빌드의 실행 의존성 300개(빌드·시험 전용과 절차 매크로 제외)와 Rust 표준 라이브러리(MIT OR Apache-2.0)입니다. `OR`는 그중 하나를 고를 수 있고 `AND`는 모두 적용됩니다. 선택할 수 있으면 MIT 또는 Apache-2.0(그 밖에는 GPL이 아닌 쪽)을 따릅니다. 각 라이브러리의 저작권 표시와 라이선스 전문은 설치본의 `licenses/RUST-LIBRARIES.html`(cargo-about로 만듦, 저장소의 [licenses/RUST-LIBRARIES.html](../licenses/RUST-LIBRARIES.html))과 [crates.io](https://crates.io)의 해당 버전 소스에 있습니다.

| 라이선스 표기 | 개수 |
|---|---|
| Apache-2.0 OR MIT | 195 |
| MIT | 31 |
| Apache-2.0 OR MIT OR Zlib | 19 |
| Unicode-3.0 | 15 |
| Apache-2.0 | 11 |
| BSD-3-Clause | 5 |
| ISC | 3 |
| MIT OR Unlicense | 3 |
| (MIT OR Apache-2.0) AND Unicode-3.0 | 2 |
| Apache-2.0 OR BSD-2-Clause OR MIT | 2 |
| Apache-2.0 OR BSD-3-Clause | 2 |
| BSL-1.0 | 2 |
| CDLA-Permissive-2.0 | 2 |
| (MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0 | 1 |
| 0BSD OR Apache-2.0 OR MIT | 1 |
| Apache-2.0 AND ISC | 1 |
| Apache-2.0 AND MIT | 1 |
| Apache-2.0 OR GPL-2.0-only | 1 |
| Apache-2.0 OR ISC OR MIT | 1 |
| BSD-2-Clause | 1 |
| Zlib | 1 |

<details>
<summary>라이브러리 전체 목록 (300개)</summary>

| 이름 | 버전 | 라이선스 | 한쪽에만 |
|---|---|---|---|
| ab_glyph | 0.2.32 | Apache-2.0 |  |
| ab_glyph_rasterizer | 0.1.10 | Apache-2.0 |  |
| accesskit | 0.25.2 | Apache-2.0 OR MIT |  |
| accesskit_consumer | 0.39.2 | Apache-2.0 OR MIT |  |
| accesskit_macos | 0.27.2 | Apache-2.0 OR MIT | macOS |
| accesskit_windows | 0.35.2 | Apache-2.0 OR MIT | Windows |
| accesskit_winit | 0.34.2 | Apache-2.0 |  |
| adler2 | 2.0.1 | 0BSD OR Apache-2.0 OR MIT |  |
| aead | 0.6.1 | Apache-2.0 OR MIT |  |
| aes | 0.8.4 | Apache-2.0 OR MIT |  |
| aes | 0.9.4 | Apache-2.0 OR MIT |  |
| aes-gcm | 0.11.1 | Apache-2.0 OR MIT |  |
| ahash | 0.8.12 | Apache-2.0 OR MIT |  |
| aho-corasick | 1.1.5 | MIT OR Unlicense |  |
| allocator-api2 | 0.2.21 | Apache-2.0 OR MIT | Windows |
| anyhow | 1.0.104 | Apache-2.0 OR MIT |  |
| arboard | 3.7.0 | Apache-2.0 OR MIT |  |
| arrayref | 0.3.9 | BSD-2-Clause |  |
| arrayvec | 0.7.8 | Apache-2.0 OR MIT |  |
| ash | 0.38.0+1.3.281 | Apache-2.0 OR MIT | Windows |
| base64 | 0.22.1 | Apache-2.0 OR MIT |  |
| base64 | 0.23.1 | Apache-2.0 OR MIT |  |
| bit-set | 0.10.0 | Apache-2.0 OR MIT |  |
| bit-vec | 0.9.1 | Apache-2.0 OR MIT |  |
| bitflags | 1.3.2 | Apache-2.0 OR MIT |  |
| bitflags | 2.13.2 | Apache-2.0 OR MIT |  |
| block-buffer | 0.10.4 | Apache-2.0 OR MIT |  |
| block-buffer | 0.12.1 | Apache-2.0 OR MIT |  |
| block-padding | 0.3.3 | Apache-2.0 OR MIT |  |
| block2 | 0.5.1 | MIT | macOS |
| block2 | 0.6.2 | MIT | macOS |
| bumpalo | 3.20.3 | Apache-2.0 OR MIT |  |
| bytemuck | 1.25.2 | Apache-2.0 OR MIT OR Zlib |  |
| byteorder-lite | 0.1.0 | MIT OR Unlicense |  |
| cbc | 0.1.2 | Apache-2.0 OR MIT |  |
| cfg-if | 1.0.5 | Apache-2.0 OR MIT |  |
| cipher | 0.4.4 | Apache-2.0 OR MIT |  |
| cipher | 0.5.2 | Apache-2.0 OR MIT |  |
| clipboard-win | 5.4.3 | BSL-1.0 | Windows |
| cmov | 0.5.4 | Apache-2.0 OR MIT |  |
| codespan-reporting | 0.13.1 | Apache-2.0 |  |
| color | 0.3.3 | Apache-2.0 OR MIT |  |
| const-oid | 0.10.3 | Apache-2.0 OR MIT |  |
| core-foundation | 0.9.4 | Apache-2.0 OR MIT | macOS |
| core-foundation-sys | 0.8.7 | Apache-2.0 OR MIT | macOS |
| core-graphics | 0.23.2 | Apache-2.0 OR MIT | macOS |
| core-graphics-types | 0.1.3 | Apache-2.0 OR MIT | macOS |
| core_maths | 0.1.1 | MIT |  |
| coreaudio-rs | 0.14.2 | Apache-2.0 OR MIT | macOS |
| cpal | 0.18.2 | Apache-2.0 |  |
| cpubits | 0.1.1 | Apache-2.0 OR MIT |  |
| cpufeatures | 0.2.17 | Apache-2.0 OR MIT |  |
| cpufeatures | 0.3.1 | Apache-2.0 OR MIT |  |
| crc32fast | 1.5.5 | Apache-2.0 OR MIT |  |
| crossbeam-utils | 0.8.23 | Apache-2.0 OR MIT |  |
| crypto-common | 0.1.7 | Apache-2.0 OR MIT |  |
| crypto-common | 0.2.2 | Apache-2.0 OR MIT |  |
| ctr | 0.10.1 | Apache-2.0 OR MIT |  |
| ctutils | 0.4.8 | Apache-2.0 OR MIT |  |
| cursor-icon | 1.2.0 | Apache-2.0 OR MIT OR Zlib |  |
| dasp_sample | 0.11.0 | Apache-2.0 OR MIT |  |
| data-url | 0.3.2 | Apache-2.0 OR MIT |  |
| digest | 0.10.7 | Apache-2.0 OR MIT |  |
| digest | 0.11.3 | Apache-2.0 OR MIT |  |
| dispatch | 0.2.0 | MIT | macOS |
| dispatch2 | 0.3.1 | Apache-2.0 OR MIT OR Zlib | macOS |
| dpi | 0.1.2 | Apache-2.0 AND MIT |  |
| ecolor | 0.37.0 | Apache-2.0 OR MIT |  |
| eframe | 0.37.0 | Apache-2.0 OR MIT |  |
| egui | 0.37.0 | Apache-2.0 OR MIT |  |
| egui-wgpu | 0.37.0 | Apache-2.0 OR MIT |  |
| egui-winit | 0.37.0 | Apache-2.0 OR MIT |  |
| egui_extras | 0.37.0 | Apache-2.0 OR MIT |  |
| egui_system_font_provider | 0.37.0 | Apache-2.0 OR MIT |  |
| either | 1.19.0 | Apache-2.0 OR MIT |  |
| emath | 0.37.0 | Apache-2.0 OR MIT |  |
| enum-map | 3.1.0 | Apache-2.0 OR MIT |  |
| epaint | 0.37.0 | Apache-2.0 OR MIT |  |
| epaint_default_fonts | 0.37.0 | (MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0 |  |
| equivalent | 1.0.3 | Apache-2.0 OR MIT |  |
| error-code | 3.4.0 | BSL-1.0 | Windows |
| euclid | 0.22.14 | Apache-2.0 OR MIT |  |
| fax | 0.2.7 | MIT | macOS |
| fdeflate | 0.3.7 | Apache-2.0 OR MIT |  |
| fearless_simd | 0.4.1 | Apache-2.0 OR MIT |  |
| flate2 | 1.1.11 | Apache-2.0 OR MIT |  |
| float-cmp | 0.9.0 | MIT |  |
| foldhash | 0.2.0 | Zlib |  |
| font-types | 0.12.7 | Apache-2.0 OR MIT |  |
| fontique | 0.11.1 | Apache-2.0 OR MIT |  |
| foreign-types | 0.5.0 | Apache-2.0 OR MIT | macOS |
| foreign-types-shared | 0.3.1 | Apache-2.0 OR MIT | macOS |
| form_urlencoded | 1.2.2 | Apache-2.0 OR MIT |  |
| generic-array | 0.14.7 | MIT |  |
| getrandom | 0.2.17 | Apache-2.0 OR MIT |  |
| getrandom | 0.4.3 | Apache-2.0 OR MIT |  |
| ghash | 0.6.0 | Apache-2.0 OR MIT |  |
| glifo | 0.3.0 | Apache-2.0 OR MIT |  |
| glow | 0.17.0 | Apache-2.0 OR MIT OR Zlib | Windows |
| glutin_wgl_sys | 0.6.1 | Apache-2.0 | Windows |
| gpu-allocator | 0.28.0 | Apache-2.0 OR MIT | Windows |
| guillotiere | 0.7.0 | Apache-2.0 OR MIT |  |
| half | 2.7.1 | Apache-2.0 OR MIT |  |
| harfrust | 0.12.0 | MIT |  |
| hashbrown | 0.16.1 | Apache-2.0 OR MIT | Windows |
| hashbrown | 0.17.1 | Apache-2.0 OR MIT |  |
| hmac | 0.12.1 | Apache-2.0 OR MIT |  |
| hybrid-array | 0.4.15 | Apache-2.0 OR MIT |  |
| icu_collections | 2.4.0 | Unicode-3.0 |  |
| icu_locale_core | 2.4.0 | Unicode-3.0 |  |
| icu_normalizer | 2.4.0 | Unicode-3.0 |  |
| icu_normalizer_data | 2.4.0 | Unicode-3.0 |  |
| icu_properties | 2.4.0 | Unicode-3.0 |  |
| icu_properties_data | 2.4.0 | Unicode-3.0 |  |
| icu_provider | 2.4.0 | Unicode-3.0 |  |
| idna | 1.1.0 | Apache-2.0 OR MIT |  |
| idna_adapter | 1.2.2 | Apache-2.0 OR MIT |  |
| image | 0.25.10 | Apache-2.0 OR MIT |  |
| imagesize | 0.13.0 | MIT |  |
| indexmap | 2.14.2 | Apache-2.0 OR MIT |  |
| inout | 0.1.4 | Apache-2.0 OR MIT |  |
| inout | 0.2.6 | Apache-2.0 OR MIT |  |
| itertools | 0.15.0 | Apache-2.0 OR MIT |  |
| itoa | 1.0.19 | Apache-2.0 OR MIT |  |
| khronos-egl | 6.0.0 | Apache-2.0 OR MIT | Windows |
| kurbo | 0.11.3 | Apache-2.0 OR MIT |  |
| kurbo | 0.13.1 | Apache-2.0 OR MIT |  |
| libc | 0.2.191 | Apache-2.0 OR MIT |  |
| libloading | 0.8.9 | ISC |  |
| libm | 0.2.16 | MIT |  |
| linebender_resource_handle | 0.1.1 | Apache-2.0 OR MIT |  |
| litemap | 0.8.3 | Unicode-3.0 |  |
| lock_api | 0.4.14 | Apache-2.0 OR MIT |  |
| log | 0.4.35 | Apache-2.0 OR MIT |  |
| mach2 | 0.6.0 | Apache-2.0 OR BSD-2-Clause OR MIT | macOS |
| md-5 | 0.11.0 | Apache-2.0 OR MIT |  |
| memchr | 2.8.3 | MIT OR Unlicense |  |
| memmap2 | 0.9.12 | Apache-2.0 OR MIT |  |
| mime | 0.3.18 | Apache-2.0 OR MIT |  |
| mime_guess2 | 2.3.1 | MIT |  |
| miniz_oxide | 0.8.9 | Apache-2.0 OR MIT OR Zlib |  |
| miniz_oxide | 0.9.1 | Apache-2.0 OR MIT OR Zlib |  |
| moxcms | 0.8.1 | Apache-2.0 OR BSD-3-Clause |  |
| naga | 30.0.1 | Apache-2.0 OR MIT |  |
| naga-types | 30.0.1 | Apache-2.0 OR MIT |  |
| nohash-hasher | 0.2.0 | Apache-2.0 OR MIT |  |
| num-bigint | 0.4.8 | Apache-2.0 OR MIT |  |
| num-integer | 0.1.47 | Apache-2.0 OR MIT |  |
| num-traits | 0.2.19 | Apache-2.0 OR MIT |  |
| objc-sys | 0.3.5 | MIT | macOS |
| objc2 | 0.5.3 | MIT | macOS |
| objc2 | 0.6.5 | MIT | macOS |
| objc2-app-kit | 0.2.2 | MIT | macOS |
| objc2-app-kit | 0.3.2 | Apache-2.0 OR MIT OR Zlib | macOS |
| objc2-audio-toolbox | 0.3.2 | Apache-2.0 OR MIT OR Zlib | macOS |
| objc2-core-audio | 0.3.2 | Apache-2.0 OR MIT OR Zlib | macOS |
| objc2-core-audio-types | 0.3.2 | Apache-2.0 OR MIT OR Zlib | macOS |
| objc2-core-foundation | 0.3.2 | Apache-2.0 OR MIT OR Zlib | macOS |
| objc2-core-graphics | 0.3.2 | Apache-2.0 OR MIT OR Zlib | macOS |
| objc2-core-text | 0.3.2 | Apache-2.0 OR MIT OR Zlib | macOS |
| objc2-encode | 4.1.0 | MIT | macOS |
| objc2-foundation | 0.2.2 | MIT | macOS |
| objc2-foundation | 0.3.2 | MIT | macOS |
| objc2-metal | 0.3.2 | Apache-2.0 OR MIT OR Zlib | macOS |
| objc2-quartz-core | 0.3.2 | Apache-2.0 OR MIT OR Zlib | macOS |
| objc2-uniform-type-identifiers | 0.3.2 | Apache-2.0 OR MIT OR Zlib | macOS |
| once_cell | 1.21.4 | Apache-2.0 OR MIT |  |
| ordered-float | 5.5.1 | MIT | Windows |
| owned_ttf_parser | 0.25.1 | Apache-2.0 |  |
| parking_lot | 0.12.5 | Apache-2.0 OR MIT |  |
| parking_lot_core | 0.9.12 | Apache-2.0 OR MIT |  |
| parlance | 0.1.1 | Apache-2.0 OR MIT |  |
| pbkdf2 | 0.12.2 | Apache-2.0 OR MIT |  |
| peniko | 0.6.1 | Apache-2.0 OR MIT |  |
| percent-encoding | 2.3.2 | Apache-2.0 OR MIT |  |
| pico-args | 0.5.0 | MIT |  |
| pin-project-lite | 0.2.17 | Apache-2.0 OR MIT |  |
| png | 0.17.16 | Apache-2.0 OR MIT |  |
| png | 0.18.1 | Apache-2.0 OR MIT |  |
| poll-promise | 0.3.0 | Apache-2.0 OR MIT |  |
| pollster | 1.0.1 | Apache-2.0 OR MIT |  |
| polycool | 0.4.0 | Apache-2.0 OR MIT |  |
| polyval | 0.7.3 | Apache-2.0 OR MIT |  |
| potential_utf | 0.1.6 | Unicode-3.0 |  |
| presser | 0.3.1 | Apache-2.0 OR MIT | Windows |
| profiling | 1.0.18 | Apache-2.0 OR MIT |  |
| pxfm | 0.1.30 | Apache-2.0 OR BSD-3-Clause |  |
| quick-error | 2.0.1 | Apache-2.0 OR MIT | macOS |
| rand_core | 0.10.1 | Apache-2.0 OR MIT |  |
| range-alloc | 0.1.5 | Apache-2.0 OR MIT | Windows |
| raw-window-handle | 0.6.2 | Apache-2.0 OR MIT OR Zlib |  |
| raw-window-metal | 1.1.0 | Apache-2.0 OR MIT | macOS |
| read-fonts | 0.41.0 | Apache-2.0 OR MIT |  |
| regex | 1.13.1 | Apache-2.0 OR MIT |  |
| regex-automata | 0.4.18 | Apache-2.0 OR MIT |  |
| regex-syntax | 0.8.11 | Apache-2.0 OR MIT |  |
| renderdoc-sys | 1.1.0 | Apache-2.0 OR MIT | Windows |
| resvg | 0.45.1 | Apache-2.0 OR MIT |  |
| rfd | 0.18.0 | MIT |  |
| rgb | 0.8.53 | MIT |  |
| ring | 0.17.14 | Apache-2.0 AND ISC |  |
| ringbuf | 0.6.0 | Apache-2.0 OR MIT |  |
| roxmltree | 0.20.0 | Apache-2.0 OR MIT |  |
| rustc-hash | 1.1.0 | Apache-2.0 OR MIT |  |
| rustc-hash | 2.1.3 | Apache-2.0 OR MIT |  |
| rustls | 0.23.46 | Apache-2.0 OR ISC OR MIT |  |
| rustls-pki-types | 1.16.0 | Apache-2.0 OR MIT |  |
| rustls-webpki | 0.103.17 | ISC |  |
| rustybuzz | 0.20.1 | MIT |  |
| scopeguard | 1.2.0 | Apache-2.0 OR MIT |  |
| self_cell | 1.3.0 | Apache-2.0 OR GPL-2.0-only |  |
| serde | 1.0.229 | Apache-2.0 OR MIT |  |
| serde_core | 1.0.229 | Apache-2.0 OR MIT |  |
| serde_json | 1.0.154 | Apache-2.0 OR MIT |  |
| sha1 | 0.10.7 | Apache-2.0 OR MIT |  |
| sha2 | 0.11.1 | Apache-2.0 OR MIT |  |
| simd-adler32 | 0.3.10 | MIT |  |
| simplecss | 0.2.2 | Apache-2.0 OR MIT |  |
| siphasher | 1.0.4 | Apache-2.0 OR MIT |  |
| skrifa | 0.44.0 | Apache-2.0 OR MIT |  |
| smallvec | 1.16.5 | Apache-2.0 OR MIT |  |
| smol_str | 0.2.2 | Apache-2.0 OR MIT |  |
| spirv | 0.4.0+sdk-1.4.341.0 | Apache-2.0 | Windows |
| stable_deref_trait | 1.2.1 | Apache-2.0 OR MIT |  |
| static_assertions | 1.1.0 | Apache-2.0 OR MIT |  |
| strict-num | 0.1.1 | MIT |  |
| subtle | 2.6.1 | BSD-3-Clause |  |
| svgtypes | 0.15.3 | Apache-2.0 OR MIT |  |
| sys-locale | 0.3.2 | Apache-2.0 OR MIT |  |
| thiserror | 2.0.21 | Apache-2.0 OR MIT |  |
| tiff | 0.11.3 | MIT | macOS |
| tiny-skia | 0.11.4 | BSD-3-Clause |  |
| tiny-skia | 0.12.0 | BSD-3-Clause |  |
| tiny-skia-path | 0.11.4 | BSD-3-Clause |  |
| tiny-skia-path | 0.12.0 | BSD-3-Clause |  |
| tinystr | 0.8.5 | Unicode-3.0 |  |
| tracing | 0.1.44 | MIT |  |
| tracing-core | 0.1.36 | MIT |  |
| ttf-parser | 0.25.1 | Apache-2.0 OR MIT |  |
| type-map | 0.5.1 | Apache-2.0 OR MIT |  |
| typenum | 1.20.1 | Apache-2.0 OR MIT |  |
| unicase | 2.10.0 | Apache-2.0 OR MIT |  |
| unicode-bidi-mirroring | 0.4.0 | Apache-2.0 OR MIT |  |
| unicode-ccc | 0.4.0 | Apache-2.0 OR MIT |  |
| unicode-general-category | 1.1.0 | Apache-2.0 |  |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |  |
| unicode-properties | 0.1.5 | (MIT OR Apache-2.0) AND Unicode-3.0 |  |
| unicode-script | 0.5.9 | Apache-2.0 OR MIT |  |
| unicode-segmentation | 1.13.3 | Apache-2.0 OR MIT |  |
| unicode-width | 0.2.3 | Apache-2.0 OR MIT |  |
| universal-hash | 0.6.1 | Apache-2.0 OR MIT |  |
| untrusted | 0.9.0 | ISC |  |
| ureq | 2.12.1 | Apache-2.0 OR MIT |  |
| url | 2.5.8 | Apache-2.0 OR MIT |  |
| usvg | 0.45.1 | Apache-2.0 OR MIT |  |
| utf8_iter | 1.1.0 | Apache-2.0 OR MIT |  |
| utf_types | 1.0.0 | Apache-2.0 OR MIT |  |
| uuid | 1.29.2 | Apache-2.0 OR MIT |  |
| vello_common | 0.2.0 | Apache-2.0 OR MIT |  |
| vello_cpu | 0.2.0 | Apache-2.0 OR MIT |  |
| web-time | 1.1.0 | Apache-2.0 OR MIT |  |
| webbrowser | 1.2.7 | Apache-2.0 OR MIT |  |
| webpki-roots | 0.26.11 | CDLA-Permissive-2.0 |  |
| webpki-roots | 1.0.12 | CDLA-Permissive-2.0 |  |
| weezl | 0.1.12 | Apache-2.0 OR MIT | macOS |
| wgpu | 30.0.1 | Apache-2.0 OR MIT |  |
| wgpu-core | 30.0.1 | Apache-2.0 OR MIT |  |
| wgpu-core-deps-apple | 30.0.1 | Apache-2.0 OR MIT | macOS |
| wgpu-core-deps-windows-linux-android | 30.0.1 | Apache-2.0 OR MIT | Windows |
| wgpu-hal | 30.0.1 | Apache-2.0 OR MIT |  |
| wgpu-naga-bridge | 30.0.1 | Apache-2.0 OR MIT |  |
| wgpu-types | 30.0.1 | Apache-2.0 OR MIT |  |
| windows | 0.62.2 | Apache-2.0 OR MIT | Windows |
| windows-collections | 0.3.2 | Apache-2.0 OR MIT | Windows |
| windows-core | 0.62.2 | Apache-2.0 OR MIT | Windows |
| windows-future | 0.3.2 | Apache-2.0 OR MIT | Windows |
| windows-link | 0.2.1 | Apache-2.0 OR MIT | Windows |
| windows-numerics | 0.3.1 | Apache-2.0 OR MIT | Windows |
| windows-result | 0.4.1 | Apache-2.0 OR MIT | Windows |
| windows-strings | 0.5.1 | Apache-2.0 OR MIT | Windows |
| windows-sys | 0.52.0 | Apache-2.0 OR MIT | Windows |
| windows-sys | 0.59.0 | Apache-2.0 OR MIT | Windows |
| windows-sys | 0.61.2 | Apache-2.0 OR MIT | Windows |
| windows-targets | 0.52.6 | Apache-2.0 OR MIT | Windows |
| windows-threading | 0.2.1 | Apache-2.0 OR MIT | Windows |
| windows_x86_64_msvc | 0.52.6 | Apache-2.0 OR MIT | Windows |
| winit | 0.30.13 | Apache-2.0 |  |
| writeable | 0.6.4 | Unicode-3.0 |  |
| xmlwriter | 0.1.0 | MIT |  |
| yoke | 0.8.4 | Unicode-3.0 |  |
| zerocopy | 0.8.63 | Apache-2.0 OR BSD-2-Clause OR MIT |  |
| zerofrom | 0.1.8 | Unicode-3.0 |  |
| zeroize | 1.9.1 | Apache-2.0 OR MIT |  |
| zerotrie | 0.2.5 | Unicode-3.0 |  |
| zerovec | 0.11.9 | Unicode-3.0 |  |
| zip | 2.6.1 | MIT |  |
| zmij | 1.0.23 | MIT |  |
| zopfli | 0.8.4 | Apache-2.0 |  |
| zune-core | 0.5.3 | Apache-2.0 OR MIT OR Zlib |  |
| zune-jpeg | 0.5.15 | Apache-2.0 OR MIT OR Zlib |  |

</details>

목록은 `cargo tree -e normal,no-proc-macro --target <대상> --prefix none -f '{p}|{l}'` 로 다시 만들 수 있습니다. 의존성을 바꾸면 함께 고치세요.
