#!/usr/bin/env python3
"""Soundtrack for the StratumZero launch video, written around the device's time word.

StratumZero shows the fraction of the UTC second as 16 bits. Bit k is a square wave at
2^(15-k) Hz: bit 15 cycles once a second, bit 14 twice, ... bit 7 at 256 Hz, bit 5 at
1024 Hz. The score uses that directly:

- Tempo is 120 BPM: two beats per second, so every second is a beat and the rhythmic
  layers are the word's top bits (beats = bit 14, 8ths = bit 13, 16ths = bit 12).
- Tuning is C = 256 Hz (bit 7), and the key is C major, so the tonic is a bit of the word.
- A 1024 Hz pip (bit 5) marks each second, like a radio time signal.
- Build-ups are a "bit cascade": a click train whose rate doubles every half bar until
  it becomes a pitch.

39 bars of 2 s = 78 s. Writes build/music.wav (44.1 kHz stereo) and build/timeline.json.
Run: uv run --with numpy --with scipy python music.py
"""
import json
import pathlib
import numpy as np
from scipy import signal
from scipy.io import wavfile

SR = 44100
BPM = 120
BEAT = 60 / BPM            # 0.5 s
BAR = 4 * BEAT             # 2 s
BARS = 39
N = int(BARS * BAR * SR) + SR
rng = np.random.default_rng(7)

SECTIONS = dict(logo=(0, 3), hook=(3, 7), reveal=(7, 11), timebase=(11, 17), word=(17, 23),
                shutter=(23, 27), extras=(27, 31), pitch=(31, 35), end=(35, 39))
# I - V - vi - IV in C major (MIDI numbers; 60 = C = 256 Hz): open and optimistic
CHORDS = [(48, [60, 64, 67, 72]),   # C
          (43, [59, 62, 67, 71]),   # G
          (45, [60, 64, 69, 72]),   # Am
          (41, [60, 65, 69, 72])]   # F
HOOK_CHORD = CHORDS[2]              # the problem statement sits on the relative minor


def hz(m): return 256.0 * 2 ** ((m - 60) / 12)
def t_of(bar, beat=0.0): return (bar * 4 + beat) * BEAT
def idx(t): return int(round(t * SR))
def inside(bar, *names): return any(SECTIONS[s][0] <= bar < SECTIONS[s][1] for s in names)


def saw(freq, n, phase=0.0):
    k = 4
    t = (np.arange(n * k) / (SR * k)) * freq + phase
    return signal.resample_poly(2 * (t % 1.0) - 1, 1, k)[:n]


def lowpass(x, fc, order=2):
    return signal.sosfilt(signal.butter(order, np.clip(fc, 30, SR * 0.45), fs=SR, output="sos"), x)


def highpass(x, fc, order=2):
    return signal.sosfilt(signal.butter(order, fc, btype="highpass", fs=SR, output="sos"), x)


def bandpass(x, lo, hi):
    return signal.sosfilt(signal.butter(2, [lo, hi], btype="band", fs=SR, output="sos"), x)


def sweep_lp(x, f0, f1, blocks=64):
    out = np.zeros_like(x)
    edges = np.linspace(0, len(x), blocks + 1).astype(int)
    zi = None
    for b in range(blocks):
        fc = f0 * (f1 / f0) ** (b / max(1, blocks - 1))
        sos = signal.butter(2, np.clip(fc, 40, SR * 0.45), fs=SR, output="sos")
        if zi is None:
            zi = signal.sosfilt_zi(sos) * 0
        out[edges[b]:edges[b + 1]], zi = signal.sosfilt(sos, x[edges[b]:edges[b + 1]], zi=zi)
    return out


def env(n, a, d, s=0.0, r=0.0, hold=None):
    hold = n / SR - r if hold is None else hold
    t = np.arange(n) / SR
    e = np.where(t < a, t / max(a, 1e-5), s + (1 - s) * np.exp(-(t - a) / max(d, 1e-5)))
    return e * np.clip(1 - (t - hold) / max(r, 1e-5), 0, 1)


class Track:
    def __init__(self):
        self.l = np.zeros(N)
        self.r = np.zeros(N)

    def add(self, t, x, gain=1.0, pan=0.0):
        i = idx(t)
        if i >= N or i < 0:
            return
        x = x[:N - i]
        self.l[i:i + len(x)] += x * gain * np.sqrt(0.5 * (1 - pan))
        self.r[i:i + len(x)] += x * gain * np.sqrt(0.5 * (1 + pan))

    def add_st(self, t, xl, xr, gain=1.0):
        i = idx(t)
        n = min(len(xl), N - i)
        self.l[i:i + n] += xl[:n] * gain
        self.r[i:i + n] += xr[:n] * gain


