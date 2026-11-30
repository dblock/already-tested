#!/usr/bin/env bash
# Rebuilds video.mp4, the 30-second explainer embedded in the README.
#
# Needs the explain-with-video skill from https://github.com/dblock/dotfiles (agents/skills),
# Node with playwright-core, ffmpeg, Python 3, and an ElevenLabs API key in the Keychain item
# repo-video-elevenlabs or ~/.config/repo-video/elevenlabs.key. Set SKILL to another checkout of the skill.
set -euo pipefail
cd "$(dirname "$0")"
SKILL=${SKILL:-$HOME/.claude/skills/explain-with-video}
make() { node "$SKILL/scripts/make.mjs" . "$1"; }

make tts
python3 trim.py
make render
make assemble
make page

# Mix a quiet music bed under the narration: ducked while the voice speaks,
# faded in over 1 s and out over the last 2.5 s.
[ -f music/bed.wav ] || python3 music/synth.py
D=$(ffprobe -v error -show_entries format=duration -of csv=p=0 out/video.mp4)
F=$(python3 -c "print(round($D - 2.5, 2))")
GAIN=${GAIN:-0.14}
ffmpeg -y -v error -i out/video.mp4 -i music/bed.wav -filter_complex "\
[0:a]aformat=sample_rates=48000:channel_layouts=stereo,asplit=2[voice][key];\
[1:a]aformat=sample_rates=48000:channel_layouts=stereo,atrim=0:$D,volume=$GAIN,afade=t=in:st=0:d=1,afade=t=out:st=$F:d=2.5[bed];\
[bed][key]sidechaincompress=threshold=0.04:ratio=3:attack=40:release=600[ducked];\
[voice][ducked]amix=inputs=2:normalize=0:duration=first[a]" \
  -map 0:v -map "[a]" -map 0:s? -c:v copy -c:a aac -b:a 160k -c:s copy -movflags +faststart video.mp4
echo "video.mp4: $D s"
