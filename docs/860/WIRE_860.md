# Tibia 8.60 wire catalog: TFS 1.8 downgrade vs TFS-RUST (7.72 / 8.0 / 10.98)

Source surveyed: `reference/860src/src` (abbreviated **C:** below,
file:line). Rust: `crates` (abbreviated **R:**).

## 0. Plain CipSoft 8.60 only

This file describes the stock CipSoft 8.60 client and nothing else. The C++ source also serves
OT clients and a DLL-patched client; none of that is ported. Where the C++ writes patched bytes,
the plain 8.60 value is given instead. Markers:

- **[SRC]**: the C++ bytes, valid for plain 8.60.
- **[DLL]**: the C++ writes a patched value; the plain 8.60 value given comes from the TFS 0.3.6/0.4
  lineage and the OTClient feature table. Confirm with a capture.
- **[EXT]**: not in this source. From TFS 0.3.6/0.4 and the OTClient version gates. Confirm with a
  capture or the wiki before relying on it.

The patched fields to keep plain: effect and missile ids are `u8`; health and mana are `u16`;
outfits carry no mount; the outfit window count is `u8` with no mount list.

---

## Verified against the real client

The real CipSoft 8.60 client (`reference/860client/Tibia.exe`) was reverse engineered.
[CLIENT_860_RECV.md](CLIENT_860_RECV.md) covers every packet it reads (72 opcodes) and
[CLIENT_860_SEND.md](CLIENT_860_SEND.md) every packet it sends (64 send sites), login,
framing and enums. **Where this file and those two disagree, the client files win.**
The proposed `ProtocolCaps` at the end already use the client values.

The shipped client has the CipSoft RSA key (both exes are identical); it needs an IP
and RSA changer to reach our server.

## 1. Login server (port 7171, protocol id `0x01`)

### 1.1 Client → server first packet
C: protocollogin.cpp:700-860, connection.cpp:303-345.

```
u16  outer length
u32  adler32(rest)                  // checksum present; connection.cpp:303-321 verifies it, skips 4
u8   0x01 protocol id               // consumed by the service selector
u16  operatingSystem                // protocollogin.cpp:707
u16  version (=860)                 // :709
u32  dat signature  \
u32  spr signature   > skipBytes(12) // :710 (the comment there lists 4+12+1, but it skips 12)
u32  pic signature  /
--- RSA 128 bytes (protocol.cpp:169-177: exactly 128 remaining, first plain byte must be 0) ---
u8   0x00
u32  xtea[4]                        // :729-732
str  accountName                    // :768. String account name, NOT a u32 account number
str  password                       // :771
...  RSA padding
```

- The version check runs twice. `version <= 760` gets an unencrypted `0x0A` error before RSA (:718-721).
  After XTEA is keyed, `version != 860` gets `0x0A "Only clients with protocol 860 allowed!"` (:737-739).
- The account name is a string from 8.30 onward ([EXT]: OTClient `GameAccountNames` ≥ 830/840).
  The Rust `caps.account_name_login` already handles a string account (R: tfs-rust-net/src/game_first_packet.rs:410-416).
- **Rust offsets differ.** The 8.60 body (after the outer u16) is `[adler 4][0x01][os 2][ver 2][sigs 12][RSA]`,
  so RSA starts at **body offset 21** and OS at **5**. R: game_first_packet.rs:180-223 `frame_candidates`
  has 26/25/20 (adler) and 17 (no adler). **New candidate needed: `{rsa_off: 21, os_off: 5, Login}`.**

### 1.2 Server → client (all XTEA-encrypted, adler-prefixed, one frame, then disconnect)

| Opcode | Name | Layout | C ref |
|---|---|---|---|
| `0x0A` | login error | `str message` | protocollogin.cpp:426-433 |
| `0x14` | MOTD | `str "<motdNum>\n<motd>"` (only if the MOTD is non-empty) | :455-460 |
| `0x64` | character list | `u8 count; count × { str charName; str worldName; u32 worldIp; u16 worldPort }` | :559-570 |
| (trailer) | premium | `u16 premiumDays` (`0xFFFF` = free premium) | :572-581 |

- The world IP is `getIP(ip string)` = `htonl(addr)` written with `add<u32>`. That puts the octets on the
  wire in network order, the same as R: protocol_login_out.rs:161 `ipv4_inet_addr`.
- `0x28` session key, world tables and u32 premium timestamps are **absent**. The client also accepts `0x0B str` (an info box, not fatal) and the patch opcodes `0x1E`/`0x1F`/`0x20`, and rejects `0x28` (client `0x45c370`).
  The classic 772 builder is correct. R: protocol_login_out.rs:28-36 picks `0x0A` when `!session_key_login`,
  and :82-88 picks the classic list when `!session_key_login`. **No change is needed for 860.**

---

## 2. Game login (port 7172, protocol id `0x0A`)

### 2.1 Server → client challenge (sent on connect, before any client byte)
C: protocolgame.cpp:1369-1398. **The challenge is present in 8.60** ([EXT]: OTClient `GameChallengeOnLogin` ≥ 841).

```
u16 outer = 12
u32 adler32(next 8 bytes)
u16 0x0006           // inner length
u8  0x1F
u32 timestamp (time(nullptr))
u8  random (0..255)
```
The challenge is not XTEA-encrypted. Its byte layout is identical to R: tfs-rust-net/src/game_challenge.rs:22-50
(gated on `caps.prelogin_challenge`).

### 2.2 Client → server first game packet
C: protocolgame.cpp:1127-1366.

```
u16  outer length
u32  adler32                        // verified and skipped by connection.cpp:334-340
u8   0x0A protocol id               // skipped (connection.cpp:341-343)
u16  operatingSystem                // :1134
u16  version                        // :1136. NO dat/spr/pic signatures, NO clientVersion u32/preview byte
--- RSA 128 ---
u8   0x00
u32  xtea[4]                        // :1143-1149
u8   gamemaster flag (ignored)      // :1151
str  accountName                    // :1153
str  characterName                  // :1154
str  password                       // :1155. Inline password, NOT a 10.x session key
u32  challengeTimestamp             // :1157
u8   challengeRandom                // :1158. A mismatch disconnects silently (:1160-1163)
...  RSA padding
```

