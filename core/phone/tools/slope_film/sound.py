"""Музыка облёта. Каждая дуга - нота: носки выше, пятки ниже; на скорости мелодия забирается вверх, а сам кант шуршит с той стороны, куда завалился."""
import json
import wave
from pathlib import Path

import numpy as np
from scipy.signal import butter, fftconvolve, sosfilt

RATE = 44_100
BEAT = 0.5                      # 120 ударов в минуту
STEP = BEAT / 4
BAR = BEAT * 4
#: Ля минор, фа, до, соль: бас и пять нот, по которым ходит мелодия.
CHORDS = [(45, [57, 60, 64, 67, 71]), (41, [57, 60, 65, 67, 72]), (48, [55, 60, 64, 67, 74]), (43, [55, 59, 62, 67, 74])]


def hertz(note):
    return 440.0 * 2 ** ((note - 69) / 12)


def decay(seconds, constant):
    t = np.arange(int(seconds * RATE)) / RATE
    return t, np.exp(-t / constant)


def band(sound, low, high, order=2):
    return sosfilt(butter(order, [low, high], "bandpass", fs=RATE, output="sos"), sound)


def pluck(note, lasts, bright):
    """Звонкая нота: колокольчик с деревянным щелчком."""
    t, fall = decay(min(1.4, 0.4 + lasts), 0.085 + lasts * 0.12)
    f = hertz(note)
    body = np.sin(2 * np.pi * f * t + bright * np.exp(-t / 0.055) * np.sin(2 * np.pi * f * 2.0 * t))
    shine = 0.34 * np.sin(2 * np.pi * f * 2.003 * t) * np.exp(-t / 0.10) + 0.16 * np.sin(2 * np.pi * f * 4.01 * t) * np.exp(-t / 0.045)
    return (body + shine) * fall * np.minimum(1, t / 0.003)


