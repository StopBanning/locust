"""Speech-like sound from arithmetic alone (a buzz through three moving formants, in syllables, with a little hiss),
and how the files beside this one were made from it on 21 Dec 2026. No recorded or system voice is in any of them.

    python3 speech.py mono.wav 0.6 1
    python3 speech.py stereo.wav 0.6 2

libopus-mono.webm and libopus-stereo.webm, ffmpeg 9.0.2 with libopus, at speech rates so SILK and hybrid frames are used:

    ffmpeg -i mono.wav -c:a libopus -application voip -b:a 20k -frame_duration 20 -map_metadata -1 \\
        -fflags +bitexact -flags:a +bitexact libopus-mono.webm        (40k for the stereo one)

chromium-recorder.webm is what Chromium 156's MediaRecorder writes, asked as Electron asks (voicePreview.ts:150 and 153):
`new MediaRecorder(stream, { mimeType: 'audio/webm;codecs=opus' })`, `start(250)`, stereo.wav played into a
MediaStreamDestination with no speaker (`sinkId: { type: 'none' }`). It differs from ffmpeg's: segment and cluster of
unknown size, 60 ms packets of three frames, no pre-skip, 128 kbit/s.

Each .s16 is ffmpeg's decoding of the .webm by libopus (`ffmpeg -c:a libopus -i x.webm -f s16le`), every 13th frame kept.
"""
import math, random, struct, sys, wave
RATE = 48000

def speech(seconds, pitch, seed):
    random.seed(seed)
    out, phase = [], 0.0
    state = [[0.0, 0.0] for _ in range(3)]
    n = int(seconds * RATE)
    for i in range(n):
        t = i / RATE
        f0 = pitch * (1 + 0.12 * math.sin(2 * math.pi * 2.3 * t))
        phase += f0 / RATE
        pulse = 0.0
        if phase >= 1: phase -= 1; pulse = 1.0
        syllable = max(0.0, math.sin(2 * math.pi * 4.1 * t + 0.4)) ** 0.6
        source = pulse * 6 + random.uniform(-1, 1) * 0.03
        v = 0.0
        sway = math.sin(2 * math.pi * 3.0 * t)
        for k, (f, bw, g) in enumerate(((520 + 180 * sway, 90, 1.0), (1500 - 500 * sway, 120, 0.6), (2700, 180, 0.35))):
            r = math.exp(-math.pi * bw / RATE)
            y = source * (1 - r) * 4 + 2 * r * math.cos(2 * math.pi * f / RATE) * state[k][0] - r * r * state[k][1]
            state[k][1], state[k][0] = state[k][0], y
            v += g * y
        out.append(v * syllable)
    top = max(map(abs, out))
    return [v / top * 0.6 for v in out]

if __name__ == "__main__":
    path, seconds, channels = sys.argv[1], float(sys.argv[2]), int(sys.argv[3])
    left = speech(seconds, 125, 1)
    right = speech(seconds, 190, 2) if channels == 2 else None
    with wave.open(path, "wb") as w:
        w.setnchannels(channels); w.setsampwidth(2); w.setframerate(RATE)
        frames = zip(left, right) if right else zip(left)
        w.writeframes(b"".join(struct.pack("<h", round(v * 32767)) for f in frames for v in f))