# ---------------------------------------------------------------- the time elements
def pip(dur=0.1, f=1024.0):
    """Time-signal pip: bit 5 of the word (1024 Hz), a clean gated sine."""
    n = int(dur * SR)
    t = np.arange(n) / SR
    gate = np.clip(t / 0.004, 0, 1) * np.clip((dur - t) / 0.006, 0, 1)
    return np.sin(2 * np.pi * f * t) * gate


def bit_click(f):
    """A bit flipping: a very short blip at one of the word's octaves of C."""
    n = int(0.03 * SR)
    t = np.arange(n) / SR
    return np.sin(2 * np.pi * f * t) * np.exp(-t / 0.0045)


def cascade(dur, f0=2.0, doublings=8, tone=256.0):
    """Bit cascade: a click train that doubles in rate every dur/doublings seconds,
    from f0 Hz up into pitch. Each click is a short burst of the tonic."""
    n = int(dur * SR)
    out = np.zeros(n)
    step = dur / doublings
    for d in range(doublings):
        rate = f0 * 2 ** d
        t0 = d * step
        width = min(0.03, 0.45 / rate)
        m = int(width * SR)
        tt = np.arange(m) / SR
        # slow clicks are short bursts of the tonic; fast ones are one full sine cycle per
        # period, so the train turns into a pure tone at the click rate (never a one-sided pulse)
        if rate < 48:
            burst = np.sin(2 * np.pi * tone * 2 * tt) * np.hanning(m)
        else:
            m = max(8, int(SR / rate)); burst = np.sin(2 * np.pi * np.arange(m) / m)
        for k in range(int(round(step * rate))):
            i = int((t0 + k / rate) * SR)
            if i + m <= n:
                out[i:i + m] += burst * (0.5 + 0.5 * (d + k / (step * rate)) / doublings)
    return highpass(out, 110)


# ---------------------------------------------------------------- instruments
def kick():
    """Tight and short: a punch, not a sub."""
    n = int(0.22 * SR)
    t = np.arange(n) / SR
    body = np.sin(2 * np.pi * np.cumsum(58 + 150 * np.exp(-t / 0.018)) / SR) * np.exp(-t / 0.07)
    click = highpass(rng.standard_normal(n), 3000) * np.exp(-t / 0.003) * 0.4
    return np.tanh(1.5 * (body + click))


def snare():
    n = int(0.28 * SR)
    t = np.arange(n) / SR
    noise = bandpass(rng.standard_normal(n), 1200, 7500) * np.exp(-t / 0.075)
    tone = np.sin(2 * np.pi * (190 + 60 * np.exp(-t / 0.02)) * t) * np.exp(-t / 0.05) * 0.5
    crack = sum(np.exp(-np.clip(t - d, 0, None) / 0.008) * (t >= d) for d in (0, 0.009, 0.019)) * 0.3
    return (noise * (1 + crack) + tone) * 0.7


def hat(open_=False):
    n = int((0.2 if open_ else 0.045) * SR)
    t = np.arange(n) / SR
    return highpass(rng.standard_normal(n), 7000, 4) * np.exp(-t / (0.06 if open_ else 0.011))


def tom(f):
    n = int(0.3 * SR)
    t = np.arange(n) / SR
    return np.sin(2 * np.pi * np.cumsum(f * (1 + 0.5 * np.exp(-t / 0.03))) / SR) * np.exp(-t / 0.11)


def bass_note(m, dur):
    """Short, mid-weight pluck. No sub layer; high-passed so it supports rather than leads."""
    n = int(dur * SR)
    x = lowpass(saw(hz(m), n) * 0.8 + np.sign(np.sin(2 * np.pi * hz(m) * np.arange(n) / SR)) * 0.3, 700)
    return highpass(np.tanh(1.2 * x), 55) * env(n, 0.003, 0.09, 0.25, 0.02)


def stab(m, dur, cutoff, voices=5, detune=0.008):
    """Staccato chord voice: detuned saws, fast decay (the driving 'string' pulse)."""
    n = int(dur * SR)
    l = np.zeros(n); r = np.zeros(n)
    for v in range(voices):
        d = (v - (voices - 1) / 2) / ((voices - 1) / 2)
        x = saw(hz(m) * (1 + detune * d), n, phase=rng.random())
        l += x * (0.5 - 0.4 * d); r += x * (0.5 + 0.4 * d)
    return lowpass(l, cutoff) / voices * 2, lowpass(r, cutoff) / voices * 2


