#!/bin/bash
# 앱 묶음의 ffmpeg·ffprobe 확인 (맥 CI):
#   1) --enable-nonfree 가 없는 빌드인지 (nonfree 빌드는 나눠 줄 수 없다)
#   2) 앱이 ffmpeg 에 넘기는 코덱·필터·형식·프로토콜이 모두 있는지
#   3) 앱이 쓰는 대표 명령이 실제로 도는지 (9:16 내보내기, 16kHz wav 뽑기 등) → ffprobe 로 결과 확인
#   bash tools/mac_ffmpeg_check.sh dist/SermonShorts.app <결과 폴더>
# 앱이 쓰는 ffmpeg 인자를 바꾸면(src/*.rs, assets/engine/transcribe.py, tools/mac_stt) 여기 목록도 함께 고친다.
set -euo pipefail
APP="$1"; OUT="$2"; mkdir -p "$OUT"
FF="$APP/Contents/Resources/bin/ffmpeg"; FP="$APP/Contents/Resources/bin/ffprobe"

# ---------------------------------------------------------------- 빌드 구성
for t in "$FF" "$FP"; do
  n="$(basename "$t")"
  "$t" -version > "$OUT/$n-version.txt"
  "$t" -hide_banner -buildconf > "$OUT/$n-buildconf.txt"
  echo "===== $n -version"; cat "$OUT/$n-version.txt"
  echo "===== $n -buildconf"; cat "$OUT/$n-buildconf.txt"
  if grep -q -e '--enable-nonfree' "$OUT/$n-version.txt" "$OUT/$n-buildconf.txt"; then echo "실패: $n 이 --enable-nonfree 빌드입니다" >&2; exit 1; fi
  grep -q -e '--enable-gpl' "$OUT/$n-buildconf.txt" || { echo "실패: $n 구성에 --enable-gpl 이 없습니다" >&2; exit 1; }
done
"$FF" -hide_banner -L > "$OUT/ffmpeg-license.txt"
if grep -qi 'not legally redistributable\|nonfree and unredistributable' "$OUT/ffmpeg-license.txt"; then echo "실패: 나눠 줄 수 없는 빌드" >&2; exit 1; fi
echo "nonfree 없음 확인"

# ---------------------------------------------------------------- 기능 목록
missing=0
need() { # need <ffmpeg 목록 옵션> 이름…
  local list="$1"; shift
  # 목록의 둘째 칸이 이름 ("mov,mp4,m4a" 처럼 쉼표로 묶인 것도 있다)
  local have; have="$("$FF" -hide_banner "$list" 2>/dev/null | awk '{print $2}' | tr ',' '\n')"
  for x in "$@"; do grep -qx -- "$x" <<<"$have" || { echo "없음 ($list): $x"; missing=1; }; done
}
need -encoders libx264 h264_videotoolbox aac libmp3lame pcm_s16le pcm_f32le rawvideo png
need -decoders h264 hevc vp8 vp9 av1 mpeg4 prores aac mp3 opus vorbis flac alac pcm_s16le pcm_s16be png mjpeg
need -demuxers mov matroska concat mp3 ogg wav aiff flac mpegts avi image2 f32le
need -muxers mp4 wav mp3 null rawvideo f32le s16le
need -filters trim atrim setpts asetpts concat split crop scale format overlay color boxblur colorchannelmixer alphamerge fade afade apad adelay volume aformat amix aresample alimiter acompressor loudnorm volumedetect silencedetect fps testsrc2 sine aevalsrc drawbox
protos="$("$FF" -hide_banner -protocols 2>/dev/null | tr -d ' ')"
for x in file pipe http https; do grep -qx "$x" <<<"$protos" || { echo "없음 (-protocols): $x"; missing=1; }; done
[ "$missing" = 0 ] || { echo "실패: 앱에 필요한 기능이 빠졌습니다" >&2; exit 1; }
echo "필요한 코덱·필터·형식·프로토콜 모두 있음"

