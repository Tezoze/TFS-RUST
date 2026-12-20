# Tibia 8.60 client (CipSoft, plain): client→server, login, framing, crypto, enums

Target: `reference/860client/Tibia.exe` (PE32, image base 0x400000,
`.text`/`.rdata` file offset = VA − 0x400000). Analysis: `rea decompile-all` (Ghidra 12.2) and `objdump`. Addresses are virtual addresses in `Tibia.exe`. The client files were only read.

All integers are little-endian unless stated otherwise.

## Network primitives (identified)

| Address | Role |
|---|---|
| `0x4f8290` | `BeginPacket(op)`: writes `u16 0` (outer length), `u32 0` (adler), `u16 0` (inner length), then `u8 op` into the send buffer `0x799080`. Throws if op > 0xFF. |
| `0x4f8560` / `0x4f8700` / `0x4f88a0` | add `u8` / `u16` / `u32` (wrappers of `0x559540` / `0x5596b0` / `0x559840`, the latter writes 4 bytes LE) |
| `0x4f8a40` | add string (`u16 len` + bytes) |
| `0x4f8ce0` | add raw bytes (used for the 128-byte RSA block) |
| `0x4f8e40(encrypt)` | finish and send. `encrypt=0` → plain first packet; `encrypt=1` → XTEA + adler |
| `0x55a1d0` | adler32 (mod 0xFFF1, 0x15B0 blocks) |
| `0x4fb530` | set XTEA key (16 bytes); `0x5557d0` / `0x5557f0` XTEA encrypt / decrypt one 8-byte block |
| `0x5592d0` / `0x559540` / `0x559c40` / `0x5599e0` / `0x559840` | RSA plaintext builder: init (buffer, 128), u8, bytes, string, u32 |
| `0x551230` / `0x551310` | RSA: set modulus from a decimal string / encrypt 128 bytes in place. e = 65537 (`push 0x10001` at `0x5b77d0` into the key object `0x7e1bcc`) |
| `0x541870` | rand byte (XTEA key, RSA padding, XTEA frame padding) |
| `0x4f9a60` / `0x4f9c00` / `0x4f9da0` / `0x4f9f40(buf,max)` / `0x4fa1e0` | receive: get u8 / u16 / u32 / string into buffer / string (malloc) |
| `0x4f9270` | receive-frame validator (adler + XTEA decrypt) |
| `0x45c370` | incoming dispatcher (login-server state 4 and game state) |

## 1. Login

### 1.1 First packet (login server), builder `0x415c70`, called from `0x458845`

```
wire offset  body offset
0   u16  outer length = bytes after this field (149 for a 128-byte RSA block)
2   0    u32  adler32 over body[4..] (everything after the checksum)
6   4    u8   0x01 protocol id
7   5    u16  OS = 2           (constant; FUN_004f8700(2))
9   7    u16  version = 860    (0x35C)
11  9    u32  Tibia.dat signature   (DAT_007998e0, set in Objects.cpp loader 0x507000)
15  13   u32  Tibia.spr signature   (DAT_0064a9a0, Graphics.cpp 0x4ab720: u32 sig, u16 count)
19  17   u32  Tibia.pic signature   (DAT_0064a9ac, Graphics.cpp 0x4ac180: u32 sig, u16 count, per-image w/h bytes)
23  21   [128] RSA block
total on wire: 2 + 149 = 151 bytes
```

The RSA plaintext (128 bytes) is pre-filled with 128 random bytes (`0x541870`), then overwritten from offset 0:

```
u8   0x00
u8[16] XTEA key (4 × u32 LE as stored; 16 random bytes, also installed with 0x4fb530)
str  account name   (string, not u32; client asserts strlen < 31, so at most 30 chars)
str  password       (the game-login builder asserts strlen < 30 for the same field)
if (pos + 47 <= 128):  47-byte "system information" block (tsysteminformation.cpp, 0x552fd0)
else:                  u8 0xFF
rest: random bytes (not zero)
```