- The body offset of RSA is **9** (4 adler + 1 id + 2 os + 2 ver), and OS is at **5**. The R:
  game_first_packet.rs:180-223 adler candidates are 16/15 (10.x), so **add `{rsa_off: 9, os_off: 5, Game}`.**
- The credential stream is a third shape that neither Rust branch covers. R: game_first_packet.rs:349-408
  has `session_key_login` (1098: session string + char + challenge) or the 772 path (identity + char +
  password, **no challenge**). 8.60 needs `identity(string) + char + password + u32 ts + u8 rand`. Branch on
  `!session_key_login && prelogin_challenge`.
- Errors before or at login: `0x14 str message` then disconnect (C: 1400-1407). `0x16 str text; u8 retrySeconds`
  is the waiting list (C: 790-797). The layouts match R: protocol_login_out.rs:43 and tfs-rust-core/src/waiting_list.rs:147.
  R: waiting_list.rs:195 `(772..1098).contains` already admits 860.

---

## 3. Framing

| Item | 8.60 | 8.0 / 7.72 (Rust) | 10.98 (Rust) | C ref |
|---|---|---|---|---|
| outer length | `u16` = bytes after it | same | same | outputmessage.h:36, 58-66 |
| adler32 | **yes, both directions, every packet** (game and login) | no | yes | protocolgame.h:84 `use_checksum = true`; protocollogin.h:128; protocol.cpp:94; connection.cpp:334-340 |
| XTEA region | `[u16 innerLen][payload][pad]`, multiple of 8 | same | same | protocol.cpp:18-60 |
| pad byte | any value (the client pads with random bytes; Rust pads `0`) | n/a | n/a | outputmessage.h:52 |
| `INITIAL_BUFFER_POSITION` | **8** (2 outer + 4 adler + 2 inner) | 4 | 8 | networkmessage.h:29 |
| inner length semantics | payload length, excluding padding | same | same | protocol.cpp:53-58 |
| max wire frame (CipSoft) | outer length ≤ **16392** (client receive buffer 16394), ≥ 12, (len − 4) % 8 == 0. The client's own send buffer is 2048 bytes | 16384 (772 `OutData`) | 65476 | client `0x4fb97d`, `0x4f9270`, `0x5b7540` |

R: protocol_game.rs:47 derives `cipher_off` from `initial_buffer_position` (8 → 4), and adler is gated on
`caps.adler_checksum`. Both work for 860 unchanged. **R: frame_coalesce.rs:19-28 `max_coalesced_payload`
is keyed on `adler_checksum` and would give 65476 to an 8.60 client. That overflows the CipSoft 16 KiB
receive buffer.** It needs its own cap (see §7).

Known-creature cache: **250** for CipSoft (C: protocolgame.cpp:2419 `isOTC ? 1300 : 250`).
Tile stack limit: `MAX_STACKPOS_THINGS = 10` (C: tile.h:28).
Viewport: 18×14 (`maxClientViewportX=8`, `Y=6`, C: map.h:191-192). Same as 7.72/8.0.

---

## 4. Opcode catalog (plain CipSoft 8.60)

Key: **NEW** = not in the Rust 8.0/7.72 set. **Δ8.0** = byte layout differs from the Rust 8.0 codec.

### 4.1 Item serialization (`addItem`, everywhere an item appears)
C: networkmessage.cpp:220-246 (plain path).
```
u16 clientId
if stackable:                u8 count (clamped 255)
else if splash/fluidcont.:   u8 fluid (8.0: colour; 8.60 client: the CipSoft fluid type)
```
No MARK byte and no animation byte, so this matches 8.0. **Rust 8.60 sends the fluid type** (`ItemPackets800::V860`):
the client keeps the byte, colours it only when drawing (0x5067a0 -> 0x4fec60) and sends it back on a hotkey
use, so a colour byte would turn mana into wine. The 8.0 fluid **color byte values** match the Rust 8.0 palette
(empty 0, blue 1, purple 2, brown 3, red 5, green 6, yellow 8, white 9; C: const.h:397-414;
R: codec/v800.rs:49-61). The **shop / look-in-shop / purchase / sale subtype** for fluids: TFS uses
an 18-entry *fluid index* table (`clientToServerFluidMap`, C: const.h:391-395), but the real client
settles it differently. `0x7A` (0x40f6a0) stores the byte as is; the drawing code (0x5067a0) turns it
into a sprite colour through 0x4fec60: 2|10 purple, 5|11 red, 3|4|7|13|16|17 brown, 8|12|14 yellow,
9|15 white, 6 green, 1 and others blue. That is the CipSoft fluid type (7.72 numbering: wine 2,
mana 10, life 11, lemonade 12, plus rum 13, fruit juice 14, coconut milk 15, tea 16, mead 17), not
TFS's index (mana 2, wine 10). The on-map colour bytes work because each is a type of that colour.
Look, buy and sell (0x405560, 0x405710, 0x4058f0) send back the stored byte. **Rust sends and reads
the server fluid type in the classic shop** (`send_shop`, `resolve_shop_client_item`) and in every item;
an 8.60 hotkey use reads it back as is (8.0 keeps `client_color_to_fluid_800`).

### 4.2 Server → client