# ---------------------------------------------------------------- 대표 명령
W="$(mktemp -d)"
ff() { "$FF" -hide_banner -v error -nostdin -y "$@"; }
probe() { "$FP" -v error -select_streams "$1" -show_entries "stream=$2" -of csv=p=0 "$3"; }
is() { # is <설명> <기대> <실제>
  [ "$2" = "$3" ] || { echo "실패: $1 — 기대 '$2', 실제 '$3'" >&2; exit 1; }
  echo "  $1: $3"
}
ff -f lavfi -i testsrc2=size=1280x720:rate=30 -f lavfi -i sine=frequency=440:sample_rate=48000 -t 8 -c:v libx264 -pix_fmt yuv420p -c:a aac "$W/src.mp4"
ff -f lavfi -i color=c=black@0.0:s=1080x1920,format=rgba -frames:v 1 "$W/empty.png"
printf "file 'empty.png'\nduration 3.000\nfile 'empty.png'\nduration 9999\n" > "$W/lines.txt"

echo "[9:16 내보내기] (src/export.rs 와 같은 필터·인코더 설정)"
fg="[0:v]trim=start_frame=0:end_frame=60,setpts=PTS-STARTPTS[v0]; [0:a]atrim=start=0:end=2,asetpts=PTS-STARTPTS,afade=t=in:d=0.010,afade=t=out:st=1.990:d=0.010[a0]; "
fg+="[0:v]trim=start=3:end=5,setpts=PTS-STARTPTS[v1]; [4:a]atrim=start=3:end=5,asetpts=PTS-STARTPTS,adelay=delays=100.000:all=1,apad,atrim=end=2.000[a1]; "
fg+="[v0][a0][v1][a1]concat=n=2:v=1:a=1[vcat][acat]; [vcat]split=2[vmain][vbgsrc]; "
fg+="[vmain]crop=w='min(in_w,in_h*1.0000)':h='min(in_w,in_h*1.0000)':x='(in_w*0.5-out_w/2)':y=0,scale=1080:1080,format=rgba[vrgba]; color=c=white:s=1080x1080:d=1,format=gray[vmask]; [vrgba][vmask]alphamerge[vround]; "
fg+="[vbgsrc]scale=270:480:force_original_aspect_ratio=increase,crop=270:480,boxblur=luma_radius=8:luma_power=2:chroma_radius=8:chroma_power=2,scale=1080:1920,format=gbrp,colorchannelmixer=rr=0.450:gg=0.450:bb=0.450[base]; "
fg+="[base][vround]overlay=x=0:y=420[basev]; [basev][1:v]overlay=x=0:y=0:shortest=1[ovl1]; [2:v]format=rgba,fade=t=in:st=0:d=1:alpha=1[footer]; [ovl1][footer]overlay=x=0:y=0:shortest=1[ovl2]; [ovl2][3:v]overlay=x=0:y=0:shortest=1,format=yuv420p[vout]; "
fg+="[acat]acompressor=threshold=0.063:ratio=3:knee=1.995:attack=12:release=250:makeup=1.585,volume=3dB,aresample=192000,alimiter=limit=0.794:attack=5:release=80:level=false:latency=true,aresample=48000[avox]; "
fg+="[5:a]atrim=start=0:end=4,asetpts=PTS-STARTPTS,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,afade=t=in:st=0:d=0.500,volume=0.200,adelay=200|200[bgm]; [avox]aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[speech]; [speech][bgm]amix=inputs=2:duration=first:dropout_transition=0:normalize=0[aout]"
ff -ss 0.000 -to 7.000 -i "$W/src.mp4" -loop 1 -t 7.000 -i "$W/empty.png" -loop 1 -t 7.000 -i "$W/empty.png" -f concat -safe 0 -i "$W/lines.txt" \
  -ss 0.000 -to 7.000 -i "$W/src.mp4" -f lavfi -t 6 -i sine=frequency=220 \
  -filter_complex "$fg" -map "[vout]" -map "[aout]" -t 4.000000 -c:v libx264 -preset medium -crf 18 -c:a aac -b:a 192k -ar 48000 -r 30 -movflags +faststart -progress pipe:1 "$OUT/short.mp4" > "$W/progress.txt"