The 47-byte block (0x552fd0) is u8, 3 bytes, u16, u8, u8, u32, 9 bytes, u8 (two nibbles), u8 (two nibbles), u16, u16, u32,
9 bytes, u16, u16, u16, u8 (asserted total 0x2F). It holds hardware and OS info. The server can ignore it.

- The RSA block starts at **body offset 21** (wire offset 23). The draft is right.
- RSA modulus (decimal, 309 digits, 1024-bit) at VA `0x5b8980`, used by both the login (`0x415f96`) and game (`0x416929`) builders:
  `124710459426827943004376449897985582167801707960697037164044904862948569380850421396904597686953877022394604239428185498284169068581802277612081027966724336319448537811441719076484340922854929273517308661370727105382899118999403808045846444647284499123164879035103627004668521005328367415259939915284902061793`
  Hex: `b197f576…521826e1`. This is the **CipSoft** key. The OT key (`109120132967…`) is not present in either exe.
- Login host strings: `login01.tibia.com` … `login05.tibia.com`.

### 1.2 Login-server replies the client accepts (`0x45c370`, state 4; any other opcode → client exception 0x4d7)

| Op | Handler | Layout | Effect |
|---|---|---|---|
| `0x0A` | `0x40b9a0` | `str message` | "Sorry" box, disconnect, state 0 |
| `0x0B` | `0x40bb60` | `str message` | "For Your Information" box (non-fatal, parsing continues) |
| `0x14` | `0x40bd10` | `str motd` (parsed by `0x50f3c0`, "num\ntext") | MOTD |
| `0x1E` | `0x40bee0` | `u8 patchFileNo; u32 size` | start patch (file 0 = Tibia.exe, 1..3 = dat/spr/pic, 4 = patch.exe → error, 5 = error) |
| `0x1F` | `0x40c3c0` | `u8 patchFileNo; u32 size` | resume patch |
| `0x20` | `0x40c810` | `u16 blockSize; bytes[blockSize]` | patch data |
| `0x64` | `0x40ce70` | `u8 count; count × { str charName(≤30); str worldName(≤30); u8 ip[4]; u16 port }; u16 premiumDays` | character list |

- IP: four `u8` read in order and formatted `"%d.%d.%d.%d"` from byte 0..3 (`0x520370`), so wire byte 0 is the first octet (network order).
- Char-list entry order is name first, then world (`0x520370` asserts `strlen(Name)<CHARACTER_NAME_LENGTH`, then `World!=NULL`).
- `0x28` (session key) and world tables are **not accepted** on the login connection.

## 2. Game login

### 2.1 The client waits for the challenge

The only call to the game-login builder `0x4162d0` is in the game-state dispatcher `0x45c370`, `case 0x1f` (`0x45c6d6`):

```c
case 0x1f:
  FUN_0040dca0(&ts,&rnd);           // u32 timestamp; u8 random
  ... FUN_004162d0(account, character, password, ts, rnd);
```

So the client sends **nothing** on the game connection until it receives `0x1F u32 timestamp, u8 random`. While in connection
state 6 (waiting for the challenge), the frame validator `0x4f9270` skips XTEA decryption (`if (state != 6) decrypt`). The
first frame after that moves the state to 7. The adler check and the `len >= 12`, `(len-4) % 8 == 0` checks still apply to
the challenge frame: outer length 12 = 4 adler + 2 inner length + 1 op + 4 + 1 = 12 ✓.

### 2.2 First game packet, builder `0x4162d0`

```
wire  body
0     u16 outer length = 137
2  0  u32 adler32(body[4..])
6  4  u8  0x0A
7  5  u16 OS = 2
9  7  u16 version = 860
11 9  [128] RSA block          → RSA at body offset 9 (draft correct)
```

RSA plaintext (pre-filled random):

