"""Reads the items of the 10.98 client's Tibia.dat, with the hashes of their sprites from Tibia.spr."""
import hashlib
import json
import struct

FLAG_BYTES = {0x00: 2, 0x08: 2, 0x09: 2, 0x16: 4, 0x19: 4, 0x1A: 2, 0x1D: 2, 0x1E: 2, 0x21: 2, 0x23: 2}
MARKET = 0x22
LAST_FLAG = 0x26
USABLE = 0xFE


def sprite_hashes(path):
    d = path.read_bytes()
    count = struct.unpack_from('<I', d, 4)[0]
    out = [None]
    for off in struct.unpack_from(f'<{count}I', d, 8):
        if off == 0:
            out.append('0')
            continue
        size = struct.unpack_from('<H', d, off + 3)[0]
        out.append(hashlib.md5(d[off + 5:off + 5 + size]).hexdigest()[:16])
    return out


def read_items(folder):
    """id -> {flags, sig, sprites, frames, market name, ground speed, light}."""
    hashes = sprite_hashes(folder / 'Tibia.spr')
    d = (folder / 'Tibia.dat').read_bytes()
    last = struct.unpack_from('<H', d, 4)[0]
    off, out = 12, {}
    for cid in range(100, last + 1):
        item = {'flags': set(), 'market': None, 'speed': None, 'light': None}
        while (f := d[off]) != 0xFF:
            off += 1
            if f > LAST_FLAG and f != USABLE:
                raise ValueError(f'unknown flag {f:#x} on item {cid}')
            item['flags'].add(f)
            if f == MARKET:
                size = struct.unpack_from('<H', d, off + 6)[0]
                item['market'] = d[off + 8:off + 8 + size].decode('latin1')
                off += 12 + size
            else:
                if f == 0x00:
                    item['speed'] = struct.unpack_from('<H', d, off)[0]
                elif f == 0x16:
                    item['light'] = struct.unpack_from('<HH', d, off)
                off += FLAG_BYTES.get(f, 0)
        off += 1
        w, h = d[off], d[off + 1]
        off += 2 + (w > 1 or h > 1)
        layers, px, py, pz, frames = d[off:off + 5]
        off += 5
        if frames > 1:
            off += 6 + 8 * frames
        n = w * h * layers * px * py * pz * frames
        sprites = struct.unpack_from(f'<{n}I', d, off)
        off += 4 * n
        sh = [hashes[s] for s in sprites]
        shape = [w, h, layers, px, py, pz, frames]
        item['sig'] = hashlib.md5(json.dumps([shape, sh]).encode()).hexdigest()
        item['sprites'] = [x for x, s in zip(sh, sprites) if s]
        item['frames'] = frames
        out[cid] = item
    return out
