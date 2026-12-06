"""Offline soundtrack for the supported r68307 Windows soundbanks.

Choose one playable variation per event and one music segment from the
level's music switch. This does not emulate the Wwise runtime mixer.
"""
from array import array
from collections import Counter
from functools import lru_cache
from pathlib import Path
import json
import struct
import subprocess
import sys
import wave

RATE = 48000
U32 = struct.Struct('<I').unpack_from


def word(data, pos):
    return U32(data, pos)[0]


def short_id(name):
    value = 2166136261
    for byte in name.lower().encode():
        value = (value * 16777619 & 0xffffffff) ^ byte
    return value


class Banks:
    def __init__(self, root):
        self.root = root
        self.objects = {}
        self.embedded = {}
        for name in ('Gameplay_and_characters_media', 'Gameplay_and_characters', 'Music_and_ambience'):
            path = root / (name + '.bnk')
            with path.open('rb') as src:
                while header := src.read(8):
                    tag, size = struct.unpack('<4sI', header)
                    if tag == b'DIDX':
                        index = list(struct.iter_unpack('<III', src.read(size)))
                    elif tag == b'DATA':
                        base = src.tell()
                        for key, offset, length in index:
                            self.embedded[key] = path, base + offset, length
                        src.seek(size, 1)
                    elif tag == b'HIRC':
                        data = src.read(size)
                        pos = 4
                        for _ in range(word(data, 0)):
                            kind, length, key = struct.unpack_from('<BII', data, pos)
                            self.objects[key] = kind, data[pos+9:pos+5+length]
                            pos += 5 + length
                    else:
                        src.seek(size, 1)

    def actions(self, name, action):
        kind, data = self.objects.get(short_id(name), (0, b''))
        if kind == 4:
            for pos in range(1, len(data), 4):
                _, item = self.objects[word(data, pos)]
                if item[1] == action:
                    yield word(item, 2)

    def sources(self, key, music=False, seen=None):
        # Containers list their children; each child also names its parent.
        # Require both links to exclude transition rules, buses and effects.
        if seen is None:
            seen = set()
        if key in seen or key not in self.objects:
            return
        seen.add(key)
        kind, data = self.objects[key]
        if kind == (11 if music else 2):
            offset = 9 if music else 5
            if (not music or word(data, 0)) and data[offset-5:offset-1] == b'\x01\x00\x04\x00':
                yield word(data, offset)
            return
        kinds = {10, 11, 12, 13} if music else {2, 5, 6, 7, 9}
        if kind not in kinds:
            return
        parent = struct.pack('<I', key)
        for pos in range(31, len(data)-3):
            child = word(data, pos)
            obj = self.objects.get(child)
            if obj and obj[0] in kinds and parent in obj[1]:
                yield from self.sources(child, music, seen)

    def music(self, level):
        # The GameStarted music switch in this build uses a three-level
        # decision tree: level state, area, then progression. Use the
        # default area/progression (or first branch when there is no default).
        _, switch = self.objects[343192864]
        tree = 172202
        for scene in (level, 'intro'):
            states = set(self.actions('levelLoad_complete_' + scene, 0x12))
            for i in range(1, 1 + struct.unpack_from('<H', switch, tree+6)[0]):
                pos = tree + 12*i
                if word(switch, pos) not in states:
                    continue
                for _ in range(2):
                    pos = tree + 12 * struct.unpack_from('<H', switch, pos+4)[0]
                for media in self.sources(word(switch, pos+4), music=True):
                    if (self.root/'Media'/f'{media}.wem').is_file():
                        return media
        raise ValueError('no playable music segment in game soundbank')

    def extract(self, media, tmp):
        path = self.root/'Media'/f'{media}.wem'
        if path.is_file():
            return path
        bank, offset, size = self.embedded[media]
        with bank.open('rb') as src:
            src.seek(offset)
            path = tmp / f'{media}.wem'
            path.write_bytes(src.read(size))
        return path