```
u8   0x00
u8[16] XTEA key
u8   gamemaster flag  (FUN_0051d6b0() != 0)
str  account name     (assert strlen < 31)
str  character name   (assert strlen < 30)
str  password         (assert strlen < 30)
u32  challenge timestamp (echo)
u8   challenge random    (echo)
rest random
```

Sent with `FUN_004f8e40(0)` (plain, adler present). There are no dat/spr/pic signatures.

### 2.3 Game pre-login replies seen in the same dispatcher (summary only; the incoming parser is covered elsewhere)

`0x0A` (enter game, state → 8), `0x0B`, `0x14` (str "Sorry" + disconnect, `0x40d5f0`), `0x15` (str "For Your Information",
`0x40d7b0`), `0x16` (str + u8 waiting list, `0x40d960`), `0x1E` (ping → client answers `0x1E`, `0x40db10` → `0x404b00`),
`0x1F` (challenge), `0x28`, `0x64`…

## 3. Framing

### Send (`0x4f8e40`), buffer `0x799080`, size **0x800 = 2048 bytes** (init `0x5b7540`: `push 0x800; push 0x799080`)

Encrypted (all packets after the first):
```
u16 outer length  = N            (N - 4 is a multiple of 8)
u32 adler32 over the N-4 bytes that follow (the ciphertext)
XTEA( u16 innerLength = opcode+payload length (padding excluded) ; opcode ; payload ; pad )
```
The pad bytes are **random** (`0x541870`), not 0x33. XTEA covers wire offsets 6..N+1 in 8-byte blocks.

Plain (first packet, `encrypt=0`): `u16 outer; u32 adler(rest); protocol id …`. There is no inner length; the inner-length
placeholder is overwritten by the checksum, and sending starts at buffer+2.

### Receive (`0x4fb96e` read loop, `0x4f9270` validator), stream buffer `0x795070`, capacity **0x400A = 16394 bytes**

- If the buffer fills without a complete frame, the client throws error 0x399. A whole frame (2 + outer length) must
  therefore fit in 16394 bytes: **max outer length 16392** (the buffer is compacted with memmove between frames).
- Checks: outer length ≥ 12 (error 0x18d), `(len-4) % 8 == 0` (error 0x18e), adler32 over the bytes after the checksum
  must match (error 0x191). **Adler is mandatory on every server frame** (login and game).
- XTEA decrypt is skipped only in state 6 (waiting for the challenge).
- Then `u16 innerLength` is read and `FUN_004f7670(inner+8)` sets the message end.

## 4. Outgoing opcodes (complete: all 64 `BeginPacket` call sites)

`pos` = `u16 x, u16 y, u8 z`. Sender = function containing the `BeginPacket` call.

