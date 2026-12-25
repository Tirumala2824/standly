#!/usr/bin/env bash
# Stitch the recorded Playwright walkthrough (VIDEO=1 demo/run-demo.sh test) into one MP4 + a short GIF.
# Every frame between the title and end cards is a screen recording of the running app in demo mode.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SRC="$ROOT/demo/output/playwright"
TMP="$ROOT/demo/output/video-build"
OUT="$ROOT/docs/assets/video"
FONT="${FONT:-C\\:/Windows/Fonts/segoeui.ttf}"
mkdir -p "$TMP" "$OUT"
ORDER=(shows-what-needs-attention ncy-with-both-updates-cited call-runs-the-full-pipeline e-matching-commitment-moved
       nothing-runs-automatically rified-until-a-lead-says-so ials-blocker-on-a-third-day ay-summarised-with-evidence
       s-and-admits-when-it-cannot)
enc=(-c:v libx264 -preset medium -crf 30 -pix_fmt yuv420p -r 25 -an)

card() {  # card <file> <seconds> <title> <subtitle>
  ffmpeg -y -loglevel error -f lavfi -i "color=c=0xf8f8f6:s=1440x900:d=$2" -vf \
    "drawtext=fontfile='$FONT':text='$3':fontcolor=0x18181b:fontsize=52:x=(w-text_w)/2:y=(h/2)-60,\
drawtext=fontfile='$FONT':text='$4':fontcolor=0x52525b:fontsize=26:x=(w-text_w)/2:y=(h/2)+20" "${enc[@]}" "$1"
}

card "$TMP/00-title.mp4" 4 "Standly" "AI voice standups with commitment memory · recorded from the running app (demo mode)"
: > "$TMP/list.txt"
echo "file '00-title.mp4'" >> "$TMP/list.txt"
i=1
for key in "${ORDER[@]}"; do
  clip=$(ls -d "$SRC"/*"$key"*/video.webm | head -1)
  ffmpeg -y -loglevel error -i "$clip" -vf "scale=1440:900,setsar=1" "${enc[@]}" "$TMP/$(printf %02d $i).mp4"
  echo "file '$(printf %02d $i).mp4'" >> "$TMP/list.txt"
  i=$((i+1))
done
card "$TMP/99-end.mp4" 5 "It helps teams figure out what needs to happen next." "Synthetic team · simulated calls · no phone was dialled"
echo "file '99-end.mp4'" >> "$TMP/list.txt"

ffmpeg -y -loglevel error -f concat -safe 0 -i "$TMP/list.txt" -c copy "$OUT/standly-demo.mp4"
# README hero GIF: the first ~14 s of the dashboard and dependency scenes, small and light.
ffmpeg -y -loglevel error -ss 4 -t 14 -i "$OUT/standly-demo.mp4" \
  -vf "fps=8,scale=960:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=96[p];[b][p]paletteuse=dither=bayer" "$OUT/standly-demo.gif"
ls -la "$OUT"