class Mix:
    """Дорожки ролика и всё, что по ним раскладывается."""

    def __init__(self, story) -> None:
        self.story, self.runs = story, story["runs"]
        self.total = story["total"] + 1.5
        self.length = int(self.total * RATE)
        self.rng = np.random.default_rng(7)
        self.melody, self.carve, self.drums, self.bass, self.pads = (np.zeros((self.length, 2)) for _ in range(5))
        times, speeds, paces = [0.0], [0.0], [22.0]
        for run in self.runs:
            clock = run["begin"] + np.arange(len(run["ride"])) / 30
            times += [run["begin"] - 0.01, *clock, clock[-1] + 0.05]
            speeds += [0.0, *run["speed"], 0.0]
            paces += [22.0, *(run["pace"] if run["slowed"] else [22.0] * len(run["pace"])), 22.0]
        at = np.arange(self.length) / RATE
        self.speed = np.interp(at, times, speeds)
        kernel = np.hanning(int(0.25 * RATE))
        self.slow = fftconvolve(np.clip((19 - np.interp(at, times, paces)) / 9, 0, 1), kernel / kernel.sum(), "same")

    def put(self, track, sound, moment, gain=1.0, side=0.0):
        """Положить звук в дорожку; side: -1 слева, +1 справа."""
        start = int(moment * RATE)
        if not 0 <= start < self.length:
            return
        sound = sound[:self.length - start]
        angle = (side + 1) * np.pi / 4
        track[start:start + len(sound), 0] += sound * gain * np.cos(angle) * 1.414
        track[start:start + len(sound), 1] += sound * gain * np.sin(angle) * 1.414

    def now(self, line, moment):
        return line[min(self.length - 1, max(0, int(moment * RATE)))]

    def run_at(self, moment):
        return next((run for run in self.runs if run["begin"] <= moment < run["begin"] + run["lasts"]), None)

    def noise(self, count):
        return self.rng.normal(size=count)

    def turns(self) -> None:
        """Ноты дуг - на ближайшую шестнадцатую, и шорох канта."""
        taken = set()
        for order, row in enumerate(sorted(self.story["notes"], key=lambda row: row["video"])):
            slot = int(round(row["video"] / STEP))
            while slot in taken and slot * STEP - row["video"] < 0.13:
                slot += 1
            taken.add(slot)
            moment, tones = slot * STEP, CHORDS[int(slot * STEP / BAR) % 4][1]
            level = float(np.clip(row["speed"] / 55, 0, 1))
            climb = [0, 1, 2, 3, 4, 3, 2, 1][(order + slot // 32) % 8]
            note = tones[0 if row["lasts"] > 3.5 else climb] + (0 if row["heels"] else 12) + (12 if level > 0.62 and climb >= 3 and not row["heels"] else 0)
            strong = (1.0 if slot % 8 in (0, 3, 6) else 0.52) * (0.62 + 0.38 * level) * (1.15 if row["lasts"] > 3.5 else 1.0)
            side = -1 if row["left"] else 1
            self.put(self.melody, pluck(note, np.clip(row["lasts"] / 5, 0.15, 1.3), 1.1 + 1.6 * level), moment, 0.20 * strong, 0.45 * side)
            slow = self.now(self.slow, moment)
            width = float(np.clip(row["lasts"] / 11, 0.10, 0.75)) * (1 + 1.3 * slow)
            t = np.arange(int(width * RATE)) / RATE
            hiss = band(self.noise(len(t)), 1500 + 2600 * level, 6200 + 5200 * level) * np.sin(np.pi * np.minimum(1, t / width)) ** 1.4
            self.put(self.carve, hiss, moment - width * 0.25, (0.05 + 0.17 * level) * (1 + 0.6 * slow), 0.75 * side)
            if row["hard"]:                                   # жёсткий вход - с хрустом
                t, fall = decay(0.07, 0.018)
                self.put(self.carve, band(self.noise(len(t)), 500, 3200) * fall, moment, 0.16 + 0.12 * level, 0.6 * side)

    def wind(self) -> None:
        times = np.arange(0, self.total + 1, 0.4)
        gust = np.interp(np.arange(self.length) / RATE, times, self.rng.uniform(0.6, 1.0, len(times)))
        wind = band(self.noise(self.length), 240, 1500, 1) * gust * np.clip(self.speed / 55, 0.05, 1) ** 1.3 * (1 + 0.5 * self.slow) * 0.13
        self.carve += np.column_stack([wind, np.roll(wind, 700)])

    def beat(self) -> None:
        """Бочка, хлопок, тарелки и бас: тем громче, чем быстрее едет; на замедлении молчат."""
        t, fall = decay(0.42, 0.115)
        kick = np.sin(2 * np.pi * np.cumsum(47 + 108 * np.exp(-t / 0.028)) / RATE) * fall + 0.1 * np.exp(-t / 0.003) * self.noise(len(t))
        t, fall = decay(0.30, 0.055)
        clap = band(self.noise(len(t)), 900, 5200) * fall
        for late in (0.010, 0.021):
            clap[int(late * RATE):] += 0.7 * clap[:-int(late * RATE)]
        for number in range(int(self.total / STEP)):
            moment = number * STEP
            run = self.run_at(moment)
            if run is None:
                continue
            slow = self.now(self.slow, moment)
            push = float(np.clip(self.now(self.speed, moment) / 30, 0.25, 1)) * (1 - 0.92 * slow)
            early = moment < run["begin"] + BAR               # первый такт спуска - без бочки, только набираем
            if number % 2 == 0 or self.now(self.speed, moment) > 33:
                t, fall = decay(0.05 if number % 4 else 0.03, 0.012)
                self.put(self.drums, band(self.noise(len(t)), 6500, 15000) * fall, moment, (0.055 if number % 4 == 2 else 0.028) * push, 0.25)
            if early:
                continue
            if number % 4 == 0:
                self.put(self.drums, kick, moment, 0.62 * (0.55 + 0.45 * push) * (1 - 0.85 * slow))
            if number % 8 == 4:
                self.put(self.drums, clap, moment, 0.17 * push, 0.05)
            if number % 2 == 0:
                t, fall = decay(0.26, 0.15)
                f = hertz(CHORDS[int(moment / BAR) % 4][0] - 12 + (12 if number % 8 == 6 else 0))
                tone = np.sin(2 * np.pi * f * t) + 0.42 * np.sin(4 * np.pi * f * t) * np.exp(-t / 0.08) + 0.16 * np.sin(6 * np.pi * f * t) * np.exp(-t / 0.05)
                self.put(self.bass, tone * fall * np.minimum(1, t / 0.006), moment, 0.30 * (0.5 + 0.5 * push) * (0.55 if number % 4 == 0 else 1.0))

    def chords(self) -> None:
        """Подклад: под спуском тихо, на подъёме и в конце громче; последний аккорд - до мажор, домой."""
        for number in range(int(np.ceil(self.total / BAR))):
            moment = number * BAR
            last = moment >= self.story["outro"] + BAR
            if moment > self.story["outro"] + BAR * 1.5:
                break
            root, tones = CHORDS[2] if last else CHORDS[number % 4]
            lasts = 3.2 if last else BAR * 1.25
            t = np.arange(int(lasts * RATE)) / RATE
            shape = np.minimum(1, t / 0.35) * np.minimum(1, (lasts - t) / 0.45)
            for voice, tone in enumerate([root + 12] + tones):
                for wide, side in ((-0.0025, -0.8), (0.0025, 0.8)):
                    line = sum(np.sin(2 * np.pi * hertz(tone) * (1 + wide) * harmonic * t + voice) / harmonic ** 1.7 for harmonic in (1, 2, 3, 4))
                    self.put(self.pads, line * shape, moment, 0.024 if self.run_at(moment + 0.1) else 0.050, side)
        for step, tone in enumerate([60, 64, 67, 72, 76, 79, 84]):
            self.put(self.melody, pluck(tone, 1.3, 1.4), self.story["outro"] + BAR + step * STEP, 0.17, (step - 3) / 5)

    def impact(self, moment, gain) -> None:
        t, fall = decay(2.2, 0.55)
        self.put(self.drums, np.sin(2 * np.pi * np.cumsum(38 + 60 * np.exp(-t / 0.06)) / RATE) * fall, moment, gain)
        self.put(self.pads, band(self.noise(len(t)), 900, 9000) * np.exp(-t / 0.35), moment, gain * 0.16)

    def turnings(self) -> None:
        """Нарастание перед каждым спуском, удар на старте и на самом быстром месте."""
        t = np.arange(int(BAR * RATE)) / RATE
        share = t / BAR
        for run in self.runs:
            noise = self.noise(len(t))
            self.put(self.pads, (band(noise, 300, 1400) * (1 - share) + band(noise, 2500, 9000) * share) * share ** 2.2, run["begin"] - BAR, 0.20, -0.2)
            self.put(self.pads, np.sin(2 * np.pi * np.cumsum(hertz(57) * 2 ** (share * 2)) / RATE) * share ** 2, run["begin"] - BAR, 0.10, 0.2)
            self.impact(run["begin"], 0.55)
            if run["slowed"]:
                self.impact(round((run["begin"] + int(np.argmax(run["speed"])) / 30) / STEP) * STEP, 0.5)
        self.impact(self.story["outro"], 0.6)

    def room(self, track, seconds, gain, dark):
        t = np.arange(int(seconds * RATE)) / RATE
        wet = []
        for channel in range(2):
            tail = sosfilt(butter(1, [220, dark], "bandpass", fs=RATE, output="sos"), self.noise(len(t)) * np.exp(-t / (seconds / 5.5)))
            wet.append(fftconvolve(track[:, channel], tail / np.sqrt(np.sum(tail ** 2)))[:self.length])
        return np.column_stack(wet) * gain

    def echo(self, track, delay, feedback, gain):
        result, source, shift = np.zeros_like(track), track[:, ::-1].copy(), int(delay * RATE)
        for _ in range(4):
            source = np.vstack([np.zeros((shift, 2)), source[:-shift]])[:, ::-1] * feedback
            result += source
        return result * gain

    def together(self):
        for part in (self.turns, self.wind, self.beat, self.chords, self.turnings):
            part()
        pump = np.ones(self.length)                            # бочка на миг приглушает остальное
        t = np.arange(int(BEAT * RATE)) / RATE
        for number in range(int(self.total / BEAT)):
            moment = number * BEAT
            if self.run_at(moment) and self.run_at(moment - BAR):
                start = int(moment * RATE)
                piece = pump[start:start + len(t)]
                np.minimum(piece, 1 - 0.5 * (1 - self.now(self.slow, moment)) * np.exp(-t[:len(piece)] / 0.10), out=piece)
        pump = pump[:, None]
        melody = self.melody * 1.25 + self.echo(self.melody, STEP * 3, 0.40, 0.55) + self.room(self.melody, 1.9, 0.20, 7000)
        mix = (melody * (0.72 + 0.28 * pump) + self.carve + self.room(self.carve, 1.2, 0.12, 6000) + self.drums + self.room(self.drums, 0.9, 0.05, 5000)
               + self.bass * pump + (self.pads + self.room(self.pads, 2.8, 0.30, 5000)) * pump)
        at = np.arange(self.length) / RATE
        mix *= (np.minimum(1, at / 0.25) * np.clip((self.total - at) / 2.2, 0, 1))[:, None]
        return np.tanh(mix / np.percentile(np.abs(mix), 99.9) * 0.80) * 0.92


def write(work: Path) -> None:
    mix = Mix(json.loads((work / "notes.json").read_text(encoding="utf-8"))).together()
    with wave.open(str(work / "sound.wav"), "wb") as out:
        out.setnchannels(2)
        out.setsampwidth(2)
        out.setframerate(RATE)
        out.writeframes((mix * 32767).astype("<i2").tobytes())