| Op | Name | Layout (after opcode) | Function |
|---|---|---|---|
| 0x01 | login (login server) | see §1 | 0x415c70 |
| 0x0A | game login | see §2 | 0x4162d0 |
| 0x14 | logout | — | 0x4048b0 |
| 0x1E | ping answer | — (sent from the 0x1E ping handler 0x40db10) | 0x404b00 |
| 0x64 | auto-walk | `u8 n; n × u8 dir` (index 0..n-1 in path order). Client dir codes: 1 E, 2 NE, 3 N, 4 NW, 5 W, 6 SW, 7 S, 8 SE | 0x416e20 |
| 0x65-0x68, 0x6A-0x6D | step N/E/S/W, NE/SE/SW/NW | — (same function; a 1-step path sends a step opcode: 1→0x66, 2→0x6A, 3→0x65, 4→0x6D, 5→0x68, 6→0x6C, 7→0x67, 8→0x6B) | 0x416e20 |
| 0x69 | stop auto-walk | — | 0x417110 |
| 0x6F-0x72 | turn N/E/S/W | — | 0x404ca0 / 0x404e40 / 0x404fe0 / 0x405180 |
| 0x78 | move thing | `pos from; u16 sprite; u8 stackpos; pos to; u8 count` | 0x405320 |
| 0x79 | look in shop | `u16 itemId; u8 subtype` | 0x405560 |
| 0x7A | purchase | `u16 itemId; u8 subtype; u8 amount; u8 ignoreCapacity; u8 buyWithBackpacks` (option strings `IgnoreCapacity`/`BuyWithBackpacks`, globals 0x799cc9/0x799cca; caller 0x4401d0) | 0x405710 |
| 0x7B | sell | `u16 itemId; u8 subtype; u8 amount; u8 ignoreEquipped` (= `!SellEquipped`, global 0x799cc8) | 0x4058f0 |
| 0x7C | close shop | — | 0x405ac0 |
| 0x7D | request trade | `pos; u16 sprite; u8 stackpos; u32 creatureId` | 0x405c60 |
| 0x7E | look in trade | `u8 side(counter); u8 index` | 0x405e40 |
| 0x7F | accept trade | — | 0x406000 |
| 0x80 | close trade | — | 0x4061a0 |
| 0x82 | use item | `pos; u16 sprite; u8 stackpos; u8 index` | 0x406340 |
| 0x83 | use item with | `pos; u16 sprite; u8 stackpos; pos; u16 sprite; u8 stackpos` | 0x406530 |
| 0x84 | use on creature | `pos; u16 sprite; u8 stackpos; u32 creatureId` | 0x406750 |
| 0x85 | rotate | `pos; u16 sprite; u8 stackpos` | 0x406940 |
| 0x87 | close container | `u8 cid` | 0x406b20 |
| 0x88 | up container | `u8 cid` | 0x406cd0 |
| 0x89 | edit text | `u32 windowId; str text` | 0x406e80 |
| 0x8A | edit house list | `u8 listId; u32 windowId; str text` | 0x407040 |
| 0x8C | look | `pos; u16 sprite; u8 stackpos` | 0x407210 |
| 0x96 | talk (no target) | `u8 mode; str text`, mode ∈ {1 SAY, 2 WHISPER, 3 YELL, 4 TO_NPC, 9 GAMEMASTER_REQUEST, 11 PLAYER_ANSWER, 12 GAMEMASTER_BROADCAST, 16 ANONYMOUS_BROADCAST} | 0x4073f0 |
| 0x96 | talk (private) | `u8 mode; str receiver; str text`, mode ∈ {6 PRIVATE_MESSAGE, 10 GAMEMASTER_ANSWER, 14 GAMEMASTER_MESSAGE, 18 ANONYMOUS_MESSAGE} | 0x4077a0 |
| 0x96 | talk (channel) | `u8 mode; u16 channelId; str text`, mode ∈ {7 CHANNEL_CALL, 8 CHANNEL_MESSAGE, 13 GAMEMASTER_CHANNELCALL, 17 ANONYMOUS_CHANNELCALL} | 0x407c50 |
| 0x97 | request channels | — | 0x407fe0 |
| 0x98 | open channel | `u16 channelId` | 0x408180 |
| 0x99 | close channel | `u16 channelId` | 0x408330 |
| 0x9A | open private | `str name` | 0x4084e0 |
| 0x9B | process rule violation (GM) | `str name` | 0x408690 |
| 0x9C | close rule violation (GM) | `str name` | 0x408840 |
| 0x9D | cancel rule violation | — | 0x4089f0 |
| 0x9E | close NPC channel | — | 0x408b90 |
| 0xA0 | set tactics | `u8 attackMode; u8 chaseMode; u8 secureMode` (log "SendSetTactics: Attack=%d Chase=%d Secure=%d"; numeric values UNCONFIRMED in the client) | 0x408d30 |
| 0xA1 | attack | `u32 creatureId; u32 sequence` (shared counter `DAT_0063da40`, pre-incremented on every 0xA1/0xA2) | 0x408f20 |
| 0xA2 | follow | `u32 creatureId; u32 sequence` (same counter) | 0x4090f0 |
| 0xA3 | invite to party | `u32 creatureId` | 0x4097c0 |
| 0xA4 | join party | `u32 creatureId` | 0x409970 |
| 0xA5 | revoke invitation | `u32 creatureId` | 0x409b20 |
| 0xA6 | pass leadership | `u32 creatureId` | 0x409cd0 |
| 0xA7 | leave party | — | 0x409e80 |
| 0xA8 | enable shared exp | **`u32 active` (0/1)** | 0x40a020 |
| 0xAA | create private channel | — | 0x4092c0 |
| 0xAB | invite to channel | `str name` | 0x409460 |
| 0xAC | exclude from channel | `str name` | 0x409610 |
| 0xBE | cancel attack/follow | — | 0x40a1d0 |
| 0xCA | refresh container | `u8 cid` | 0x40a370 |
| 0xD2 | request outfit | — | 0x40a520 |
| 0xD3 | set outfit | `u16 lookType; u8 head; u8 body; u8 legs; u8 feet; u8 addons` (no mount) | 0x40a6d0 |
| 0xDC | add VIP | `str name` | 0x40a9b0 |
| 0xDD | remove VIP | `u32 playerId` | 0x40ac60 |
| 0xE6 | bug report | `str text` | 0x40ae10 |
| 0xE7 | rule violation (GM banishment, Ctrl+Y) | `str name; u8 reason; u8 action; str comment; u32 statementId; u8 ipBanishment` (log "SendRuleViolation: Name=%s Reason=%d Action=%d Comment=%s Statement=%d IPBanishment=%d") | 0x40afc0 |
| 0xE8 | debug assert | `str assertLine; str date; str description; str comment` | 0x40b1d0 |
| 0xF0 | quest log | — | 0x40b3a0 |
| 0xF1 | quest line | `u16 questId` | 0x40b560 |
| 0xF2 | player rule-violation report | `u8 reportType; u8 reason; str targetName; str comment;` then type 0 (name): `str translation`; type 1 (statement): `str translation; u32 statementId`; other types: nothing | 0x40b720 |