def pluck(m, dur=0.2, cutoff=5000):
    n = int(dur * SR)
    x = saw(hz(m), n) + 0.5 * saw(hz(m) * 1.004, n, 0.3)
    return lowpass(x, cutoff) * env(n, 0.002, 0.06, 0.0, 0.02) * 0.6


def brass(m, dur):
    """The lead: a warm, rounded voice (soft saws under a 1.8 kHz low-pass, plus a sine),
    kept mellow so it lifts the full sections without glaring over them."""
    n = int(dur * SR)
    t = np.arange(n) / SR
    ph = np.cumsum(hz(m) * (1 + 0.003 * np.sin(2 * np.pi * 5.2 * t) * np.clip(t / 0.3, 0, 1))) / SR
    x = (2 * (ph % 1) - 1) + 0.7 * (2 * ((ph * 1.005) % 1) - 1)
    y = lowpass(x, 1800) * 0.6 + np.sin(2 * np.pi * ph) * 0.7
    return y * env(n, 0.03, 0.5, 0.7, 0.12) * 0.3


def noise_riser(dur, f0=400, f1=10000):
    n = int(dur * SR)
    t = np.arange(n) / n
    return sweep_lp(rng.standard_normal(n), f0, f1) * t ** 2 * 0.5


def impact(sub=0.5):
    n = int(2.6 * SR)
    t = np.arange(n) / SR
    boom = np.sin(2 * np.pi * np.cumsum(50 + 70 * np.exp(-t / 0.06)) / SR) * np.exp(-t / 0.35) * sub
    crash = bandpass(rng.standard_normal(n), 1500, 7000) * np.exp(-t / 0.55) * 0.3
    return np.tanh(1.4 * boom) + crash


def delay(l, r, time, fb=0.35, mix=0.3):
    d = idx(time)
    ol, or_ = l.copy(), r.copy()
    tl, tr = l.copy(), r.copy()
    for k in range(1, 5):
        tl, tr = np.roll(tr, d) * fb, np.roll(tl, d) * fb
        tl[:d * k] = 0; tr[:d * k] = 0
        ol += tl * mix; or_ += tr * mix
    return ol, or_


def reverb(x, decay=1.8, mix=0.2):
    n = int(decay * SR)
    ir = highpass(rng.standard_normal(n) * np.exp(-np.arange(n) / (decay * SR / 6)), 300)
    wet = signal.fftconvolve(x, ir)[:len(x)]
    return x * (1 - mix) + wet * mix / np.sqrt(n) * 14


# ---------------------------------------------------------------- arrangement
drums, bass, chords, arp, lead, clock, fx = (Track() for _ in range(7))
K, SN, H, HO = kick(), snare(), hat(), hat(True)
kick_times = []
STOP = 34                                               # the bar of silence before "this is the reference."

