#!/bin/bash
# 맥 앱 묶음 만들기 (GitHub 맥 서버에서): dist/SermonShorts.app → ZIP·DMG
#   Contents/MacOS/SermonShorts, Contents/Resources/{assets,bin}. ffmpeg·ffprobe 는 jellyfin-ffmpeg 의 portable GPL 빌드.
#   Apple 칩은 서명 없는 코드를 실행하지 않으므로 ad-hoc 서명한다.
set -euo pipefail
cd "$(dirname "$0")/.."
ARCH="$1"; LABEL="$2"
VER="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
APP="dist/SermonShorts.app"
rm -rf dist; mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/bin"
cp "${SS_BIN:-target/release/sermon_shorts}" "$APP/Contents/MacOS/SermonShorts"   # SS_BIN: 교차 빌드한 실행 파일
rsync -a --exclude google-client.json assets "$APP/Contents/Resources/"
# ffmpeg·ffprobe: 나눠 줄 수 있는 GPL 빌드여야 한다 (--enable-nonfree 빌드는 배포 금지).
# 판을 바꾸면 아래 SHA-256, licenses/FFMPEG-SOURCE.txt, docs/THIRD_PARTY_NOTICES.md 를 함께 고친다
FFVER=8.1.3-2
case "$ARCH" in
  arm64) FFARCH=macarm64; FFSHA=d898cc819e7c4e9219d6410ddbdaada0838f14bec6ff89e283639915394cb43f ;;
  x64) FFARCH=mac64; FFSHA=d394180f1155f84857544a48a99869f5741ccc50c5a1f73d2797429a2b326448 ;;
  *) echo "모르는 칩: $ARCH (arm64 | x64)" >&2; exit 1 ;;
esac
FFTMP="$(mktemp -d)"
curl -fsSL --retry 3 -o "$FFTMP/ffmpeg.tar.xz" "https://github.com/jellyfin/jellyfin-ffmpeg/releases/download/v$FFVER/jellyfin-ffmpeg_${FFVER}_portable_$FFARCH-gpl.tar.xz"
echo "$FFSHA  $FFTMP/ffmpeg.tar.xz" | shasum -a 256 -c -
tar -xJf "$FFTMP/ffmpeg.tar.xz" -C "$APP/Contents/Resources/bin" ffmpeg ffprobe
rm -rf "$FFTMP"
# 빌드 구성은 실행 파일 안에 글자로 들어 있다 (교차 빌드처럼 실행할 수 없는 서버에서도 확인)
for t in ffmpeg ffprobe; do
  if LC_ALL=C grep -aq -e '--enable-nonfree' "$APP/Contents/Resources/bin/$t"; then echo "$t 이 --enable-nonfree 빌드입니다: 배포할 수 없습니다" >&2; exit 1; fi
done
# 맥 내장 받아쓰기 도우미 (tools/mac_stt, macOS 26 이상에서 동작). 만들려면 macOS 26 SDK 가 있어야 한다: 없으면 빼고 만든다(그 앱은 위스퍼만 쓴다)
SDKV="$(xcrun --show-sdk-version 2>/dev/null || echo 0)"
if [ "${SDKV%%.*}" -ge 26 ] 2>/dev/null; then
  if [ "$ARCH" = x64 ]; then STT_T=x86_64; else STT_T=arm64; fi
  if swiftc -O -parse-as-library -target "$STT_T-apple-macos11.0" tools/mac_stt/main.swift -o "$APP/Contents/Resources/bin/ss-stt-apple"; then echo "맥 받아쓰기 도우미 넣음 (SDK $SDKV)"; else echo "맥 받아쓰기 도우미를 만들지 못해 빼고 만듦"; rm -f "$APP/Contents/Resources/bin/ss-stt-apple"; fi
else
  echo "SDK $SDKV: 맥 받아쓰기 도우미 빼고 만듦 (macOS 26 SDK 필요)"
fi
# yt-dlp 는 묶지 않는다(36MB): 앱이 처음 유튜브를 쓸 때 공식 최신판을 사용자 자료(runtime/bin)에 받아 두고 스스로 업데이트한다
rm -rf "$APP/Contents/Resources/assets/bin"
# 라이선스 문서 (앱 도움말 → 라이선스 정보가 이 폴더를 연다)
LIC="$APP/Contents/Resources/licenses"; mkdir -p "$LIC"
cp LICENSE "$LIC/LICENSE"
cp docs/THIRD_PARTY_NOTICES.md docs/FFMPEG-GPLv3.txt docs/YTDLP-LICENSE.txt licenses/* "$LIC/"
for f in LICENSE THIRD_PARTY_NOTICES.md FFMPEG-GPLv3.txt YTDLP-LICENSE.txt FFMPEG-SOURCE.txt YTDLP-SOURCE.txt RUST-LIBRARIES.html README.txt; do test -f "$LIC/$f" || { echo "라이선스 문서 없음: $f" >&2; exit 1; }; done
# 디버그 기호 빼기 (약 5MB)
strip -x "$APP/Contents/MacOS/SermonShorts"
chmod +x "$APP/Contents/MacOS/SermonShorts" "$APP/Contents/Resources/bin/"*
# 아이콘
ICON="$(mktemp -d)/icon.iconset"; mkdir -p "$ICON"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/images/app-icon.png --out "$ICON/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) assets/images/app-icon.png --out "$ICON/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICON" -o "$APP/Contents/Resources/icon.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>SermonShorts</string>
  <key>CFBundleDisplayName</key><string>설교 쇼츠 편집기 (Rust 베타)</string>
  <key>CFBundleIdentifier</key><string>com.hahadark.sermonshorts.rust</string>
  <key>CFBundleExecutable</key><string>SermonShorts</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VER}</string>
  <key>CFBundleVersion</key><string>${VER}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.video</string>
</dict></plist>
PLIST
# 서명: 늘 같은 인증서(MAC_SIGN_HASH, 워크플로가 넣음)로 서명해야 맥이 업데이트한 앱을 같은 앱으로 알아본다
# (폴더 접근·키체인 허락을 업데이트마다 다시 묻지 않게). 인증서가 없으면 임시 서명(-)
SIGN="${MAC_SIGN_HASH:--}"
KCARG=(); if [ -n "${MAC_SIGN_KEYCHAIN:-}" ]; then KCARG=(--keychain "$MAC_SIGN_KEYCHAIN"); fi
codesign --force --timestamp=none ${KCARG[@]+"${KCARG[@]}"} --sign "$SIGN" "$APP/Contents/Resources/bin/"*
codesign --force --timestamp=none ${KCARG[@]+"${KCARG[@]}"} --sign "$SIGN" "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"
codesign -d -r- "$APP" 2>&1 | sed -n 's/^designated => /서명 요구 조건: /p'
NAME="SermonShorts-Rust-$VER-mac-$LABEL"
ditto -c -k --sequesterRsrc --keepParent "$APP" "dist/$NAME.zip"
STAGE="$(mktemp -d)"; ditto "$APP" "$STAGE/SermonShorts.app"; ln -s /Applications "$STAGE/Applications"
ok=0
for try in 1 2 3 4 5; do
  if hdiutil create -volname "SermonShorts $VER" -srcfolder "$STAGE" -ov -format UDZO "dist/$NAME.dmg" >/dev/null; then ok=1; break; fi
  echo "hdiutil 실패 ($try/5)"; sleep $((try * 5))
done
[ "$ok" = 1 ] || { echo "DMG 를 만들지 못했습니다" >&2; exit 1; }
ls -la dist