**Not sent by this client:** `0x8D` (look in battle list), `0xC9` (update tile), and any opcode not listed above.
The 64 `BeginPacket` call sites are the complete list (`begins.txt`).

## 5. Enums

### 5.1 Talk modes (one enum, `TALK_*`, upper bound `TALK_MODE_BEYONDLAST` = 30)

From the client assertion strings and the `cmp` constants in 0x4073f0 / 0x4077a0 / 0x407c50 / 0x54a6a0 / 0x54af50, and the
incoming `0xAA` handler 0x412480:

| Value | Name (client) | Client sends (0x96) | Incoming 0xAA extra fields |
|---|---|---|---|
| 1 | TALK_SAY | yes | pos |
| 2 | TALK_WHISPER | yes | pos |
| 3 | TALK_YELL | yes | pos |
| 4 | TALK_TO_NPC | yes (no receiver) | not accepted |
| 5 | TALK_FROM_NPC | — | pos |
| 6 | TALK_PRIVATE_MESSAGE | yes (+receiver) | — |
| 7 | TALK_CHANNEL_CALL | yes (+u16 channel) | u16 channel |
| 8 | TALK_CHANNEL_MESSAGE | yes (+u16 channel) | u16 channel |
| 9 | TALK_GAMEMASTER_REQUEST | yes | u32 (time; shown as `-value`) |
| 10 | TALK_GAMEMASTER_ANSWER | yes (+receiver) | — |
| 11 | TALK_PLAYER_ANSWER | yes | — |
| 12 | TALK_GAMEMASTER_BROADCAST | yes | — |
| 13 | TALK_GAMEMASTER_CHANNELCALL | yes (+u16 channel) | u16 channel |
| 14 | TALK_GAMEMASTER_MESSAGE | yes (+receiver) | — |
| 15 | (no name in strings; a channel mode, treated like 7/13/17) | — | u16 channel |
| 16 | TALK_ANONYMOUS_BROADCAST | yes | **not handled** (default `return`: text left unread) |
| 17 | TALK_ANONYMOUS_CHANNELCALL | yes (+u16 channel) | u16 channel |
| 18 | TALK_ANONYMOUS_MESSAGE | yes (+receiver) | **not handled** |
| 19 | TALK_ANIMAL_LOW (monster say) | — | pos |
| 20 | TALK_ANIMAL_LOUD (monster yell) | — | pos |
| 21 | TALK_ADMIN_MESSAGE | — | 0xB4 only |
| 22 | TALK_EVENT_MESSAGE | — | 0xB4 only |
| 25 | TALK_INFO_MESSAGE | — | 0xB4 only |
| 23, 24, 26-29 | (unnamed, 0xB4 only) | — | — |

