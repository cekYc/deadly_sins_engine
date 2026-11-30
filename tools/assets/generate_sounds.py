#!/usr/bin/env python3
"""Project M ses üreticisi — tüm efektleri ve müziği sıfırdan sentezler.

Kullanım (depo kökünden):
    python3 tools/assets/generate_sounds.py

Gereksinimler: Python 3.10+, numpy, ffmpeg (libvorbis ile).
Çıktılar (sounds/):
    break_1..3, place_1..3, step_1..4, splash_1..2, eat_1..2   oyun efektleri
    mech_start, crusher, saw, pump, generator, lamp            otomasyon efektleri
    music.ogg                                                  döngüye uygun ortam müziği
Her efekt birkaç varyasyonla üretilir; oyun her çalışta rastgele birini ve hafif
farklı perde/ses seviyesi seçer (tekrar eden ses yorgunluğu olmaz).
"""

import os
import shutil
import subprocess
import sys
import tempfile
import wave

import numpy as np

SR = 44100
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
OUT_DIR = os.path.join(ROOT, "sounds")


# ----------------------------------------------------------------------------
#  Temel DSP yardımcıları
# ----------------------------------------------------------------------------

def t_axis(dur):
    return np.arange(int(dur * SR)) / SR


def env_exp(n, attack, decay):
    """Hızlı yükselme + üstel sönüm zarfı (saniye cinsinden)."""
    t = np.arange(n) / SR
    a = np.clip(t / max(attack, 1e-5), 0, 1)
    return a * np.exp(-np.maximum(t - attack, 0) / max(decay, 1e-5))


def onepole_lp(x, cutoff):
    """Tek kutuplu alçak geçiren (kesim Hz, dizi ya da skaler)."""
    cutoff = np.broadcast_to(np.asarray(cutoff, dtype=np.float64), x.shape)
    a = np.exp(-2 * np.pi * cutoff / SR)
    y = np.empty_like(x)
    acc = 0.0
    for i in range(len(x)):
        acc = (1 - a[i]) * x[i] + a[i] * acc
        y[i] = acc
    return y


def biquad(x, kind, f0, q=0.707, gain_db=0.0):
    """RBJ biquad filtre (sabit katsayılı)."""
    w0 = 2 * np.pi * f0 / SR
    alpha = np.sin(w0) / (2 * q)
    cw = np.cos(w0)
    if kind == "lp":
        b = [(1 - cw) / 2, 1 - cw, (1 - cw) / 2]
        a = [1 + alpha, -2 * cw, 1 - alpha]
    elif kind == "hp":
        b = [(1 + cw) / 2, -(1 + cw), (1 + cw) / 2]
        a = [1 + alpha, -2 * cw, 1 - alpha]
    elif kind == "bp":
        b = [alpha, 0, -alpha]
        a = [1 + alpha, -2 * cw, 1 - alpha]
    else:
        raise ValueError(kind)
    b = np.array(b) / a[0]
    a = np.array(a) / a[0]
    y = np.zeros_like(x)
    x1 = x2 = y1 = y2 = 0.0
    for i in range(len(x)):
        xi = x[i]
        yi = b[0] * xi + b[1] * x1 + b[2] * x2 - a[1] * y1 - a[2] * y2
        x2, x1 = x1, xi
        y2, y1 = y1, yi
        y[i] = yi
    return y


def fft_filter(x, lo=None, hi=None):
    """Hızlı FFT tabanlı bant filtresi (uzun sinyaller için)."""
    n = len(x)
    X = np.fft.rfft(x)
    f = np.fft.rfftfreq(n, 1 / SR)
    g = np.ones_like(f)
    if lo is not None:
        g *= 1 / (1 + (lo / np.maximum(f, 1e-3)) ** 4)
    if hi is not None:
        g *= 1 / (1 + (f / hi) ** 4)
    return np.fft.irfft(X * g, n)


def noise(n, rng):
    return rng.uniform(-1, 1, n)


def place(buf, sig, at):
    i = int(at * SR)
    end = min(len(buf), i + len(sig))
    buf[i:end] += sig[: end - i]


def ping(freq, dur, decay, rng=None, detune=0.0):
    t = t_axis(dur)
    f = freq * (1 + detune)
    return np.sin(2 * np.pi * f * t + (rng.random() * 6.28 if rng is not None else 0)) * np.exp(-t / decay)