| Op | Name | 8.60 layout | Flags | C ref | Rust site needing a branch |
|---|---|---|---|---|---|
| `0x0A` | self appear | `u32 playerId; u16 beat=0x32; u8 canReportBugs` (bugs = account type ≥ tutor) | same as 8.0. A GM gets `0x0B` with exactly **20** bytes (client-checked); the 8.0 Rust path sends 32, which would break the 8.60 stream. | 5321-5332 | R: codec/v800.rs:459-480; tfs-rust-core/src/login_out.rs:741-753 |
| `0x14` | disconnect | `str` | | 1400-1407 | — |
| `0x15` | FYI box | `str` | | 4663-4669 | — |
| `0x16` | waiting list | `str; u8 retry` | | 790-797 | — |
| `0x1E` | ping | (empty); the client answers `0x1E` | same as 772 non-OTC | 4449-4466 | R: codec/mod.rs:866-873 (772 path OK) |
| `0x1F` | challenge | see §2.1 | **NEW** vs 8.0 | 1369-1398 | R: game_challenge.rs (caps) |
| `0x28` | death / "You are dead" | (empty) | same as 8.0 | 3619-3624 (called at player.cpp:4463) | R: tfs-rust-core/src/creature/death_defer.rs:62 `== 800` → `>= 800` |
| `0x64` | full map | `pos; mapDesc(18×14, floors)` | same | 5102-5112, 2360-2410 | — |
| `0x65`-`0x68` | map slice N/E/S/W | same as 772 | same | 5505-5527 | — |
| `0x69` | tile update | `pos; tileDesc; 0x00 0xFF` or `pos; 0x01 0xFF` (empty) | same | 5254-5277 | — |
| `0x6A` | add tile thing | `pos; **u8 stackpos**; item \| creature` | **Δ8.0: 8.60 adds the stackpos byte** ([EXT] OTClient: stackpos ≥ 841). Rust 772/800 send no stackpos. | 5176-5192, 5307-5316, 3308-3312 | R: codec/v800.rs:110-122 `encode_add_tile_item`, :297-307 `encode_add_tile_creature`, :549-558 |
| `0x6B` | update tile thing | `pos; u8 stackpos; item` or `pos; stackpos; u16 0x63; u32 id; u8 dir` (turn) or `pos; stackpos; creature` | turn: no walkthrough byte, same as 8.0 | 5194-5210, 4295-4315, 5233-5252 | — |
| `0x6C` | remove tile thing | `pos; u8 stackpos` | same | 5212-5231, 7301-7310 | — |
| `0x6D` | move creature | `oldPos; u8 oldStack; newPos` | same layout. **Self-move also emits `0x6D`**, plus `0xBE`/`0xBF` and slices. Rust 772/800 do not send it for self (`move_creature_self_packet=false`). Exception: going from z=7 to ≥8 sends `0x6C` instead (C: 5487-5494), and with `!isOTC && newStackPos ≥ 10` it re-sends a full `0x64` (C: 5499-5503). | 5480-5540 | R: caps `move_creature_self_packet`; tfs-rust-net/src/map_description.rs:1504-1523 (V800-specific stack fallbacks) |
| `0x6E` | open container | `u8 cid; item; str name; u8 capacity; u8 hasParent; u8 n; n×item` (n ≤ 255, no 36 cap) | same as 8.0, except Rust 8.0 clamps n to 36 | 3970-4013 | R: codec/v800.rs:176-195 (the `.min(36)`) |
| `0x6F` | close container | `u8 cid` | same | 4287-4293 | — |
| `0x70` | add container item | `u8 cid; item` (no slot) | same | 5645-5655 | — |
| `0x71` | update container item | `u8 cid; u8 slot; item` | same, except Rust 8.0 drops slot ≥ 36 | 5657-5669 | R: codec/v800.rs:159-174 |
| `0x72` | remove container item | `u8 cid; u8 slot` | same | 5676-5692 | — |
| `0x78` / `0x79` | inventory set / clear | `u8 slot; item` / `u8 slot` (slots 1-10) | same | 5546-5562 | — |
| `0x7A` | NPC shop open | `u8 count; count×{u16 clientId; u8 subtype (fluid index, else 0); str name; u32 weight; u32 buy; u32 sell}` | **NEW** vs 8.0 (shops came in 8.2). Rust has only the 10.98 builder (`str npcName; u16 count`). | 4064-4131, 7417-7432 | R: tfs-rust-net/src/outgoing_extra.rs:437-465 `send_shop` |
| `0x7B` | player goods | `u32 money; u8 n; n×{u16 clientId; u8 amount}` | **NEW**. Rust writes `u64` money. | 4140-4239 (u32 at 4177) | R: outgoing_extra.rs:475-487 `send_sale_item_list` |
| `0x7C` | close shop | (empty) | **NEW** | 4133-4138 | — |
| `0x7D` / `0x7E` | trade own / partner | `str name; u8 n; n×item` | same | 4241-4278 | — |
| `0x7F` | close trade | (empty) | same | 4280-4285 | — |
| `0x82` | world light | `u8 level; u8 color` (level `0xFF` for access with `DEFAULT_WORLD_LIGHT`) | same | 7275-7284 | — |
| `0x83` | magic effect | `pos; **u8** effect` [DLL: C sends u16] | same as 8.0 for plain 8.60 | 4577-4596 | — (keep u8; extend the max id, §5) |
| `0x84` | animated text | `pos; u8 color; str text` | same | 6822-6843 | — |
| `0x85` | distance shoot | `pos from; pos to; **u8** type` [DLL: C sends u16] | same | 4564-4575 | R: codec/v800.rs:597-605 (allow ids up to 42) |
| `0x86` | creature square | `u32 id; u8 color` | same | 3567-3584 | — |
| `0x8C` | creature health | `u32 id; u8 percent` | same | 4642-4661 | — |
| `0x8D` | creature light | `u32 id; u8 level; u8 color` | same | 7286-7299 | — |
| `0x8E` | creature outfit | `u32 id; outfit` | outfit = 8.0 (addons, **no mount**) [DLL: C adds u16 mount] | 3269-3280, 7256-7273 | — |
| `0x8F` | creature speed | `u32 id; u16 speed` (not halved) | same | 4419-4432 | — |
| `0x90` | creature skull | `u32 id; u8 skull` | ? not in Rust 772/800 codecs (only the 1098 helper exists) | 3544-3565 | R: outgoing_extra.rs:160-166 (era-neutral, usable) |
| `0x91` | creature party shield | `u32 id; u8 shield` | same as 1098 helper | 3525-3542 | R: outgoing_extra.rs:152-158 |
| `0x92` | creature unpassable | `u32 id; u8 (0=walkable, 1=blocking)` | **NEW** vs 8.0 ([EXT] ≥ 854) | 3512-3523 | R: outgoing_extra.rs:144-150 exists (1098) |
| `0x96` | text window | `u32 windowId; u16 clientItemId; u16 maxlen; str text; str writer; str date` | same as 8.0 (writer + date). **Note: C sends `addItemId` only, no count/fluid byte.** R: v800.rs:384 calls `write_item_template` (adds a count byte for stackables). | 5694-5738 | R: codec/v800.rs:383-401 (check the stackable case) |
| `0x97` | house window | `u8 0x00; u32 windowId; str text` | same | 5740-5748 | R: tfs-rust-core/src/house/window.rs:75, 230 (`< 1098` → classic edit-list path; 860 uses this same `0x97`) |
| `0xA0` | player stats | see §4.4 | **Δ8.0** | 7158-7230 | R: codec/v800.rs:275-295 |
| `0xA1` | player skills | `7 × {u8 level; u8 percent}` (fist, club, sword, axe, dist, shield, fish) | same | 7232-7254 (`!isOTC` branch) | — |
| `0xA2` | player icons | `u16 bitmask` | same as 8.0 | 3803-3809 | — |
| `0xA3` | cancel target | `u32 seq` (Rust echoes the client's last attack / follow sequence; TFS sends 0) | **Δ8.0**: Rust 772/800 send the bare opcode. [EXT] OTClient `GameAttackSeq` ≥ 860. | 4411-4417 | R: codec/v772.rs:411-415, v800.rs:581 |
| `0xAA` | creature speech | `u32 statementId; str name; u16 level; u8 type; <tail>` | layout = 8.0 (level present). **The type numbers are the new 8.60 table (§5.1).** Tail: position for say/whisper/yell/monster/PRIVATE_NP, u16 channel for channel types, none for PRIVATE/PRIVATE_RED/broadcast, [EXT] `u32 time` for RVR_CHANNEL. C always sends a position from `sendCreatureSay` (4317-4355), the channel from `sendToChannel` (4357-4388) and nothing from `sendPrivateMessage` (4390-4409). | 4317-4409, 3774-3801 | R: codec/v800.rs:317-381 (type mapping); tfs-rust-core/src/rule_request_772.rs:345-356 |
| `0xAB` | channel list | `u8 n; n×{u16 id; str name}` | same | 3736-3763 | — |
| `0xAC` | open channel | `u16 id; str name` (no user lists) | same | 3765-3772 | — |
| `0xAD` | open private | `str name` | same | 3261-3267 | — |
| `0xAE`-`0xB1` | rule-violation channel (open / remove / cancel / lock) | **not emitted by C.** [EXT] the 8.60 client still has the RVR channel; Rust 772 has these flows. | — | R: tfs-rust-core/src/rule_request_772.rs (reuse; check opcodes) |
| `0xB2` | create private channel | `u16 id; str name` (no lists) | same | 3727-3734 | — |
| `0xB3` | close private | `u16 id` | same | 3719-3725 | — |
| `0xB4` | text message | `u8 class; str text` (no position or values) | layout same; **class numbers changed (§5.2)** | 3697-3717 | R: codec/mod.rs:858-864 `failure/status_message_type` (23/21 → 26/24) plus 25 files of hard-coded constants (§5.2) |
| `0xB5` | cancel walk | `u8 direction` | same | 4434-4440 | — |
| `0xBE` / `0xBF` | floor up / down | same algorithm as 1098 (`skip`/`0xFF` terminators, then W/N or E/S slices) | same | 7312-7415 | — |
| `0xC8` | outfit window | `outfit current (no mount); u8 n; n×{u16 lookType; str name; u8 addons}` [DLL: u16 n, mount u16, mount list] | same as 8.0 for plain | 5750-5885 | R: outgoing_extra.rs:550-570 `send_outfit_window_800`; tfs-rust-core/src/game_world/outfit.rs:64-131, 249-255 (`Codec::V800` matches) |
| `0xD2` | VIP entry | `u32 guid; str name; u8 online` | same | 6812-6820 | — |
| `0xD3` / `0xD4` | VIP login / logout | `u32 guid` | same as 772 | 6804-6810 | — |
| `0xDC` | tutorial hint | `u8 id` | NEW vs 772 (Rust helper exists) | 3601-3607 | R: outgoing_extra.rs:196-201 |
| `0xDD` | minimap mark | `pos; u8 type; str desc` | NEW vs 772 (Rust helper exists) | 3609-3617 | R: outgoing_extra.rs:203-210 |
| `0xF0` | quest log | `u16 n; n×{u16 id; str name; u8 done}` | same as 8.0. **C sends it only to OTC clients** (data/lib/core/quests.lua:165-183, `isUsingOtClient`), which is a source limitation. The CipSoft 8.60 client has a quest log. | Lua | R: tfs-rust-core/src/quest_log.rs:27 `== 800` → `>= 800` |
| `0xF1` | quest line | `u16 questId; u8 n; n×{str name; str desc}` | same | Lua quests.lua:185-204 | same as above |

### 4.3 Creature description inside `0x6A` / `0x6B` / `0x64` (`AddCreature`)
C: protocolgame.cpp:7035-7146. **Δ8.0.**

```
known:   u16 0x62; u32 id
unknown: u16 0x61; u32 removeId; u32 id; str name
u8  health%                         // 0 if hidden
u8  direction (0-3)
outfit                              // u16 lookType; if lookType: u8 head, body, legs, feet, addons; else u16 lookTypeEx
                                    // [DLL] + u16 lookMount (C: 7270-7272). Plain 8.60: no mount.
u8  lightLevel; u8 lightColor
u16 stepSpeed                       // not halved
u8  skull                           // 7091
u8  partyShield                     // 7092
if !known: u8 guildEmblem           // 7094-7131. NEW vs 8.0 ([EXT] ≥ 854). CIP maps MEMBER→ALLY, OTHER→NEUTRAL (7097-7101)
u8  unpassable (1 = blocks)         // 7142. NEW vs 8.0 ([EXT] ≥ 854)
```
- There is no `0x63` turn-only variant inside creature descriptions. 8.60 uses `0x62` with the full tail,
  the same as 8.0 (R: codec/v800.rs:243-262). The C++ never writes `0x63` there.
- Rust site: R: codec/v800.rs:243-271 `write_add_creature` / `add_creature_wire_len`. Append the
  emblem (if `!known`) and the unpassable byte, and add +1 or +2 to the length. `AddCreatureWire` needs
  `emblem: u8` and `unpassable: bool` fields (R: tfs-rust-net/src/creature_encode.rs).
- An emblem refresh is done by a remove + re-add (`0x6C` then `0x6A` + full `0x61`; C: 3282-3314). There is no emblem opcode.

### 4.4 Player stats `0xA0` (plain 8.60)
C: protocolgame.cpp:7158-7230. **Δ8.0.**

| Field | Plain 8.60 | C (DLL) | Rust 8.0 (v800.rs:275-295) |
|---|---|---|---|
| health, maxHealth | `u16`, `u16` [DLL→EXT] | `u32`, `u32` (7174-7175) | `u16`, `u16` |
| free capacity | **`u32`, hundredths of oz** ([EXT] `GameDoubleFreeCapacity` ≥ 840) | `u32 getFreeCapacity()` (7177; TFS 1.x stores hundredths) | `u16 cap/100` |
| experience | `u32`, clamped to `0x7FFFFFFF` (7179) | same | `u32`, 0 when ≥ u32::MAX-1 |
| level | `u16` | same | same |
| level % | `u8` | same | same |
| mana, maxMana | `u16`, `u16` [DLL→EXT] | `u32`, `u32` (7192-7193) | `u16` |
| magic level | `u8` | same (base mlvl only if OTC) | same |
| magic level % | `u8` | same | same |
| soul | `u8` | same (7202) | same |
| stamina minutes | `u16` | same (7204) | same |
| trailing | none (base speed, regen and training only for OTC, 7206-7218) | — | — |

So, versus Rust 8.0: **only the capacity field changes (u16 → u32 raw hundredths)** and the experience
clamp. Set `stats_capacity_u32 = true` and branch in v800 `encode_player_stats` (or in a new v860).

### 4.5 Client → server

The C++ dispatcher is protocolgame.cpp:1740-2125. Opcodes it does not list fall through to the Lua
`PacketHandler` (`default`, :2122).

| Op | Name | Layout | Flags vs Rust 8.0 (`is_supported` 800 = 772 set + `0xF0`/`0xF1`) | C ref | Rust |
|---|---|---|---|---|---|
| `0x14` | logout | — | same | 1742 | — |
| `0x1E` | ping answer | — | same | 1745 | — |
| `0x64` | autowalk | `u8 n; n×u8 dir` (1=E … 8=SE, read back to front); n=0 or a length mismatch is ignored | same as 800 | 2541-2590 | R: game_parse.rs:299-310 (`unreachable!` for 860 → add to the `800 \| 1098` arm) |
| `0x65`-`0x68`, `0x6A`-`0x6D` | step | — | same | 1775-1800 | — |
| `0x69` | stop autowalk | — | same | 1787 | — |
| `0x6F`-`0x72` | turn | — | same | 1802-1812 | — |
| `0x78` | throw / move | `pos from; u16 sprite; u8 stack; pos to; u8 count` | same | 2921-2937 | — |
| `0x79` | look in shop | `u16 clientId; u8 subtype` | **NEW** vs 800 | 3094-3099 | R: protocol_opcodes.rs:254-263 |
| `0x7A` | purchase | `u16 id; u8 subtype; u8 amount; u8 ignoreCap; u8 inBackpacks` | **NEW** | 3101-3111 | R: game_parse.rs:68-74 (layout already matches) |
| `0x7B` | sale | `u16 id; u8 subtype; u8 amount; u8 ignoreEquipped` | **NEW**. [EXT] TFS 0.3.6 reads no `ignoreEquipped`. Verify: an overrun here disconnects in C (2129). | 3113-3120 | R: game_parse.rs:75-80 |
| `0x7C` | close shop | — | **NEW** | 1833 | — |
| `0x7D` | request trade | `pos; u16 sprite; u8 stack; u32 playerId` | same | 3122-3134 | — |
| `0x7E` | look in trade | `u8 counter; u8 index` | same | 3136-3141 | — |
| `0x7F` / `0x80` | accept / close trade | — | same | 1842-1846 | — |
| `0x82` | use item | `pos; u16 sprite; u8 stack; u8 index` | same | 2675-2687 | — |
| `0x83` | use item ex | `pos; u16; u8; pos; u16; u8` | same | 2745-2759 | — |
| `0x84` | use on creature | `pos; u16; u8; u32 creatureId` | same | 2761-2773 | — |
| `0x85` | rotate | `pos; u16; u8` | same | 3155-3161 | — |
| `0x87` / `0x88` / `0xCA` | close / up / refresh container | `u8 cid` | same | 2775-2791 | — |
| `0x89` | write text | `u32 windowId; str text` | same | 3079-3084 | — |
| `0x8A` | house list | `u8 doorId; u32 windowId; str text` | same | 3086-3092 | — |
| `0x8C` | look at | `pos; u16 sprite; u8 stack` | same | 2939-2954 | — |
| `0x8D` | look in battle list | `u32 id` | NEW vs 772 set? (Rust already in the shared set) | 2956-2960 | — |
| `0x96` | say | `u8 type; [str receiver if PRIVATE(6)/PRIVATE_RED(14)] [u16 channel if CHANNEL_Y(7)/CHANNEL_R1(13)/CHANNEL_R2(17)]; str text` ([EXT] TFS 0.4 also reads a receiver for RVR_ANSWER(10)) | **Δ type numbers** (§5.1) | 2998-3054 | R: game_parse.rs:434-456 `say_field` (add an 860 arm), 472-519 |
| `0x97` | request channels | — | same | 1914 | — |
| `0x98` / `0x99` | open / close channel | `u16 id` | same | 2523-2533 | — |
| `0x9A` | open private | `str name` | same | 2535-2539 | — |
| `0x9B`-`0x9D` | process / close / cancel rule violation | [EXT] `str name` / `str name` / — | **not parsed by C** (falls to Lua). The 8.60 client keeps them. Rust 772 parses them. | — | keep the 772 parse for 860 |
| `0x9E` | close NPC channel | — | **NEW** vs 800 | 1930 | R: protocol_opcodes.rs:214 (remove from `V772_REMOVED` for 860) |
| `0xA0` | fight modes | `u8 fight (1 attack, 2 balanced, 3 defense); u8 chase (0 stand, 1 chase); u8 secure (0 off / 1 on)` | same (handled in Lua: data/scripts/network/player/player_fight_mode.lua) | Lua | — |
| `0xA1` | attack | `u32 creatureId` [+ `u32 seq`, [EXT] `GameAttackSeq` ≥ 860] | Δ (tolerate 4 extra bytes) | 3056-3068 | R: game_parse.rs:167-172 (no trailing-byte check, so it is tolerated) |
| `0xA2` | follow | `u32 id` [+ `u32 seq` EXT] | same as above | 3070-3077 | same |
| `0xA3`-`0xA6` | party invite / join / revoke / pass | `u32 id` | same | 3218-3240 | — |
| `0xA7` | leave party | — | same | 1964 | — |
| `0xA8` | shared exp | `u8 active` ([EXT] TFS 0.3.6 reads one more unknown `u8`) | same | 3242-3246 | — |
| `0xAA` | create private channel | — | same | 1972 | — |
| `0xAB` / `0xAC` | invite / exclude | `str name` | same | 2511-2521 | — |
| `0xBE` | cancel attack and follow | — | same | 1984 | — |
| `0xC9` | update tile | `pos` (ignored) | same | 1998 | — |
| `0xD2` | request outfit | — | same | 2027-2033 | — |
| `0xD3` | set outfit | `u16 lookType; u8 head, body, legs, feet; u8 addons` [DLL: + `u16 mount`, C 2606-2614] | same as 800 for plain | 2592-2624 | R: game_parse.rs:387-408 (860 → the 800 arm) |
| `0xDC` / `0xDD` | VIP add / remove | `str name` / `u32 guid` | same | 3143-3153 | — |
| `0xE6` | bug report | `str text` | same as 800 | 3212-3216 | R: game_parse.rs:521-528 (`< 1098`, OK) |
| `0xE7` | GM banishment (Ctrl+Y) | `str name; u8 reason; u8 action; str comment; u32 statementId; u8 ipBan` | same as 7.72 (client `0x40afc0`) | — | R: game_parse.rs:228-240 (keep the 772 parse) |
| `0xF2` | player report (Ctrl+J) | `u8 type; u8 reason; str name; str comment`; type 0 adds `str translation`; type 1 adds `str translation; u32 statementId` | **NEW** vs 8.0 (client `0x40b720`). Matches the C++ non-legacy branch of `parseRuleViolationReport`. | 3176-3210 | new parse |
| `0xE8` | debug assert | `str line; str date; str desc; str comment` | same | default → Lua | — |
| `0xF0` / `0xF1` | quest log / quest line | — / `u16 questId` | same as 800 | Lua quests.lua | — |

---

## 5. Enums whose numbers change

### 5.1 SpeakClasses (talk type on `0xAA` / `0x96`)
C: const.h:307-327. Rust 7.72/8.0 values: R: tfs-rust-core/src/chat/talk_mode_772.rs:21-34,
tfs-rust-core/src/game_world/chat.rs:48-66, tfs-rust-core/src/idle_stimulus/mod.rs:27-29. Rust 8.0 keeps the 7.72 numbers (v800.rs:7-10, 37-41).

| Meaning | 7.72 / Rust 8.0 | **8.60** |
|---|---|---|
| say | 1 | 1 |
| whisper | 2 | 2 |
| yell | 3 | 3 |
| private player→NPC (`PRIVATE_PN`) | — | **4** |
| private NPC→player (`PRIVATE_NP`, carries a position) | — | **5** |
| private message | 4 | **6** |
| channel yellow (`CHANNEL_Y`) | 5 | **7** |
| channel white (`CHANNEL_W`) | — | **8** |
| RVR channel / GM request | 6 | **9** |
| RVR answer | 7 | **10** |
| RVR continue (player answer) | 8 | **11** |
| broadcast | 9 | **12** |
| channel red (`CHANNEL_R1`, GM channel call) | 10 | **13** |
| private red (GM message) | 11 | **14** |
| channel orange (`CHANNEL_O`) | 12 | **15** |
| anonymous broadcast | 13 | — |
| anonymous channel call (`CHANNEL_R2`) | 14 | **17** |
| anonymous message | 15 | — |
| monster say | 16 (`0x10`) | **19** |
| monster yell | 17 (`0x11`) | **20** |

(8.60 has no 16 or 18.) There is no central Rust enum. Each literal must go through a per-version map,
or core must keep a canonical enum and convert at the codec.

### 5.2 MessageClasses (`0xB4`)
C: const.h:329-341. Rust 7.72 literals: R: codec/mod.rs:858-864 (failure 23, status 21);
tfs-rust-core/src/doors.rs:25-27; tfs-rust-core/src/raid_waves.rs:16-23; tfs-rust-core/src/player/stats.rs:139; and others.

| Meaning | 7.72 / Rust 8.0 | **8.60** |
|---|---|---|
| status console blue | 4 | **27** |
| status console red | 17 | **18** |
| event orange (console) | — | **19** |
| status console orange | — | **20** |
| status warning (red, center) | 18 | **21** |
| event advance (white, center) | 19 | **22** |
| event default (white, bottom) | 20 | **23** |
| status default (white, bottom) | 21 | **24** |
| info description (green) | 22 | **25** |
| status small / failure (bottom) | 23 | **26** |

**25 Rust files** hard-code `const MESSAGE_*`/`TALK_*` bytes, for example tfs-rust-core/src/{doors,party,shop,trade,mail/mod,
player/money_lib,player/stats,player/combat/skulls,raid_waves,persistence/server_save,stepping_tiles,
tool_use,hotkey_use,connections,chat/*,game_world/chat,idle_stimulus/mod,rule_request_772}.rs and
tfs-rust-lua/src/userdata/{party,player_admin}.rs. Grep `const \(MESSAGE\|TALK\|TALKTYPE\)_[A-Z_0-9]*: u8`.
This is the largest mechanical change.

### 5.3 Fluids
- On-map item byte: 8.0 color (§4.1); 8.60 the fluid type, like the shop.
- Shop / purchase / sale subtype = the CipSoft fluid type 0-17 (client 0x4fec60; §4.1), not TFS's
  index table (C: const.h:391-395 puts mana at 2 and wine at 10). **NEW vs 8.0** (8.0 has no shop).

### 5.4 Skulls (C: const.h:652-660)
0 none, 1 yellow, 2 green, 3 white, 4 red, **5 black** (black is new vs 7.72. First version: unknown, check the wiki).

### 5.5 Party shields (C: const.h:662-675)
0 none, 1 white-yellow (inviter), 2 white-blue (invitee), 3 blue (member), 4 yellow (leader),
**5 blue shared-exp, 6 yellow shared-exp, 7 blue no-shared blink, 8 yellow no-shared blink,
9 blue no-shared, 10 yellow no-shared** (5-10 are new vs 7.72; first version unknown, check the wiki). R: tfs-rust-core/src/party.rs:22 (7.72 shields).

### 5.6 Guild emblems (new field, C: const.h:677-685)
0 none, 1 ally (green), 2 enemy (red), 3 neutral (blue).

### 5.7 Magic effects / missiles
- Magic effects: 1-based on the wire, `CONST_ME_DRAWBLOOD = 1` … `CONST_ME_DRAGONHEAD = 70` (C: const.h:12-85).
  IDs from 71 up are marked "New Effect Include" (custom, C: const.h:86 onward) and need the u16 DLL.
  **Plain 8.60 max = 70 per the source** (verify against the 8.60 Tibia.dat effect count).
- Missiles: `CONST_ANI_SPEAR = 1` … `CONST_ANI_CAKE = 42` (C: const.h:235-280). 44+ are "New Distance Include"
  (custom, C: const.h:282 onward). **Plain 8.60 max = 42.** Rust 8.0 passes every id; Rust 772 drops > 15 (R: codec/v772.rs:466-477).

### 5.8 Icons `0xA2` (C: const.h:461-479), u16
poison 0x1, burn 0x2, energy 0x4, drunk 0x8, manashield 0x10, paralyze 0x20, haste 0x40, swords 0x80,
drowning 0x100, freezing 0x200, dazzled 0x400, cursed 0x800, party buff 0x1000, PZ-block (red swords) 0x2000,
PZ (pigeon) 0x4000.
Width is the same as 8.0 (`icons_u16`). R: tfs-rust-core/src/player/inventory/equip_abilities.rs:86-98.

### 5.9 Fight / chase / secure (`0xA0` client→server)
Fight 1 attack / 2 balanced / 3 defensive (C: player.h:82-87; Lua player_fight_mode.lua:8-18). Chase 0/1. Secure 0/1.
These match 7.72/8.0.

### 5.10 Square colors / text colors
Square: `0x86` color byte, a palette index (black 0, brown 114, orange 198, yellow 210; C: const.h:416-424).
Text colors (C: const.h:433-459) are palette indices. Unchanged.

---


## 7. Other Rust sites that need an 860 arm

- R: tfs-rust-common/src/protocol_version.rs:14-16, 37-43, 92-143 (`V860`, `TryFrom`, `for_version`).
- R: tfs-rust-common/src/protocol_opcodes.rs:254-263 `is_supported`: 860 = 800 set + `0x79`-`0x7C` + `0x9E`
  (and keep `0x9B`-`0x9D` and `0xE7`).
- R: tfs-rust-net/src/codec/mod.rs:877-895 `Codec` enum / `from_version` (add `V860`, or a parameterised `V800`).
- R: tfs-rust-net/src/frame_coalesce.rs:19-28 (16 KiB cap with adler).
- R: tfs-rust-net/src/game_first_packet.rs:180-223 (RSA offsets 9 / 21) and :349-408 (inline creds + challenge).
- R: tfs-rust-net/src/game_parse.rs:299-310, 387-398, 434-456, 228-240 (`unreachable!` / version arms).
- `matches!(…, Codec::V800(_))` sites: tfs-rust-core/src/game_world/outfit.rs:64-131, 180, 249-255;
  tfs-rust-core/src/game_world/inventory.rs:67; tfs-rust-core/src/game_world/spectators.rs:816, 863;
  tfs-rust-core/src/item/look.rs:841; tfs-rust-core/src/login_out.rs:686-694;
  tfs-rust-core/src/container/ui.rs:1377; tfs-rust-core/src/player/inventory/load.rs:43;
  tfs-rust-net/src/map_description.rs:1504, 1523.
- `version().raw() == 800` that 860 should also take: tfs-rust-core/src/creature/death_defer.rs:62,
  tfs-rust-core/src/quest_log.rs:27, tfs-rust-core/src/formulas.rs:818-895 (8.0 tuning: decide per mechanic).
  `>= 800` that 860 should not take: tfs-rust-core/src/login_out.rs:741 (the GM `0x0B` tail).
  `version().raw() == 772` at tfs-rust-core/src/login.rs:544 and login_out.rs:751 are fine.

---

## Proposed ProtocolCaps for 860

Values checked against the real client are marked **client**, with the address from
[CLIENT_860_RECV.md](CLIENT_860_RECV.md) or [CLIENT_860_SEND.md](CLIENT_860_SEND.md).

Existing fields (R: tfs-rust-common/src/protocol_version.rs:50-89):

| Field | 860 | Basis |
|---|---|---|
| `adler_checksum` | **true** | client: frame validator `0x4f9270` (the challenge frame needs it too) |
| `prelogin_challenge` | **true** | client: the game login is only sent from the `0x1F` handler |
| `account_name_login` | **true** | client: login builder `0x415c70` |
| `session_key_login` | false | client: inline password in the RSA block |
| `item_mark_byte` | false | client: item reader has no mark byte |
| `item_animation_byte` | false | client: item reader has no animation byte |
| `creature_type_byte` | false | client: creature reader |
| `outfit_addons` | **true** | client: outfit reader |
| `outfit_mount` | false | client: no mount in any outfit |
| `speed_halved` | false | C: 4419-4432, 7085 |
| `stats_u64_experience` | false | client: `0xA0` reads u32 experience |
| `stats_capacity_u32` | **true** | client: `0xA0` reads u32 capacity |
| `skills_u16` | false | client: `0xA1` is 7 × (u8 level, u8 percent) |
| `icons_u16` | **true** | client: `0xA2` reads u16 |
| `move_creature_self_packet` | false (as 800) | C: 5480-5494 is TFS. The flag switches the whole TFS movement and tile-order model in Rust (`spectators.rs` `uses_cip_map_order`, kick, teleport range), and 8.60 is a CipSoft client like 8.0. The real client's self-move handling is not yet checked |
| `known_creature_limit` | 250 | C: protocolgame.cpp:2419 (client table size not checked) |
| `self_appear_opcode` | `0x0A` | client dispatcher `0x45c370` |
| `initial_buffer_position` | **8** | 2 length + 4 adler + 2 inner length |
| `xtea_length_slack` | **6** | same framing as 1098 |
| `hotkey_object_use` | true | ≥ 780 |
| `monster_invis_removes_from_tile` | true | ≥ 841 (`Updates/8.41` rev 231312) |

New fields needed:

```rust
/// `u8 stackpos` after the position in standalone `0x6A` add-thing. 0xFF = on top.
/// Client-checked for 860. First version: 841 (OTClient).
pub add_thing_stackpos: bool,

/// `AddCreature` appends `u8 guildEmblem` (0..3, unknown creatures `0x61` only) and
/// `u8 unpassable` (both `0x61` and `0x62`) after the party shield. `0x92` updates
/// unpassable. Client-checked. First version: 854 (OTClient; the wiki says war icons in 8.53).
pub creature_emblem_and_unpassable: bool,

/// The client sends `0xA1` attack and `0xA2` follow as `u32 id; u32 seq` (one shared
/// counter). Incoming `0xA3` reads a `u32` and cancels only if it is 0 or the current
/// counter. Client-checked. First version: 860 (OTClient).
pub attack_sequence: bool,

/// Talk modes and message classes are one enum 0..29 in the 8.60 client.
/// `0xAA` server→client: position for 1, 2, 3, 5, 19, 20; u16 channel for 7, 8, 13, 15, 17;
/// u32 time then text for 9; text only for 6, 10, 11, 12, 14. 4, 16 and 18 disconnect the client.
/// `0x96` client→server: receiver string for 6, 10, 14, 18; u16 channel for 7, 8, 13, 17.
/// First version: 840 (OTClient). Full table: CLIENT_860_RECV.md, CLIENT_860_SEND.md §5.
pub speak_class_table: SpeakTable,   // enum { V772, V860, V1098 }

/// `0xB4` message classes, same enum. Centre screen: 21 warning, 22 advance, 25 info.
/// Status bar: 23 event default, 24 status default, 26 status small (26 is not logged).
/// 18, 19, 20 and 27 are console only (colours unconfirmed). Above 29 the text is not
/// read and the stream breaks.
pub message_class_table: MessageTable, // enum { V772, V860, V1098 }

/// Largest outbound frame. The client receive buffer is 16394 bytes, so the outer
/// length field must be ≤ 16392, at least 12, and (len − 4) % 8 == 0. Client-checked.
pub max_coalesced_payload: usize,

/// NPC trade window: server `0x7A` open (u8 count, no NPC name), `0x7B` goods (u32 money),
/// `0x7C` close; client `0x79` look, `0x7A` buy (id, subtype, amount, ignoreCap,
/// inBackpacks), `0x7B` sell (…, not-sell-equipped), `0x7C` close. Client-checked.
/// First version: 820 (wiki).
pub npc_shop_classic: bool,

/// RSA block offsets in the first packet body: game 9, login 21. Client-checked.
/// After the password the login RSA block carries a 47-byte system-info block or 0xFF,
/// then random padding.
pub login_rsa_offsets: (u8, u8),     // (game, login): 860 = (9, 21)

/// Highest magic-effect and missile id (u8 on the wire). Tibia.dat: 70 effects, 42 missiles.
/// Id 0 fails a client check.
pub max_magic_effect: u8,
pub max_missile: u8,

/// `0x0B` gamemaster actions after self-appear: exactly 20 bytes for 860 (client-checked).
/// 8.0 sends 32. First version of 20: 850 (OTClient).
pub gm_actions_len: u8,

/// Two report packets in 860 (client-checked):
/// `0xE7` GM banishment keeps the 7.72 layout (`str name; u8 reason; u8 action; str comment;
/// u32 statementId; u8 ipBan`);
/// `0xF2` player report is `u8 type; u8 reason; str name; str comment`, then for type 0
/// `str translation`, for type 1 `str translation; u32 statementId`.
/// Server `0xF2` is a string that resets the client's report cooldown (green info text).
pub rule_violation_report_860: bool,

/// Rule Violations channel: server `0xAE` u16 channel, `0xAF` str name, `0xB0` str name,
/// `0xB1` empty; client `0x9B`-`0x9D`. Client-checked. Keep the 7.72 code for 860.
pub rule_violation_channel: bool,

/// Quest log `0xF0`/`0xF1` (from 790). Replaces `quest_log.rs:27 == 800`.
pub quest_log: bool,

/// Death dialog `0x28` with no payload (from 790). Replaces `death_defer.rs:62 == 800`.
pub death_dialog: bool,

/// Containers: max items in `0x6E` and largest slot index in `0x71`.
/// Rust 8.0 clamps to 36. Not checked against the client.
pub container_item_limit: u8,
```

Other client limits: outfit window `0xC8` count is u8 and must be 1–25, the current
outfit is always a look type (no item look); channel names up to 40 characters;
trade offers up to 100 items; VIP list up to 200. The server must not send `0x0F` or
`0x9E`: the client does not handle them and disconnects. `0x9E` is client→server
(close NPC channel).