Incoming `0xAA` header: `u32 statementId; str name(≤30); u16 level; u8 mode`; text ≤ 512.

### 5.2 Message modes for `0xB4` (handler 0x413a80)

`u8 mode; str text(≤512)`. If **mode > 29** the client returns *without reading the text* (stream desync), so the valid range is
0..29. Routing:
- 21, 22, 25 → centre-screen message (0x54af50, which asserts `Mode==TALK_INFO_MESSAGE || TALK_EVENT_MESSAGE || TALK_ADMIN_MESSAGE`)
- 23, 24, 26 → bottom status line (0x544a90)
- every mode except 26 → console (0x54e820). There, 12, 14 and 21 go to every open channel tab. 22 and 23 depend on one
  console option (0x50ca80), 24 on another (0x50ca90) and 25 on a third (0x50ca70). 26 is never written to the console.
- 22 also triggers event 0x39 when 0x4d76e0 is true (probably a screenshot-on-advance option).
- Text colours: **UNCONFIRMED** (no colour table was located). The routing matches the draft: 21 warning, 22 advance,
  23 event default, 24 status default, 25 info description, 26 status small. Draft values 18/19/20/27 are console-only modes
  in the client; their colours are UNCONFIRMED.

### 5.3 Skulls / party / guild-war (MapWindow.cpp, 0x4f4540)

- PK flag (skull) at creature+0x94: 1..5 map to images 0x10a..0x10e. 0 means none; **anything else throws "unknown creature PK flag"**.
  So the range is 0..5 (5 = black).
- Party flag at +0x98: 1..10 (images 0x117..0x11e; 7 and 8 blink, 9 and 10 do not). 0 means none; **anything else throws "unknown creature party flag"**.
  So the range is 0..10.
- Guild-war flag (emblem) at +0xA0: 1 → 0x122, 2 → 0x123, 3 accepted. Anything else throws "unknown creature guild war flag". The range is 0..3.

## 6. Tibia.dat / .spr / .pic headers

| File | First u32 (signature) | Header |
|---|---|---|
| Tibia.dat | **0x4C28B721** | u16 items (max client id) = **11703**, outfits = **367**, effects = **70**, missiles = **42** |
| Tibia.spr | **0x4C220594** | u16 sprite count = 36386 (u16, not u32) |
| Tibia.pic | **0x4AE5C3D3** | u16 picture count = 8 |

The login packet sends these three in the order dat, spr, pic. The magic-effect maximum is 70 and the missile maximum is 42.

## 7. Exe comparison

`Tibia.exe` and `Tibia — kopia.exe` are **byte-identical** (`cmp -l` reports 0 differences; both SHA-256
`3bc173e759a080909979c0bfbdc8f97c92518e8c2eca57a2ebe4a7d0e0ff9c34`). Neither is IP- or RSA-patched: both carry the CipSoft
RSA modulus and `login01..05.tibia.com`. To connect to an emulator, a patched client or an IP changer that also swaps the
RSA key is needed (or the server must hold the CipSoft private key, which it does not).