def normalize(x, peak_db=-3.0):
    peak = np.max(np.abs(x)) + 1e-9
    return x / peak * (10 ** (peak_db / 20))


def fade(x, fin=0.002, fout=0.02):
    n = len(x)
    a = int(fin * SR)
    b = int(fout * SR)
    if a > 0:
        x[:a] *= np.linspace(0, 1, a)
    if b > 0:
        x[n - b:] *= np.linspace(1, 0, b)
    return x


def write_ogg(path, data, quality=5):
    """data: (n,) mono ya da (n, 2) stereo, [-1, 1]."""
    data = np.clip(data, -1, 1)
    channels = 1 if data.ndim == 1 else data.shape[1]
    pcm = (data * 32767).astype("<i2")
    with tempfile.TemporaryDirectory() as tmp:
        wav_path = os.path.join(tmp, "x.wav")
        with wave.open(wav_path, "wb") as w:
            w.setnchannels(channels)
            w.setsampwidth(2)
            w.setframerate(SR)
            w.writeframes(pcm.tobytes())
        subprocess.run(
            ["ffmpeg", "-y", "-loglevel", "error", "-i", wav_path, "-c:a", "libvorbis",
             "-q:a", str(quality), "-map_metadata", "-1", "-fflags", "+bitexact",
             "-flags:a", "+bitexact", path],
            check=True,
        )


# ============================================================================
#  OYUN EFEKTLERİ
# ============================================================================

def sfx_break(seed):
    """Blok kırma: kısa çatırtı + dökülen parçacık taneleri + gövde gümbürtüsü."""
    rng = np.random.default_rng(seed)
    dur = 0.42
    n = int(dur * SR)
    out = np.zeros(n)
    # ilk çatlama: geniş bantlı kısa patlama
    crack = noise(int(0.03 * SR), rng) * env_exp(int(0.03 * SR), 0.0005, 0.008)
    crack = biquad(crack, "bp", 1800 + rng.random() * 900, q=0.8)
    place(out, crack * 1.4, 0.0)
    # gövde: düşen perdeli kısa düşük ton
    t = t_axis(0.16)
    f = 115 + rng.random() * 30
    body = np.sin(2 * np.pi * (f * t - 25 * t * t)) * np.exp(-t / 0.045)
    place(out, body * 0.9, 0.002)
    # parçacık taneleri (granüler çakıl)
    for k in range(26):
        at = 0.01 + (rng.random() ** 1.6) * 0.3
        g = ping(700 + rng.random() * 2300, 0.04, 0.006 + rng.random() * 0.01, rng)
        g += noise(len(g), rng) * np.exp(-np.arange(len(g)) / SR / 0.004) * 0.5
        place(out, g * (0.25 + rng.random() * 0.35) * np.exp(-at / 0.15), at)
    out = biquad(biquad(out, "hp", 70), "lp", 7000)
    return fade(normalize(out, -2.0), 0.0005, 0.04)


def sfx_place(seed):
    """Blok koyma: tok, kısa 'tak' — düşük gövde + yumuşak tıklama + ahşap rezonansı."""
    rng = np.random.default_rng(seed)
    dur = 0.22
    n = int(dur * SR)
    out = np.zeros(n)
    t = t_axis(0.12)
    f0 = 170 + rng.random() * 50
    thump = np.sin(2 * np.pi * (f0 * t - 120 * t * t)) * np.exp(-t / 0.03)
    place(out, thump, 0.0)
    click = noise(int(0.008 * SR), rng) * env_exp(int(0.008 * SR), 0.0003, 0.0018)
    place(out, biquad(click, "bp", 3200, q=0.7) * 0.8, 0.0)
    knock = noise(int(0.09 * SR), rng) * env_exp(int(0.09 * SR), 0.0005, 0.02)
    place(out, biquad(knock, "bp", 520 + rng.random() * 160, q=3.0) * 1.6, 0.001)
    return fade(normalize(out, -3.0), 0.0005, 0.03)


