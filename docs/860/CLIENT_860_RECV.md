# Tibia 8.60 client (CipSoft) — server → client wire format, verified by RE

Target: `reference/860client/Tibia.exe` (PE32, image base 0x400000).
`Tibia — kopia.exe` is **byte-identical** to `Tibia.exe` (`cmp -l` → 0 differing bytes; no RSA/IP change).
Tibia.dat header: signature 0x4C28B721, items 11703, outfits 367, **effects 70, missiles 42**. Tibia.spr: 0x4C220594, 36386 sprites.

Analysis: `rea decompile-all` (Ghidra 12.2) and `objdump`. Addresses are virtual addresses in `Tibia.exe`. The client files were only read.

## 0. Anchors and primitives

| Thing | Address | Evidence |
|---|---|---|
| Packet dispatch (both phases) | `0x45c370` (Ghidra also splits a piece at `0x45c626`) | strings "unknown packet type during login" (xref 0x45c4db), "unknown packet type during game" (xref 0x45cb83), `.\Control.cpp`. Unknown opcode → C++ exception (client disconnects with a debug report). |
| Next opcode | `0x4f98a0` | returns u8, or -1 when the frame is exhausted (multiple messages per frame) |
| read u8 | `0x4f9a60` (→ 0x5587a0) | |
| read u16 LE | `0x4f9c00` (→ 0x558900) | |
| read u32 LE | `0x4f9da0` (→ 0x558a70) | |
| read string into fixed buffer `(buf, max)` | `0x4f9f40` (→ 0x558bf0) | u16 len + bytes. If `len >= max` the client **truncates silently** to max-1 chars but still consumes all `len` bytes (no desync). Overrun of the frame → assertion `Position<=Size-Length`. |
| read std::string (unbounded) | `0x4fa1e0` (→ 0x558e80) | u16 len + bytes |
| GetPosition | inline everywhere | `u16 x; u16 y; u8 z` |
| GetItem (`id` already read as u16) | `0x4011b0` | `u8` follows **only** if the type has flag 10, 11 or 5 (FUN_00500ec0(id,10/11/5)); no mark, no animation byte |
| GetCreature (marker already read as u16) | `0x40dff0` | 0x61 / 0x62 / 0x63, see below |
| Tile/thing list reader | `0x4172c0` | loop of u16: `>= 0xFF00` → skip count (`v - 0xFF00`) and end of tile; `0x61/0x62/0x63` → GetCreature; `0` → exception "client recieved field with type 0"; otherwise GetItem |
| Area reader | `0x417650(x0,y0,x1,y1)` | floors × columns × rows calling 0x4172c0 |

Flag numbers used by GetItem: 0 is "bank" (ground; confirmed by the 0x6D error "no bank as first object" using flag 0). 5/10/11 match the dat flag bytes 0x05 cumulative, 0x0A liquid container, 0x0B liquid pool (splash). The mapping of 5/10/11 to those names is **inferred** from the dat flag byte order, not traced through the dat loader.

### GetCreature `0x40dff0`
```
0x61 (unknown): u32 removeId; u32 id; str name(max 30 → ≤29 chars kept)
                u8 health%; u8 direction
                outfit: u16 lookType; if lookType==0: u16 lookTypeEx
                                      else: u8 head, body, legs, feet, addons   (no mount)
                u8 lightLevel; u8 lightColor; u16 speed
                u8 skull; u8 partyShield
                u8 guildEmblem            <-- only for 0x61
                u8 unpassable (bool)
0x62 (known):   u32 id; u8 health%; u8 direction; outfit; u8 light; u8 color; u16 speed;
                u8 skull; u8 partyShield; u8 unpassable          (no emblem)
                (if id unknown the same bytes are read and discarded)
0x63 (turn):    u32 id; u8 direction                     (nothing else)
```
0x63 is accepted by the shared reader, so it is accepted inside 0x6A, 0x6B, 0x64-0x69 tile lists and 0xBE/0xBF floors.
For 0x61, a lookType with an outfit pattern width ≠ 4 throws ("outfit has not all four directions").

## 1. Opcode table (game connection, state "game")

72 opcodes are handled in the game phase. The dispatcher is `0x45c370` (second switch).

