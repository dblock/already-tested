# Trims the silence ElevenLabs leaves before and after each step's narration, keeping 40 ms,
# and rewrites out/audio/durations.json so render and assemble use the shorter clips.
import json
import subprocess

OUT = "out/audio/"
durations = json.load(open(OUT + "durations.json"))
trim = "silenceremove=start_periods=1:start_threshold=-50dB:start_silence=0.04"
for scene, steps in durations.items():
    for k, before in enumerate(steps):
        path = f"{OUT}{scene}-{k}.wav"
        tmp = f"{OUT}{scene}-{k}.trim.wav"
        chain = f"{trim},areverse,{trim},areverse"
        subprocess.run(["ffmpeg", "-y", "-v", "error", "-i", path, "-af", chain, "-c:a", "pcm_s16le", tmp], check=True)
        subprocess.run(["mv", tmp, path], check=True)
        after = float(subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", path], capture_output=True, text=True, check=True).stdout)
        steps[k] = after
json.dump(durations, open(OUT + "durations.json", "w"), indent=2)
print("spoken after trim:", round(sum(sum(s) for s in durations.values()), 2), "s")