def sfx_step(seed):
    """Ayak sesi: topuk + taban çıtırtısı (yumuşak, alçak geçirilmiş)."""
    rng = np.random.default_rng(seed)
    dur = 0.24
    n = int(dur * SR)
    out = np.zeros(n)
    for k, (at, amp) in enumerate(((0.0, 1.0), (0.035 + rng.random() * 0.02, 0.7))):
        m = int(0.12 * SR)
        g = noise(m, rng) * env_exp(m, 0.002, 0.03 + rng.random() * 0.015)
        g = biquad(g, "lp", 1400 + rng.random() * 600, q=0.6)
        crunch = noise(m, rng) * env_exp(m, 0.001, 0.012) * (rng.random(m) > 0.7)
        g += biquad(crunch, "bp", 2600, q=1.0) * 0.35
        t = np.arange(m) / SR
        g += np.sin(2 * np.pi * 75 * t) * np.exp(-t / 0.025) * 0.5
        place(out, g * amp, at)
    out = biquad(out, "hp", 50)
    return fade(normalize(out, -6.0), 0.0005, 0.04)


def sfx_splash(seed):
    """Su sıçraması: süpüren bant geçiren gürültü + yükselen kabarcıklar."""
    rng = np.random.default_rng(seed)
    dur = 1.0
    n = int(dur * SR)
    t = np.arange(n) / SR
    burst = noise(n, rng) * env_exp(n, 0.004, 0.16)
    # parlak başlangıçtan boğuk kuyruğa
    cutoff = 3800 * np.exp(-t / 0.15) + 500
    out = onepole_lp(burst, cutoff) * 1.4
    out += biquad(noise(n, rng) * env_exp(n, 0.001, 0.05), "bp", 1800, q=0.7) * 0.35
    # suya giriş "plop"u: düşen perdeli kısa gövde
    pt = t_axis(0.18)
    place(out, np.sin(2 * np.pi * (210 * pt - 260 * pt * pt)) * np.exp(-pt / 0.05) * 0.8, 0.0)
    for k in range(18):
        at = 0.05 + rng.random() * 0.6
        bd = 0.02 + rng.random() * 0.03
        bt = t_axis(bd)
        f0 = 350 + rng.random() * 700
        chirp = np.sin(2 * np.pi * (f0 * bt + f0 * 2.5 * bt * bt / bd)) * np.sin(np.pi * bt / bd)
        place(out, chirp * (0.15 + rng.random() * 0.2) * np.exp(-at / 0.35), at)
    out = biquad(biquad(out, "hp", 90), "lp", 6500)
    return fade(normalize(out, -3.0), 0.002, 0.15)


def sfx_eat(seed):
    """Yeme: üç çıtır ısırık (ağız rezonansıyla) + kısa yutkunma."""
    rng = np.random.default_rng(seed)
    dur = 0.9
    n = int(dur * SR)
    out = np.zeros(n)
    for k in range(3):
        at = k * (0.17 + rng.random() * 0.03)
        m = int(0.12 * SR)
        g = noise(m, rng) * env_exp(m, 0.003, 0.03)
        g = g * (rng.random(m) > 0.45)  # çıtırtı
        bite = biquad(g, "bp", 2200 + rng.random() * 1500, q=0.9) + biquad(g, "bp", 750, q=4.0) * 0.8
        place(out, bite * (1.0 - k * 0.12), at)
    t = t_axis(0.16)
    gulp = np.sin(2 * np.pi * (240 * t - 300 * t * t)) * np.sin(np.pi * t / 0.16) * 0.5
    place(out, gulp, 0.62)
    out = biquad(biquad(out, "hp", 120), "lp", 7000)
    return fade(normalize(out, -4.0), 0.001, 0.05)


# ============================================================================
#  OTOMASYON EFEKTLERİ
# ============================================================================

def saw_wave(freq_t, t):
    """Bant sınırlı testere dişi (ilk 12 harmonik)."""
    phase = 2 * np.pi * np.cumsum(freq_t) / SR
    out = np.zeros_like(t)
    for h in range(1, 13):
        out += np.sin(h * phase) / h
    return out


def sfx_mech_start(seed=1):
    rng = np.random.default_rng(seed)
    t = t_axis(0.5)
    freq = 55 + 60 * (1 - np.exp(-t / 0.15))
    whir = saw_wave(freq, t) * 0.4
    whir = onepole_lp(whir, 900)
    out = whir * env_exp(len(t), 0.06, 0.35)
    for k in range(12):
        at = 0.02 + k * 0.035
        click = noise(int(0.01 * SR), rng) * env_exp(int(0.01 * SR), 0.0002, 0.002)
        place(out, biquad(click, "bp", 2500, q=2) * 0.5, at)
    return fade(normalize(out, -6.0), 0.003, 0.08)