for bar in range(BARS):
    # two bars were cut after bar 27 (the old 'Measured. Then removed.' segment); the offset keeps
    # the progression under everything after the cut as it was
    root, chord = CHORDS[(bar + (2 if bar >= 27 else 0)) % 4] if not inside(bar, "hook") else HOOK_CHORD
    full = inside(bar, "reveal", "shutter", "extras") or bar in (31, 32)
    groove = inside(bar, "timebase")
    data = inside(bar, "word")                           # the LED-word section: sparse drums, busy bits
    last = bar in (10, 16, 22, 26, 30)                   # last bar of a section

    # --- the second: a 1024 Hz pip on beats 1 and 3 (every second), all the way through
    if bar != STOP:
        level = 0.26 if inside(bar, "logo", "hook") else (0.3 if data or inside(bar, "end") else 0.16)
        for b in (0, 2):
            if (bar, b) != (7, 0):                       # the reveal gets the long pip instead
                clock.add(t_of(bar, b), pip(), level)
    # --- bits as rhythm: blips at the word's octaves on 8ths (bit 13) and 16ths (bit 12)
    if not inside(bar, "end") and bar != STOP and bar >= 2:
        quiet = inside(bar, "logo", "hook")
        for s in range(16):
            if s % 2 == 0:
                clock.add(t_of(bar, s / 4), bit_click(4096), (0.10 if quiet else 0.16) * (1.5 if data else 1), pan=-0.5)
            elif not quiet and (full or data):
                clock.add(t_of(bar, s / 4), bit_click(8192), 0.10 * (1.5 if data else 1), pan=0.5)

    # --- drums
    if full or groove:
        for b in range(4):
            if not (last and b == 3):
                kick_times.append(t_of(bar, b)); drums.add(t_of(bar, b), K, 0.65)
        for b in (1, 3):
            drums.add(t_of(bar, b), SN, 0.55 if full else 0.45)
        for s in range(16):
            if s % 4 == 2:
                drums.add(t_of(bar, s / 4), HO, 0.15 if full else 0.12, pan=0.2)
            elif full or s % 2 == 0:
                drums.add(t_of(bar, s / 4), H, 0.15 if s % 2 == 0 else 0.08, pan=-0.2 if s % 2 else 0.25)
    if data:                                             # one kick per second, snare on the off-seconds
        for b in (0, 2):
            kick_times.append(t_of(bar, b)); drums.add(t_of(bar, b), K, 0.6)
        if bar >= 19:
            for b in (1, 3):
                drums.add(t_of(bar, b), SN, 0.4)
    if inside(bar, "hook") and bar >= 5:                 # a heartbeat under the countdown
        for b in (0, 2):
            drums.add(t_of(bar, b), K, 0.45)
    if last:                                             # tom run down into the next section
        for i, s in enumerate(range(10, 16)):
            drums.add(t_of(bar, s / 4), tom(210 - i * 22), 0.5 + 0.05 * i, pan=-0.5 + i * 0.2)
            drums.add(t_of(bar, s / 4), SN, 0.12 + 0.05 * i)

    # --- bass: short 8th notes, kept low in the mix
    if full or groove:
        for s in range(8):
            if s % 2 == 1 or full:
                bass.add(t_of(bar, s / 2), bass_note(root - 12 if s % 4 else root - 12, BEAT * 0.45), 0.5 if full else 0.4)

    # --- driving staccato chords: 8ths (16ths in the last half bar of full sections)
    if (full or groove or data or bar == 33) and bar != STOP:
        pattern = [0, 0.5, 1, 1.5, 2, 2.5, 3, 3.25, 3.5, 3.75] if full else [0, 0.5, 1, 1.5, 2, 2.5, 3, 3.5]
        if data:
            pattern = [0, 1.5, 2, 3.5] if bar < 19 else [0, 0.5, 1.5, 2, 2.5, 3.5]
        cut = 3400 if full else (2600 if data else 3000)
        for b in pattern:
            accent = 1.0 if b % 1 == 0 else 0.7
            for m in chord:
                l, r = stab(m, BEAT * 0.5, cut)
                e = env(len(l), 0.003, 0.07, 0.12, 0.03)
                chords.add_st(t_of(bar, b), l * e, r * e, 0.2 * accent * (1.0 if full else 0.8))
    # --- a held pad under the quiet parts and the ending
    if inside(bar, "logo", "hook", "end") or data:
        for m in chord:
            l, r = stab(m - 12 if inside(bar, "hook") else m, BAR * 1.02, 1400 if not inside(bar, "end") else 3200, voices=7, detune=0.011)
            e = env(len(l), 0.4, 3.0, 0.8, 0.3)
            chords.add_st(t_of(bar), l * e, r * e, 0.10 if not inside(bar, "end") else 0.16)

    # --- arp: 16ths (bit 12's rate) through the chord
    if (full or groove or data) and bar != STOP:
        seq = [chord[0], chord[2], chord[1], chord[3], chord[2] + 12, chord[1] + 12, chord[3], chord[2]]
        for s in range(16):
            if groove and s % 2:
                continue
            arp.add(t_of(bar, s / 4), pluck(seq[s % 8] + (12 if full and (s // 8) % 2 else 0), cutoff=3600 if full else 3000),
                    0.26 if full else 0.2, pan=0.6 * np.sin(s * 1.3))

    # --- brass hook: a rising four-bar call over the full sections
    if inside(bar, "reveal", "shutter") or bar in (31, 32):
        phrase = [[(0, 64, 1.5), (1.5, 67, 0.5), (2, 72, 2.0)],             # E  G  C   (rising)
                  [(0, 71, 1.5), (1.5, 67, 0.5), (2, 74, 2.0)],             # B  G  D
                  [(0, 72, 1.0), (1, 76, 1.0), (2, 81, 2.0)],               # C  E  A
                  [(0, 77, 1.5), (1.5, 72, 0.5), (2, 69, 1.0), (3, 72, 1.0)]][bar % 4]   # F  C  A  C
        for b, m, d in phrase:
            lead.add(t_of(bar, b), brass(m, d * BEAT), 0.6)

# --- the reveal: the countdown's long pip lands on the drop, as a time signal does
clock.add(t_of(7), pip(0.5), 0.45)
# --- bit cascades into each lift: rate doubles every half bar (2 bars) or quarter bar (1 bar)
for start_bar, bars, gain in ((5, 2, 0.5), (16, 1, 0.3), (21, 1, 0.45), (26, 1, 0.3), (33, 1, 0.5)):
    fx.add(t_of(start_bar), cascade(bars * BAR), gain)
    fx.add(t_of(start_bar), noise_riser(bars * BAR), 0.35)
for bar, sub in ((7, 0.6), (22, 0.4), (23, 0.5), (27, 0.3), (31, 0.5), (35, 0.6)):
    fx.add(t_of(bar), impact(sub), 0.6)
fx.add(t_of(0), impact(0.3), 0.3)
# --- "this is the reference.": silence, then one hit on beat 1 of the stop bar
fx.add(t_of(STOP), impact(0.7), 0.85)
drums.add(t_of(STOP), K, 0.9); drums.add(t_of(STOP), SN, 0.7)
clock.add(t_of(STOP), pip(0.5), 0.4)
# --- ending: the final chord, and the pips keep time until the last one runs long
for m in CHORDS[0][1] + [76]:
    lead.add(t_of(35), brass(m, BAR * 2.2), 0.25)
clock.add(t_of(38, 2), pip(0.5), 0.3)

# ---------------------------------------------------------------- mix
duck = np.ones(N)                       # a light duck on each kick: glue, not pump
for kt in kick_times:
    i = idx(kt); n = int(0.16 * SR)
    shape = 1 - 0.3 * np.exp(-np.arange(n) / (0.05 * SR))
    duck[i:i + n] = np.minimum(duck[i:i + n], shape[:max(0, min(n, N - i))])

arp.l, arp.r = delay(arp.l, arp.r, BEAT * 0.75, 0.4, 0.3)
lead.l, lead.r = delay(lead.l, lead.r, BEAT * 0.5, 0.3, 0.22)
lead.l, lead.r = reverb(lead.l, 2.2, 0.25), reverb(lead.r, 2.3, 0.25)
chords.l, chords.r = reverb(chords.l, 1.6, 0.16), reverb(chords.r, 1.7, 0.16)
clock.l, clock.r = reverb(clock.l, 1.8, 0.22), reverb(clock.r, 1.9, 0.22)
fx.l, fx.r = reverb(fx.l, 2.6, 0.3), reverb(fx.r, 2.7, 0.3)

L = drums.l * 0.7 + (bass.l * 0.6 + chords.l * 1.9 + arp.l * 1.4 + lead.l * 1.1) * duck + clock.l + fx.l * 0.8
R = drums.r * 0.7 + (bass.r * 0.6 + chords.r * 1.9 + arp.r * 1.4 + lead.r * 1.1) * duck + clock.r + fx.r * 0.8
mix = highpass(np.stack([L, R]), 35).T
mix = np.tanh(mix * 1.1)
fade = np.ones(N); tail = idx(t_of(38)); fade[tail:] = np.linspace(1, 0, N - tail) ** 1.5
mix *= fade[:, None]
mix /= np.max(np.abs(mix)) / 0.94

out = pathlib.Path(__file__).parent / "build"
out.mkdir(exist_ok=True)
wavfile.write(out / "music.wav", SR, (mix * 32767).astype(np.int16))
(out / "timeline.json").write_text(json.dumps(dict(bpm=BPM, bar_s=BAR, sections={k: [t_of(a), t_of(b)] for k, (a, b) in SECTIONS.items()}), indent=1))
print(f"{N / SR:.1f} s, peak {np.max(np.abs(mix)):.2f}, rms {20 * np.log10(np.sqrt(np.mean(mix ** 2))):.1f} dBFS")
lo = lowpass(mix.T, 120, 4).T
for k, (a, b) in SECTIONS.items():
    seg, sl = mix[idx(t_of(a)):idx(t_of(b))], lo[idx(t_of(a)):idx(t_of(b))]
    r, rl = np.sqrt(np.mean(seg ** 2)) + 1e-9, np.sqrt(np.mean(sl ** 2)) + 1e-9
    print(f"  {k:9s} bars {a:2d}-{b:2d}  {t_of(a):5.1f}-{t_of(b):5.1f} s  rms {20 * np.log10(r):6.1f} dB   below 120 Hz: {20 * np.log10(rl / r):5.1f} dB rel")