## 8. Draft corrections (WIRE_860.md)

| Draft claim | Client finding | Evidence |
|---|---|---|
| §3: pad byte `0x33` | XTEA padding is random bytes. Any value works. | 0x4f8e40: `while ((len-4)&7) addU8(rand())` (0x4f8eb1 `call 0x541870`) |
| §3: max wire frame 16384 / body ≤ 16352 | Receive buffer 0x400A = **16394** bytes. A whole frame (2 + outer length) must fit, so outer length ≤ 16392. The client also rejects outer length < 12 or `(len-4)%8 != 0`. | 0x4fb97d `mov esi,0x400a; sub esi,[0x795060]` → error 0x399; 0x4f9270 checks `uVar2 < 0xc`, `(uVar2-4)&7` |
| §3 (implied): client send limit | Client send buffer is only 0x800 = 2048 bytes | 0x5b7540 `push 0x800; push 0x799080; call 0x5592d0` |
| §1.1: RSA block = 0, xtea, account, password, padding | After the password the client appends a 47-byte system-info block if it fits, else a single `0xFF`. The rest is random, not zero. | 0x415c70: `if (pos+0x2f < 0x81) addBytes(sysinfo,0x2f); else addU8(0xff);`; 0x552fd0 asserts size 0x2F |
| §1.2: `0x0B` absent | The login client accepts `0x0B str` ("For Your Information", non-fatal). It also accepts patch opcodes `0x1E`/`0x1F`/`0x20`. `0x28` is rejected. | 0x45c370 state-4 switch: cases 10, 0xb, 0x14, 0x1e, 0x1f, 0x20, 100; default throws 0x4d7 |
| §1.2: `0x64` entry `str charName; str worldName; u32 worldIp; u16 port` | Same bytes, but the client reads the IP as 4 × u8 in wire order (= network order) | 0x40ce70: `for 4: local_24[i]=getU8()`; 0x520370 `"%d.%d.%d.%d"` from bytes 0..3 |
| §4.5 `0x96`: receiver for 6/14; channel for 7/13/17 | Receiver for **6, 10, 14, 18**. Channel id for **7, 8, 13, 17**. Mode 8 (CHANNEL_MESSAGE) carries a channel id and mode 10 carries a receiver. Everything else: text only. | 0x4077a0 asserts `TALK_PRIVATE_MESSAGE‖GAMEMASTER_ANSWER‖GAMEMASTER_MESSAGE‖ANONYMOUS_MESSAGE` (cmp 6,0xa,0xe,0x12); 0x407c50 cmp 7,8,0xd,0x11 |
| §5.1: no 16 or 18 in 8.60; anonymous broadcast / message "—" | 16 = TALK_ANONYMOUS_BROADCAST and 18 = TALK_ANONYMOUS_MESSAGE exist (the client can send them). Incoming `0xAA` does not handle 16 or 18. | 0x4073f0 cmp 0x10; 0x4077a0 cmp 0x12; 0x412480 switch has no 0x10/0x12 |
| §5.1: 8 = `CHANNEL_W`, 15 = `CHANNEL_O` | 8 = TALK_CHANNEL_MESSAGE (sent by the client, with a channel). 15 has no name in the client and is a channel mode only on receive (u16 channel). | 0x407c50; 0x412480 `case 7,8,0xd,0xf,0x11` |
| §5.1: (modes > 20 absent) | One enum up to 29 (`TALK_MODE_BEYONDLAST` = 30): 21 ADMIN, 22 EVENT, 25 INFO; 23/24/26-29 are 0xB4-only | asserts at 0x54af50 (cmp 0x19,0x16,0x15) and 0x54db30 (`<0x1e`) |
| §4.5 `0xA1`/`0xA2`: "+u32 seq [EXT], tolerate" | Confirmed: **always** `u32 id; u32 seq`. The counter is shared by attack and follow and pre-incremented. Incoming `0xA3 u32 seq` cancels the target only if seq == 0 or seq == the current counter. | 0x408f20 / 0x4090f0 `inc [0x63da40]; addU32(id); addU32([0x63da40])`; 0x4122d0 `if (v==0 \|\| v==DAT_0063da40)` |
| §4.5 `0xA8`: `u8 active` (0.3.6 reads an extra u8) | **`u32 active`** (4 bytes) | 0x40a020 `FUN_004f88a0(param_1 != 0)` (`0x4f88a0` → `0x559840`, 4-byte write) |
| §4.5 `0xE7`/`0xF2` report: `str target; u8 reason; u8 action; str comment; str statement; u16 statementId; u8 ipBan` on one opcode | Two different packets. **0xE7** (GM banishment): `str name; u8 reason; u8 action; str comment; u32 statementId; u8 ipBan`, the 7.72 layout with no statement string. **0xF2** (player report): `u8 type; u8 reason; str name; str comment; [type0: str translation] [type1: str translation; u32 statementId]`. This matches the C++ non-legacy branch of `parseRuleViolationReport`. | 0x40afc0 (format string "SendRuleViolation: Name=%s Reason=%d Action=%d Comment=%s Statement=%d IPBanishment=%d"); 0x40b720 disasm 0x40b797-0x40b821 |
| §4.5 `0x8D` look in battle list `u32 id` | Not sent by the 8.60 client | no `BeginPacket(0x8d)` among the 64 call sites |
| §4.5 `0xC9` update tile `pos` | Not sent by the 8.60 client | no `BeginPacket(0xc9)` |
| §4.5 `0x64` autowalk "read back to front" | The client writes the directions in path order (index 0 first) with codes 1 E, 2 NE, 3 N, 4 NW, 5 W, 6 SW, 7 S, 8 SE. A 1-step path is sent as a single step opcode, not 0x64. | 0x416e20 |
| §4.5 `0x7A`/`0x7B` byte names | Confirmed. 0x7A: 4th byte = IgnoreCapacity, 5th = BuyWithBackpacks. 0x7B: 4th byte = `!SellEquipped` (ignoreEquipped), present. | 0x4401d0 + option strings at 0x5cdfa0/0x5cdfb4/0x5cdf90 |
| §2.1: challenge (EXT, OTClient ≥ 841) | Confirmed from the client. Game login is sent only from the `0x1F` handler. The challenge frame is not decrypted (state 6) but must carry a valid adler32. | 0x45c370 `case 0x1f: … FUN_004162d0(…)`; 0x4f9270 `if (state != 6) decrypt` |
| §1.1 / §2.2 offsets 21 / 9, account string, OS 5 | Confirmed. OS value is the constant 2. | 0x415fc5-0x416004; 0x416954-0x416978 |
| §5.4 / §5.5 skull 0-5, shields 0-10 | Confirmed. Values outside the range throw a client error. Guild-war emblem 0..3. | 0x4f4540 (MapWindow.cpp) switches |
| §5.7 effects ≤ 70, missiles ≤ 42 | Confirmed from Tibia.dat header: 11703 / 367 / 70 / 42 | Tibia.dat bytes 0-11 |

Confirmed as written in the draft (no correction): login version 860 and `u16 premiumDays`; adler on both directions;
inner length excludes padding; 0x78/0x79/0x7D/0x7E/0x82/0x83/0x84/0x85/0x87/0x88/0x89/0x8A/0x8C/0x97-0x9E/0xA3-0xA7/0xAA-0xAC/
0xBE/0xCA/0xD2/0xD3 (no mount)/0xDC/0xDD/0xE6/0xE8/0xF0/0xF1 layouts; 0x9B/0x9C `str name`, 0x9D empty.

UNCONFIRMED: 0xA0 numeric values of fight/chase/secure (sent from globals 0x799cec/0x799ce8/0x799ce4); 0xB4 text colours;
exact maximum auto-walk step count.