grep -q '^out_time_ms=' "$W/progress.txt" || { echo "실패: -progress 출력 없음" >&2; exit 1; }
is "영상 코덱·크기·픽셀" "h264,1080,1920,yuv420p" "$(probe v:0 codec_name,width,height,pix_fmt "$OUT/short.mp4")"
is "소리 코덱·샘플레이트·채널" "aac,48000,2" "$(probe a:0 codec_name,sample_rate,channels "$OUT/short.mp4")"
"$FP" -v error -show_entries format=duration -of csv=p=0 "$OUT/short.mp4" | awk '{ if ($1 < 3.8 || $1 > 4.2) { print "실패: 길이 " $1; exit 1 } print "  길이(초): " $1 }'
# 끝까지 풀어 보기 (깨진 곳이 있으면 실패)
err="$("$FF" -hide_banner -v error -xerror -i "$OUT/short.mp4" -f null - 2>&1)"; is "처음부터 끝까지 재생(디코딩) 오류" "" "$err"

echo "[Whisper·맥 받아쓰기용 16kHz wav] (assets/engine/transcribe.py, tools/mac_stt)"
ff -ss 1.0 -t 5.0 -i "$W/src.mp4" -ar 16000 -ac 1 -c:a pcm_s16le "$OUT/stt.wav"
is "wav 코덱·샘플레이트·채널" "pcm_s16le,16000,1" "$(probe a:0 codec_name,sample_rate,channels "$OUT/stt.wav")"

echo "[미리보기·파형] (player.rs, media.rs, peaks.rs, bgm.rs)"
is "한 장면 rgba 바이트" "$((320 * 180 * 4))" "$(ff -ss 2.000 -i "$W/src.mp4" -frames:v 1 -an -vf scale=320:180:flags=bilinear -pix_fmt rgba -f rawvideo - | wc -c | tr -d ' ')"
is "재생용 장면 1초 (30장) 바이트" "$((30 * 320 * 180 * 4))" "$(ff -ss 2.000000 -i "$W/src.mp4" -t 1.000000 -an -vf fps=30,scale=320:180:flags=bilinear -pix_fmt rgba -f rawvideo - | wc -c | tr -d ' ')"
[ "$(ff -ss 2 -i "$W/src.mp4" -t 1 -vn -ac 2 -ar 48000 -f f32le - | wc -c)" -gt 300000 ] || { echo "실패: f32le" >&2; exit 1; }
[ "$(ff -i "$W/src.mp4" -vn -ac 1 -ar 8000 -f s16le - | wc -c)" -gt 100000 ] || { echo "실패: s16le" >&2; exit 1; }
echo "  소리 f32le·s16le 뽑기 됨"

echo "[목소리 크기 재기·무음 찾기] (voice.rs, tidy.rs)"
"$FF" -hide_banner -nostats -ss 0.000 -to 7.000 -i "$W/src.mp4" -vn -filter_complex "[0:a]atrim=start=0:end=2,asetpts=PTS-STARTPTS[a0]; [a0]concat=n=1:v=0:a=1[acat]; [acat]loudnorm=I=-14:TP=-1.5:LRA=11:print_format=json[out]" -map "[out]" -f null - 2>"$W/loud.txt"
grep -q '"input_i"' "$W/loud.txt" || { echo "실패: loudnorm" >&2; exit 1; }
"$FF" -hide_banner -nostats -ss 0.000 -i "$W/src.mp4" -map 0:a:0 -vn -sn -af volumedetect -f null - 2>"$W/vol.txt"
grep -q 'mean_volume:' "$W/vol.txt" || { echo "실패: volumedetect" >&2; exit 1; }
ff -f lavfi -i "aevalsrc=0:d=2" "$W/silent.wav"
"$FF" -hide_banner -nostats -i "$W/silent.wav" -af silencedetect=noise=-35dB:d=0.15 -f null - 2>"$W/sil.txt"
grep -q 'silence_start' "$W/sil.txt" || { echo "실패: silencedetect" >&2; exit 1; }
echo "  loudnorm·volumedetect·silencedetect 됨"