def sfx_crusher(seed=2):
    rng = np.random.default_rng(seed)
    n = int(0.45 * SR)
    t = np.arange(n) / SR
    rumble = onepole_lp(noise(n, rng), 260) * env_exp(n, 0.01, 0.2) * 2.5
    out = rumble
    for k in range(30):
        at = rng.random() * 0.32
        g = noise(int(0.02 * SR), rng) * env_exp(int(0.02 * SR), 0.0005, 0.004)
        place(out, biquad(g, "bp", 600 + rng.random() * 1800, q=1.5) * 0.6, at)
    out += np.sin(2 * np.pi * 48 * t) * env_exp(n, 0.005, 0.12) * 0.6
    return fade(normalize(out, -4.0), 0.002, 0.06)


def sfx_saw(seed=3):
    rng = np.random.default_rng(seed)
    t = t_axis(0.5)
    freq = 170 + 40 * np.sin(2 * np.pi * 3 * t) * 0.2 + 30 * (1 - np.exp(-t / 0.1))
    buzz = saw_wave(freq, t)
    hiss = biquad(biquad(noise(len(t), rng), "hp", 3000), "lp", 7000) * 0.1
    out = (onepole_lp(buzz, 2500) * 0.35 + hiss) * env_exp(len(t), 0.03, 0.4)
    return fade(normalize(out, -7.0), 0.003, 0.08)


def sfx_pump(seed=4):
    rng = np.random.default_rng(seed)
    n = int(0.4 * SR)
    t = np.arange(n) / SR
    thump = np.sin(2 * np.pi * (95 * t - 40 * t * t)) * np.exp(-t / 0.06)
    whoosh = onepole_lp(noise(n, rng), 900 + 1500 * np.exp(-t / 0.1)) * np.sin(np.pi * np.clip(t / 0.35, 0, 1)) * 0.6
    out = thump + whoosh
    return fade(normalize(out, -5.0), 0.002, 0.06)


def sfx_generator(seed=5):
    rng = np.random.default_rng(seed)
    t = t_axis(0.55)
    amp = 1 - np.exp(-t / 0.12)
    hum = (np.sin(2 * np.pi * 100 * t) + 0.5 * np.sin(2 * np.pi * 200 * t) + 0.2 * np.sin(2 * np.pi * 300 * t)) * amp
    crackle = biquad(noise(len(t), rng) * (rng.random(len(t)) > 0.996), "bp", 2600, q=0.8) * 0.45
    out = (hum * 0.5 + crackle) * np.exp(-np.maximum(t - 0.3, 0) / 0.12)
    out = biquad(out, "lp", 5000)
    return fade(normalize(out, -7.0), 0.004, 0.08)


def sfx_lamp(seed=6):
    rng = np.random.default_rng(seed)
    out = np.zeros(int(0.16 * SR))
    click = noise(int(0.006 * SR), rng) * env_exp(int(0.006 * SR), 0.0002, 0.0015)
    place(out, biquad(click, "bp", 3000, q=1.2), 0.0)
    place(out, ping(2350, 0.14, 0.035) * 0.35, 0.004)
    place(out, ping(3520, 0.1, 0.02) * 0.15, 0.004)
    return fade(normalize(out, -9.0), 0.0005, 0.03)


# ============================================================================
#  MÜZİK: döngüye uygun ortam (ambient) parçası
# ============================================================================

def midi(m):
    return 440.0 * 2 ** ((m - 69) / 12)


def karplus(freq, dur, rng, decay=0.996, bright=0.5):
    """Karplus-Strong telli çalgı (yumuşak arp), periyot periyot vektörel."""
    n = int(dur * SR)
    period = max(2, int(SR / freq))
    buf = rng.uniform(-1, 1, period)
    # parlaklık: başlangıç gürültüsünü yumuşat
    for _ in range(int((1 - bright) * 4)):
        buf = 0.5 * (buf + np.roll(buf, 1))
    reps = n // period + 1
    out = np.empty(reps * period)
    for r in range(reps):
        out[r * period:(r + 1) * period] = buf
        buf = decay * 0.5 * (buf + np.roll(buf, -1))
    return out[:n]