def ffmpeg(*args, **kw):
    return subprocess.run(['ffmpeg', '-nostdin', '-v', 'error', '-y', *args], check=True, **kw)


def decode(banks, media, tmp):
    wav = tmp / f'{media}.wav'
    subprocess.run(['vgmstream-cli', '-i', '-o', wav, banks.extract(media, tmp)],
                   stdout=subprocess.DEVNULL, check=True)
    return wav


def render(banks, level, trace, tmp, video, out, start, end, fps):
    first, stop = start * RATE // fps, end * RATE // fps
    music = banks.music(level)
    bgm = decode(banks, music, tmp)
    with wave.open(str(bgm)) as wav:
        phase = (first / RATE) % (wav.getnframes() / wav.getframerate())
    events = list(trace['soundEvents'])
    for tick, keys in trace['keys']:
        for key in keys:
            if key in ('undo', 'swap'):
                events.append((tick, {'undo':'key_undo_move', 'swap':'key_char_toggle'}[key]))
    if trace['won']:
        events.append((trace['ticks'], 'levelSolved_generic'))
    sources, counts = {}, Counter()

    @lru_cache(maxsize=64)
    def pcm(media):
        wav = decode(banks, media, tmp)
        return ffmpeg('-i', wav, '-ar', str(RATE), '-ac', '1', '-f', 's16le',
                      '-', stdout=subprocess.PIPE).stdout

    # The movie emits an extra frame at victory if it falls between two
    # output frames. Settling then starts on a fresh sampling interval.
    step = 60 // fps
    tail_padding = (-trace['ticks']) % step
    played = 0
    effects = tmp/'effects.s16'
    with effects.open('w+b') as mix:
        mix.truncate((stop-first)*2)
        for tick, name in sorted(events, key=lambda event: event[0]):
            at = (tick + (tail_padding if tick > trace['ticks'] else 0)) * (RATE // 60)
            if at >= stop:
                continue
            if name not in sources:
                sources[name] = list(dict.fromkeys(
                    media for obj in banks.actions(name, 4) for media in banks.sources(obj)
                    if media in banks.embedded or (banks.root/'Media'/f'{media}.wem').is_file()))
            variants = sources[name]
            if not variants:
                continue
            media = variants[counts[name] % len(variants)]
            counts[name] += 1
            clip = pcm(media)
            lo, hi = max(first, at), min(stop, at + len(clip)//2)
            if lo >= hi:
                continue
            pos = (lo-first)*2
            mix.seek(pos)
            buf = array('h', mix.read((hi-lo)*2))
            samples = memoryview(clip)[(lo-at)*2:(hi-at)*2].cast('h')
            for i, value in enumerate(samples):
                buf[i] = max(-32768, min(32767, buf[i] + value//2))
            mix.seek(pos)
            mix.write(buf)
            played += 1
    duration = (stop-first)/RATE
    ffmpeg('-i', video, '-stream_loop', '-1', '-ss', f'{phase:.9f}', '-i', bgm,
           '-f', 's16le', '-ar', str(RATE), '-ac', '1', '-i', effects,
           '-filter_complex', '[1:a]aresample=48000,volume=0.4[bg];[bg][2:a]amix=duration=shortest:normalize=0[a]',
           '-map', '0:v:0', '-map', '[a]', '-c:v', 'copy', '-tag:v', 'hvc1',
           '-c:a', 'aac', '-ac', '2', '-ar', str(RATE), '-b:a', '192k', '-t', f'{duration:.9f}',
           '-movie_timescale', str(RATE), '-movflags', '+faststart', out)
    return {'codec':'aac', 'sample_rate':RATE, 'music_media':music, 'effects':played}


if __name__ == '__main__':
    game, tmp, video, out = map(Path, sys.argv[1:5])
    banks = Banks(game/'data/sound/GeneratedSoundBanks/Windows')
    print(json.dumps(render(banks, sys.argv[5], json.loads((tmp/'audio.json').read_bytes()),
                            tmp, video, out, *map(int, sys.argv[6:]))))