| Op | Name | Read sequence | Handler |
|---|---|---|---|
| 0x0A | self appear / login OK | u32 playerId; u16 beat; u8 canReportBugs | 0x40d260 (dispatch also changes the client state) |
| 0x0B | GM actions | 20 × u8 (loop `i < 0x14`) | 0x40d430 |
| 0x14 | disconnect / error | str (dialog "Sorry"; then the client drops the connection) | 0x40d5f0 |
| 0x15 | FYI box | str | 0x40d7b0 |
| 0x16 | waiting list | str; u8 retrySeconds | 0x40d960 |
| 0x1E | ping | (empty); the client replies with 0x1E | 0x40db10 → 0x404b00 |
| 0x1F | login challenge | u32 timestamp; u8 random; then the client sends its login packet | 0x40dca0 |
| 0x28 | death | (empty); opens the death dialog | 0x40de50 |
| 0x64 | full map | pos; area(0,0)-(17,13) via 0x417650 | 0x417880 |
| 0x65 | map slice north | area row y=0 | 0x417a70 |
| 0x66 | map slice east | area column x=17 | 0x417c20 |
| 0x67 | map slice south | area row y=13 | 0x417dd0 |
| 0x68 | map slice west | area column x=0 | 0x417f80 |
| 0x69 | tile update | pos; tile thing-list (0x4172c0) ending in 0xFFxx | 0x418130 |
| 0x6A | add thing | pos; **u8 stackpos** (0xFF = put on top); u16 v; v∈{0x61,0x62,0x63} → creature else item(v) | 0x40e5e0 |
| 0x6B | update/transform thing | pos; u8 stackpos; u16 v; creature (incl. 0x63 turn) or item(v) | 0x418350 |
| 0x6C | remove thing | pos; u8 stackpos | 0x418960 |
| 0x6D | move creature | oldPos; u8 oldStackpos; newPos | 0x418f10 |
| 0x6E | open container | u8 cid; u16 id + item; str name(30); u8 capacity; u8 hasParent; u8 n; n × (u16 id + item) | 0x40e8f0 |
| 0x6F | close container | u8 cid | 0x40eb80 |
| 0x70 | add container item | u8 cid; u16 id + item | 0x40ed40 |
| 0x71 | update container item | u8 cid; u8 slot; u16 id + item | 0x40ef30 |
| 0x72 | remove container item | u8 cid; u8 slot | 0x40f130 |
| 0x78 | inventory set | u8 slot; u16 id + item | 0x40f310 |
| 0x79 | inventory clear | u8 slot | 0x40f4f0 |
| 0x7A | NPC shop open | u8 n; n × {u16 itemId; u8 subtype; str name(35); u32 weight; u32 buyPrice; u32 sellPrice} | 0x40f6a0 |
| 0x7B | player goods | u32 money; u8 n; n × {u16 itemId; u8 amount} | 0x40f900 |
| 0x7C | close shop | (empty) | 0x40fb60 |
| 0x7D | trade own offer | str name; u8 n; n × (u16 id + item); max 100 items (`99 < count` asserts at 0x4caed0) | 0x40fd00 |
| 0x7E | trade counter offer | str name; u8 n; n × (u16 id + item) | 0x40ff00 |
| 0x7F | close trade | (empty) | 0x410110 |
| 0x82 | world light | u8 level; u8 color | 0x4102a0 |
| 0x83 | magic effect | pos; **u8** effect | 0x410450 |
| 0x84 | animated text | pos; u8 color; str text(max 10 → ≤9 chars kept) | 0x410650 |
| 0x85 | missile | pos from; pos to; **u8** type (type 0 → assertion "Type>0" in 0x4e5930) | 0x410860 |
| 0x86 | creature square | u32 id; u8 color | 0x410a90 |
| 0x8C | creature health | u32 id; u8 percent | 0x410c60 |
| 0x8D | creature light | u32 id; u8 level; u8 color | 0x410e20 |
| 0x8E | creature outfit | u32 id; u16 lookType; lookType==0 ? u16 lookTypeEx : 5 × u8 (head, body, legs, feet, addons); **no mount** | 0x410ff0 |
| 0x8F | creature speed | u32 id; u16 speed | 0x411220 |
| 0x90 | creature skull | u32 id; u8 skull | 0x4113e0 |
| 0x91 | creature party shield | u32 id; u8 shield | 0x4115b0 |
| 0x92 | creature unpassable | u32 id; u8 bool | 0x411770 |
| 0x96 | text window | u32 windowId; **u16 itemId (no count/subtype byte)**; u16 maxLen; str text; str writer; str date | 0x411940 |
| 0x97 | house window | u8 kind; u32 windowId; str text | 0x411b40 |
| 0xA0 | player stats | u16 hp; u16 maxHp; u32 freeCap; u32 exp; u16 level; u8 level%; u16 mana; u16 maxMana; u8 mlvl; u8 mlvl%; u8 soul; u16 stamina | 0x411d00 |
| 0xA1 | player skills | 7 × {u8 level; u8 percent} | 0x411f70 |
| 0xA2 | player icons | u16 bitmask | 0x412130 |
| 0xA3 | cancel target | u32 seq (target is cleared only if seq==0 or seq==current attack seq) | 0x4122d0 |
| 0xAA | creature speech | u32 statementId; str name(30); u16 level; u8 mode; tail by mode (see §2); str text(512) | 0x412480 |
| 0xAB | channel list | u8 n; n × {u16 id; str name(30)} | 0x4129d0 |
| 0xAC | open channel | u16 id; str name(30) | 0x412bf0 |
| 0xAD | open private channel | str name(30) | 0x412db0 |
| 0xAE | rule-violation channel open | u16 channelId | 0x412f60 |
| 0xAF | rule-violation remove report | str name(30) (removes that reporter's entry from the RV channel) | 0x413130 |
| 0xB0 | rule-violation cancel | str name(30) (prints "%s has finished the request.") | 0x413330 |
| 0xB1 | rule-violation lock | (empty) (prints "Your request has been closed…") | 0x413520 |
| 0xB2 | create own private channel | u16 id; str name(**40**) | 0x4136f0 |
| 0xB3 | close private channel | u16 id | 0x4138b0 |
| 0xB4 | text message | u8 mode (must be ≤ 0x1D, else assertion `Mode>=0&&Mode<TALK_MODE_BEYONDLAST`); str text(512) | 0x413a80 |
| 0xB5 | cancel walk | u8 direction | 0x41a630 |
| 0xBE | floor up | (no own fields) then floor(s) via the tile reader: z→7: floors 5..0; z>7: one floor | 0x41aa30 |
| 0xBF | floor down | (no own fields) then floor(s): z→8: 3 floors; z>8 and <14: one floor | 0x41ac80 |
| 0xC8 | outfit window | u16 lookType; u8 head, body, legs, feet, addons (**always 5 bytes, no lookTypeEx branch**); u8 n (**1..25**, else assertion `In(AvailableOutfits,1,AVAILABLE_OUTFITS)`); n × {u16 lookType; str name(30); u8 addons}; **no mounts** | 0x413d70 |
| 0xD2 | VIP add | u32 guid; str name(30); u8 online (==1 → online); client max 200 VIPs | 0x414080 |
| 0xD3 | VIP login | u32 guid | 0x414270 |
| 0xD4 | VIP logout | u32 guid | 0x414420 |
| 0xDC | tutorial hint | u8 id | 0x4145d0 |
| 0xDD | minimap mark | pos; u8 icon; str desc(512) | 0x414780 |
| 0xF0 | quest log | u16 n; n × {u16 questId; str name(50); u8 completed} | 0x414980 |
| 0xF1 | quest line | u16 questId; u8 n; n × {str name(50); str description(200)} | 0x414b70 |
| 0xF2 | report answer (name UNCONFIRMED) | str text(512). Resets the client's report cooldown (`0x51d1a0(0)`; the report sender 0x4a3cf0 says "Report failed. Please wait…" within 600 s) and shows the text as mode 0x19 (green info, centre + console). | 0x414d70 |

Not handled in the game phase (→ "unknown packet type during game", disconnect): everything else, including **0x0F**, 0x20, 0x63 as a top-level opcode, 0x73-0x77, 0x80, 0x81, 0x87-0x8B, 0x93-0x95, 0x98-0x9F (**0x9E included**), 0xA4-0xA9, 0xB6-0xBD, 0xC0-0xC7, 0xC9-0xD1, 0xD5-0xDB, 0xDE-0xEF, 0xF3-0xFF.

Login-server phase (state 4, same dispatcher, first switch), for reference: 0x0A error str (0x40b9a0), 0x0B FYI str (0x40bb60), 0x14 MOTD str (0x40bd10), 0x1E/0x1F patch header u8 + u32 (0x40bee0 / 0x40c3c0), 0x20 patch data u16 len + bytes (0x40c810), 0x64 character list: u8 n; n × {str name(30); str world(30); 4 × u8 ip; u16 port}; u16 premiumDays (0x40ce70).

Receive buffer: 0x400A (16394) bytes, including the 2-byte frame length (0x4fb910: `0x400a - DAT_00795060`, assertion `BufferSize>0` on overflow). So a frame's u16 length must be ≤ 16392. Frame: u16 len; u32 adler32 (checked: "checksum is not correct"); XTEA body length must be ≡ 0 mod 8 and ≥ 8 ("packet size is too small even for one encrypted block"); then the inner u16 payload length (0x4f9270).

## 2. Talk modes (shared client enum, `TALK_MODE_BEYONDLAST` = 0x1E)

Names come from the client's own assertion strings (0x4073f0, 0x4077a0, 0x407c50, 0x54a6a0, 0x54af50); each value comes from the matching comparison.

| Value | Client name | 0xAA tail (server → client) |
|---|---|---|
| 1 | TALK_SAY | pos; text |
| 2 | TALK_WHISPER | pos; text |
| 3 | TALK_YELL | pos; text |
| 4 | TALK_TO_NPC | **rejected by 0xAA** (client → server only) |
| 5 | TALK_FROM_NPC | pos; text (also raises an NPC-channel event) |
| 6 | TALK_PRIVATE_MESSAGE | text |
| 7 | TALK_CHANNEL_CALL | u16 channelId; text |
| 8 | TALK_CHANNEL_MESSAGE | u16 channelId; text |
| 9 | TALK_GAMEMASTER_REQUEST | **u32 time** (shown as an age, `-time`); text |
| 10 | TALK_GAMEMASTER_ANSWER | text |
| 11 | TALK_PLAYER_ANSWER | text |
| 12 | TALK_GAMEMASTER_BROADCAST | text |
| 13 | TALK_GAMEMASTER_CHANNELCALL | u16 channelId; text |
| 14 | TALK_GAMEMASTER_MESSAGE | text |
| 15 | (name not recovered; channel highlight / orange) | u16 channelId; text |
| 16 | TALK_ANONYMOUS_BROADCAST | **rejected by 0xAA** (client → server only) |
| 17 | TALK_ANONYMOUS_CHANNELCALL | u16 channelId; text |
| 18 | TALK_ANONYMOUS_MESSAGE | **rejected by 0xAA** (client → server only) |
| 19 | TALK_ANIMAL_LOW (monster say) | pos; text |
| 20 | TALK_ANIMAL_LOUD (monster yell) | pos; text |
| 21 | TALK_ADMIN_MESSAGE | 0xB4 only: centre of screen + console |
| 22 | TALK_EVENT_MESSAGE | 0xB4 only: centre + console (+ event 0x39 under a condition) |
| 23, 24 | (status) | 0xB4 only: status bar + console |
| 25 | TALK_INFO_MESSAGE | 0xB4 only: centre + console |
| 26 | (status small) | 0xB4 only: status bar only, **not** written to the console |
| 0, 18-20, 27-29 via 0xB4 | — | console only (colour by mode; UNCONFIRMED colours) |

0xAA with any mode outside {1,2,3,5,6,7,8,9,10,11,12,13,14,15,17,19,20} throws "unknown talk mode" [bug0000649] (0x412480), so the client disconnects.

---

## Draft corrections (vs `docs/860/WIRE_860.md` §4.2-4.4, 5.1, 5.2, 5.7)

1. **0x6A stackpos** — Draft: `pos; u8 stackpos; thing`. Client: **confirmed**. 0xFF means "add on top" (`FUN_004e2d60`); any other value inserts at that index (`FUN_004e1ef0`). Evidence 0x40e5e0:
   `RD_U16();RD_U16();uVar5=RD_U8(); cVar1=RD_U8(); … sVar4=RD_U16(); if (sVar4==99||sVar4==0x62||sVar4==0x61) creature else item; if (cVar1==-1) FUN_004e2d60(...) else FUN_004e1ef0(...,cVar1)`.
2. **Guild emblem / unpassable** — Draft: emblem only if !known, then unpassable. Client: **confirmed**. 0x61: …skull; shield; emblem(+0xa0); unpassable(+0xa4). 0x62: …skull; shield; unpassable (no emblem). Evidence 0x40dff0 (0x61 path reads `+0x98`, `+0xa0`, then `LAB_0040e408: cVar2=RD_U8(); *(bool*)(+0xa4)=cVar2!=0`; the 0x62 path reads `+0x98` then `goto LAB_0040e408`).
3. **0x63 inside descriptions** — Draft: "There is no 0x63 variant inside creature descriptions." Client: the shared creature reader **accepts 0x63** (u32 id; u8 direction) wherever a thing can appear (0x6A, 0x6B, tile lists 0x4172c0). The draft's claim is still true of the C++ server, but sending 0x63 there is legal. Evidence 0x40dff0 `if (param_1 != 99) return 0; uVar4=RD_U32(); … *(+0x50)=RD_U8();`.
4. **0xA0 stats** — Draft: u16 hp/max, u32 cap, u32 exp, u16 level, u8 %, u16 mana/max, u8 ml, u8 ml%, u8 soul, u16 stamina. Client: **confirmed exactly**, no trailing fields. Evidence 0x411d00: `RD_U16 RD_U16 RD_U32 RD_U32 RD_U16 RD_U8 RD_U16 RD_U16 RD_U8 RD_U8 RD_U8 RD_U16`. (Capacity units and the exp clamp are not visible on the client side: UNCONFIRMED.)
5. **0xA1 skills** — 7 × (u8 level, u8 percent): **confirmed** (0x411f70 `for(i<7){RD_U8();RD_U8();}`).
6. **0xA2 icons** — u16: **confirmed** (0x412130).
7. **0x83 / 0x85 widths** — u8 effect, u8 missile: **confirmed** (0x410450, 0x410860). Limits: missile type 0 asserts ("Type>0", 0x4e5930) and effect type 0 asserts at draw time ("Effect.Type > 0", 0x4e62f0). No upper-bound check on the parse path. Tibia.dat defines 70 effects and 42 missiles, so the draft's max 70 / 42 matches the data. What the client does with an id above that (a generic `In(Type,ObjectProperties->low(),high())` assertion exists at 0x500ec0) is **UNCONFIRMED**.
8. **0xAA speech** — Draft: field order is right (u32 statementId; str name; u16 level; u8 type; tail; text). Corrections and additions:
   - **Type 4 (PRIVATE_PN), 16 and 18 are rejected** by the client: a server that sends them causes a disconnect.
   - **Type 9 (GM request) carries a u32 time** before the text (the draft only had this as [EXT]; now confirmed).
   - Types 10 and 11 carry no tail (text only).
   - Type 15 has a u16 channel tail.
   - Types 19/20 carry a position.

   The full table is in §2. Evidence 0x412480: `switch(mode){case 1,2,3,5: pos; case 6,0xc,0xe: -; case 7,8,0xd,0xf,0x11: RD_U16; case 9: RD_U32; case 10,0xb: -; case 0x13,0x14: pos; default: throw "unknown talk mode"}`.
9. **0xB4 text message** — Draft: `u8 class; str`. Client: **confirmed**, and **class must be ≤ 29 (0x1D)**, otherwise an assertion causes a disconnect. Centre-screen classes are 21, 22 and 25. Status-bar classes are 23, 24 and 26; class 26 is *not* logged to the console. Evidence 0x413a80: `if (0x1d < uVar2) { "Mode>=0&&Mode<TALK_MODE_BEYONDLAST" … throw }`. The draft's numbers 18-27 are all in range. Console colours are UNCONFIRMED.
10. **0x7A / 0x7B / 0x7C** — **confirmed**: 0x7A `u8 n; {u16 id; u8 subtype; str name(≤34 kept); u32 weight; u32 buy; u32 sell}` (0x40f6a0). 0x7B `u32 money; u8 n; {u16 id; u8 amount}` (0x40f900); the Rust u64 money would desync. 0x7C empty (0x40fb60). The fluid subtype is kept as is and coloured only when drawn (0x5067a0 → 0x4fec60: 2|10 purple, 5|11 red, 3|4|7|13|16|17 brown, 8|12|14 yellow, 9|15 white, 6 green), so it is the CipSoft fluid type (mana 10, wine 2), not TFS's index table.
11. **0x7D-0x7F trade** — **confirmed** (`str; u8 n; n×item`; 0x7F empty). New: the client caps an offer at 100 items (assertion at 0x4caed0, `99 < count`).
12. **0x9E (close NPC channel)** — **not handled** by the 8.60 client. Sending 0x9E causes a disconnect ("unknown packet type during game"). The draft's table does not list it, but the task brief asked about it.
13. **0xA3 cancel target** — **confirmed u32**. The client clears the target only if the value is 0 or equals its current attack sequence (0x4122d0 `iVar1=RD_U32(); if (iVar1==0 || iVar1==DAT_0063da40) FUN_0045d810(0);`).
14. **0x0A self appear** — **confirmed** `u32 id; u16 beat; u8 canReportBugs` (0x40d260).
15. **0x0B GM actions** — the draft says only "verify". Client: **exactly 20 bytes** (0x40d430 `for(i=0;i<0x14;i++) RD_U8()`). The Rust 8.0 path that sends `0x0B` + 32 bytes would desync on 8.60; send 20 bytes or nothing.
16. **0x0F** — **not handled** by the 8.60 client (in neither phase).
17. **0x14 / 0x16 / 0x1F / 0x28** — **confirmed**. 0x14 is a str. 0x16 is str + u8. 0x1F is u32 timestamp + u8 random (0x40dca0). 0x28 has no payload (0x40de50).
18. **0xC8 outfit window** — Draft: "outfit current (no mount); u8 n; …". Client correction: the current outfit is **always `u16 lookType` + 5 × u8**. There is **no lookTypeEx (u16) branch**, unlike creature descriptions and 0x8E. Also **n must be 1..25** (assertion `In(AvailableOutfits,1,AVAILABLE_OUTFITS)`, causing a disconnect for 0 or more than 25). There are no mounts. Evidence 0x413d70: `RD_U16; RD_U8×5; n=RD_U8; if(!In(n,1,0x19)) throw; for n {RD_U16; RD_STR(,0x1e); RD_U8}`.
19. **0x8E / 0x8F / 0x90 / 0x91 / 0x92 / 0x86** — **confirmed**: outfit has no mount (0x410ff0), speed u16 (0x411220), skull u8 (0x4113e0), shield u8 (0x4115b0), unpassable u8 bool (0x411770), square u32 + u8 (0x410a90).
20. **0x96 text window** — the draft's note is **confirmed**: the client reads only `u16 itemId` (no count/fluid byte). A stackable written with `write_item_template` would desync (0x411940 `RD_U32; RD_U16; RD_U16; str; str; str`).
21. **0xAE-0xB1 rule-violation** — Draft: "not emitted by C", no layout. Client: **all four are handled**. 0xAE `u16 channelId`; 0xAF `str name`; 0xB0 `str name`; 0xB1 empty (0x412f60 / 0x413130 / 0x413330 / 0x413520).
22. **0xB2** — the name buffer is 40 (`RD_STR(,0x28)`), not 30 as for the other channel opcodes. Layout `u16 id; str name` is **confirmed**.
23. **0xF0 / 0xF1 quest log** — **confirmed** (0x414980, 0x414b70). Quest name buffer 50, mission description buffer 200 (longer text is truncated client-side).
24. **0xD2-0xD4 VIP** — **confirmed** (`u32; str(30); u8 online==1` / `u32` / `u32`). The client keeps at most 200 VIPs.
25. **0xF2** — **missing from the draft**. The client handles it as `str text`: it resets the report cooldown and shows the text as a green info message (0x414d70). Its official name is UNCONFIRMED.
26. **0x0B as its own opcode** — missing from the draft table; it is only mentioned in the 0x0A notes. See item 15.
27. **Item serialization (§4.1)** — **confirmed**: u16 id + u8 only for stackable/fluid/splash flags; no mark or animation byte (0x4011b0).
28. **Max incoming frame** — new: the client receive buffer is 16394 bytes including the 2-byte length, so frame length must be ≤ 16392 (0x4fb910).
29. **Opcodes listed in the draft but not handled by the client** — none. Every opcode in the draft table §4.2 has a handler. 0xAE-0xB1 are handled even though the draft marks them "not emitted".