echo "[부드러운 미리보기 영상] (proxy.rs: videotoolbox, 안 되면 libx264)"
proxy() { ff -progress pipe:1 -nostats -i "$W/src.mp4" -map 0:v:0 -map "0:a:0?" "$@" -g 15 -keyint_min 15 -bf 0 -pix_fmt yuv420p -fps_mode passthrough -c:a copy -movflags +faststart -f mp4 "$W/proxy.mp4" >/dev/null; }
proxy -c:v libx264 -preset ultrafast -tune fastdecode -crf 26 -sc_threshold 0
is "libx264 미리보기 영상" "h264" "$(probe v:0 codec_name "$W/proxy.mp4")"
# CI 서버(가상 머신)에는 하드웨어 인코더가 없을 수 있다: 안 되면 알리기만 (앱도 libx264 로 넘어간다)
if proxy -c:v h264_videotoolbox -q:v 55 -realtime 1; then is "videotoolbox 미리보기 영상" "h264" "$(probe v:0 codec_name "$W/proxy.mp4")"; else echo "  주의: 이 서버에서는 h264_videotoolbox 가 돌지 않음"; fi
"$FP" -v error -select_streams v:0 -skip_frame nokey -read_intervals "%+90" -show_entries frame=best_effort_timestamp_time -of csv=p=0 "$W/src.mp4" | grep -q . || { echo "실패: 기준 화면 읽기" >&2; exit 1; }

echo "[이어 붙이기·합치기] (youtube.rs)"
ff -ss 0.000000 -i "$W/src.mp4" -ss 0.000000 -i "$W/src.mp4" -map 0:v:0 -map 1:a:0 -c copy -movflags +faststart "$W/mux.mp4"
printf "ffconcat version 1.0\nfile '%s'\nfile '%s'\n" "$W/mux.mp4" "$W/mux.mp4" > "$W/clips.txt"
ff -f concat -safe 0 -i "$W/clips.txt" -map 0:v:0 -map 0:a:0 -c copy -movflags +faststart "$W/clips.mp4"
is "이어 붙인 영상" "h264" "$(probe v:0 codec_name "$W/clips.mp4")"

echo "[음성으로 듣기·MP3 저장] (speech.rs)"
ff -i "$OUT/stt.wav" "$W/say.aiff"
ff -i "$W/say.aiff" -ar 44100 -ac 1 -c:a pcm_s16le "$W/say.wav"
ff -i "$W/say.wav" -codec:a libmp3lame -q:a 3 "$W/say.mp3"
is "MP3" "mp3" "$(probe a:0 codec_name "$W/say.mp3")"

echo "[원본으로 들어올 수 있는 다른 코덱 읽기]"
ff -i "$W/src.mp4" -t 1 -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -c:a libopus "$W/vp9.webm"
ff -i "$W/vp9.webm" -f null -
ff -i "$W/src.mp4" -t 1 -c:v libsvtav1 -preset 12 -an "$W/av1.mp4"
ff -i "$W/av1.mp4" -f null -
ff -i "$W/src.mp4" -t 1 -c:v libx265 -preset ultrafast -x265-params log-level=error -an "$W/hevc.mp4"
ff -i "$W/hevc.mp4" -f null -
echo "  VP9/Opus·AV1·HEVC 읽기 됨"

echo "[인터넷 주소 읽기] (배경음악 미리 듣기, 유튜브 미리보기: https)"
# 목록의 첫 곡(incompetech)과 위키미디어 곡. 바깥 사이트 사정으로 실패할 수 있어 하나만 되면 통과
URLS="$(python3 -c 'import json; t = json.load(open("assets/bgm/catalog.json", encoding="utf-8"))["tracks"]; print(t[0]["url"]); print(next(x["url"] for x in t if "wikimedia" in x["url"]))')"
got=0
for u in $URLS; do
  if n="$("$FF" -hide_banner -v error -nostdin -i "$u" -t 1 -vn -ac 2 -ar 48000 -f f32le - | wc -c | tr -d ' ')" && [ "$n" -gt 0 ]; then echo "  https 소리 읽기 됨: $u ($n 바이트)"; got=1; continue; fi
  echo "  주의: 읽지 못함: $u"
done
[ "$got" = 1 ] || { echo "실패: https 주소를 읽지 못했습니다" >&2; exit 1; }
rm -rf "$W"
echo "ffmpeg 확인 통과"