def reverb_ir(seconds, rng, decay):
    n = int(seconds * SR)
    t = np.arange(n) / SR
    ir = np.zeros((n, 2))
    for ch in range(2):
        tail = rng.normal(0, 1, n) * np.exp(-t / decay)
        tail = fft_filter(tail, lo=150, hi=6000 if ch == 0 else 5600)
        ir[:, ch] = tail
    ir[: int(0.012 * SR)] *= np.linspace(0, 1, int(0.012 * SR))[:, None]
    return ir / np.sqrt(np.sum(ir ** 2, axis=0))


def convolve_fft(x, h):
    n = len(x) + len(h) - 1
    size = 1 << (n - 1).bit_length()
    return np.fft.irfft(np.fft.rfft(x, size) * np.fft.rfft(h, size), size)[:n]


def music(seed=2026):
    rng = np.random.default_rng(seed)
    bpm = 72
    beat = 60 / bpm
    bar = beat * 4
    # Re majör / Si minör modal ilerleme (her akor 2 ölçü): A bölümü + B bölümü
    chords = [
        # A — sakin, açık
        [50, 57, 62, 64, 66, 69],  # Dmaj9 (D A D E F# A)
        [47, 54, 59, 62, 66, 69],  # Bm7/9
        [43, 50, 55, 59, 62, 66],  # Gmaj7
        [45, 52, 57, 61, 64, 66],  # A6
        [50, 57, 62, 64, 66, 69],  # Dmaj9
        [42, 49, 54, 57, 61, 64],  # F#m7
        [43, 50, 55, 59, 62, 67],  # Gmaj7(add)
        [45, 52, 57, 59, 64, 69],  # Asus2
        # B — biraz daha hüzünlü, sonra aydınlanan
        [47, 54, 59, 61, 62, 66],  # Bm(add9)
        [43, 50, 55, 57, 59, 62],  # G6/9
        [40, 47, 52, 55, 59, 62],  # Em9
        [45, 52, 57, 61, 64, 69],  # A
        [47, 54, 59, 62, 64, 66],  # Bm11
        [43, 50, 55, 59, 64, 66],  # Gmaj9
        [45, 52, 57, 59, 62, 64],  # Asus4
        [45, 52, 57, 61, 64, 66],  # A6 → başa (Dmaj9) yumuşak dönüş
    ]
    bars_per_chord = 2
    loop_len = len(chords) * bars_per_chord * bar  # 16 akor x 2 ölçü ≈ 106.7 sn
    total = loop_len + 10.0  # kuyruk döngünün başına sarılacak
    n = int(total * SR)
    t = np.arange(n) / SR
    left = np.zeros(n)
    right = np.zeros(n)

    # --- PAD: hafif kaydırılmış (detune) sinüs/üçgen katmanları, yavaş zarflar
    seg = bars_per_chord * bar
    for ci, chord in enumerate(chords):
        start = ci * seg
        dur = seg + 3.0
        m = int(dur * SR)
        tt = np.arange(m) / SR
        envp = np.clip(tt / 2.2, 0, 1) * np.clip((dur - tt) / 3.0, 0, 1)
        envp = envp ** 1.5
        for k, note in enumerate(chord[1:]):
            f = midi(note)
            for det, pan in ((-0.004, 0.25), (0.0, 0.5), (0.0045, 0.75)):
                ph = rng.random() * 6.28
                vib = 1 + 0.0015 * np.sin(2 * np.pi * (0.2 + rng.random() * 0.2) * tt)
                s = np.sin(2 * np.pi * f * (1 + det) * tt * vib + ph)
                s += 0.18 * np.sin(2 * np.pi * 2 * f * (1 + det) * tt + ph * 1.3)
                s *= envp * 0.035
                i0 = int(start * SR)
                i1 = min(n, i0 + m)
                left[i0:i1] += s[: i1 - i0] * (1 - pan)
                right[i0:i1] += s[: i1 - i0] * pan
        # bas: kök nota, yumuşak sinüs
        f = midi(chord[0] - 12 if chord[0] > 45 else chord[0])
        bass = np.sin(2 * np.pi * f * tt) * envp * 0.11
        bass += np.sin(2 * np.pi * 2 * f * tt) * envp * 0.02
        i0 = int(start * SR)
        i1 = min(n, i0 + m)
        left[i0:i1] += bass[: i1 - i0]
        right[i0:i1] += bass[: i1 - i0]

    # --- ARP: Karplus-Strong telli, akor seslerinden yumuşak motif
    pattern = [0, 2, 3, 4, 3, 2, 5, 4]
    eighth = beat / 2
    total_eighths = int(loop_len / eighth)
    for e in range(total_eighths):
        ci = int((e * eighth) // seg) % len(chords)
        chord = chords[ci]
        if rng.random() < 0.28:
            continue  # nefes payı
        note = chord[pattern[e % len(pattern)] % len(chord)] + 12
        at = e * eighth + rng.normal(0, 0.008)
        vel = 0.06 + rng.random() * 0.04
        if e % 8 == 0:
            vel *= 1.3
        pl = karplus(midi(note), 2.2, rng, decay=0.9965, bright=0.35) * vel
        pan = 0.3 + 0.4 * rng.random()
        i0 = max(0, int(at * SR))
        i1 = min(n, i0 + len(pl))
        left[i0:i1] += pl[: i1 - i0] * (1 - pan)
        right[i0:i1] += pl[: i1 - i0] * pan

    # --- Yüksek "parıltı" notaları (seyrek, uzun)
    for k in range(int(loop_len / (bar * 1.5))):
        at = k * bar * 1.5 + rng.random() * bar
        ci = int(at // seg) % len(chords)
        note = chords[ci][rng.integers(2, len(chords[ci]))] + 24
        d = 3.0
        tt = t_axis(d)
        s = np.sin(2 * np.pi * midi(note) * tt) * np.exp(-tt / 1.1) * np.clip(tt / 0.02, 0, 1) * 0.025
        pan = rng.random()
        i0 = int(at * SR)
        i1 = min(n, i0 + len(s))
        left[i0:i1] += s[: i1 - i0] * (1 - pan)
        right[i0:i1] += s[: i1 - i0] * pan

    # --- Yankı (FFT evrişimli sentetik oda) + kuru/ıslak karışım
    ir = reverb_ir(4.0, rng, 1.25)
    wet_l = convolve_fft(left, ir[:, 0])[:n]
    wet_r = convolve_fft(right, ir[:, 1])[:n]
    mix_l = left * 0.62 + wet_l * 0.55
    mix_r = right * 0.62 + wet_r * 0.55

    # --- Döngü: döngü sonrasındaki kuyruğu başa ekle → kesintisiz tekrar
    L = int(loop_len * SR)
    out = np.stack([mix_l[:L].copy(), mix_r[:L].copy()], axis=1)
    tail = np.stack([mix_l[L:], mix_r[L:]], axis=1)
    out[: len(tail)] += tail
    out = np.stack([fft_filter(out[:, 0], lo=35), fft_filter(out[:, 1], lo=35)], axis=1)
    peak = np.max(np.abs(out)) + 1e-9
    return out / peak * (10 ** (-5.0 / 20))


# ============================================================================

def main():
    if shutil.which("ffmpeg") is None:
        raise SystemExit("ffmpeg bulunamadı (libvorbis destekli ffmpeg gerekli).")
    os.makedirs(OUT_DIR, exist_ok=True)
    jobs = []
    jobs += [(f"break_{k + 1}.ogg", sfx_break, 1000 + k) for k in range(3)]
    jobs += [(f"place_{k + 1}.ogg", sfx_place, 2000 + k) for k in range(3)]
    jobs += [(f"step_{k + 1}.ogg", sfx_step, 3000 + k) for k in range(4)]
    jobs += [(f"splash_{k + 1}.ogg", sfx_splash, 4000 + k) for k in range(2)]
    jobs += [(f"eat_{k + 1}.ogg", sfx_eat, 5000 + k) for k in range(2)]
    jobs += [
        ("mech_start.ogg", sfx_mech_start, 1),
        ("crusher.ogg", sfx_crusher, 2),
        ("saw.ogg", sfx_saw, 3),
        ("pump.ogg", sfx_pump, 4),
        ("generator.ogg", sfx_generator, 5),
        ("lamp.ogg", sfx_lamp, 6),
    ]
    for name, fn, seed in jobs:
        write_ogg(os.path.join(OUT_DIR, name), fn(seed), quality=5)
        print("  ", name)
    if "--no-music" not in sys.argv:
        print("   music.ogg (sentezleniyor, biraz sürebilir)...")
        write_ogg(os.path.join(OUT_DIR, "music.ogg"), music(), quality=4)
    print("Sesler sounds/ klasörüne yazıldı.")


if __name__ == "__main__":
    main()
