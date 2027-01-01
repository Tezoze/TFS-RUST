# Changelog

## 2.0.0 — 2027-01-01

1.0.0 was a server for one client. 2.0.0 runs servers for 7.72, 8.0, 8.60 and 10.98, each chosen with `clientVersion` in `config.lua`. Login port 7171, game port 7172.

In short:

- **Clients.** 8.0 and 8.60 have their own protocol, items, spells, monsters and NPCs. 10.98 builds on 8.60 and adds the Market, the Store and mounts; it is the newest and least tested one. 7.4 rules on the 7.72 client are a work in progress.
- **7.72.** A parity lab compares this server with the original one, step by step and packet by packet, and a fuzzer looks for more differences. What they found is fixed in every part of the game.
- **Safety.** Ordered saves, no duplicated items after a crash, copies of the database every 6 hours with `--backup` and `--restore`, and one server per database.
- **Your own content.** Spells, food, tools and rules are read from `data/`; about 130 more Lua functions; `--check-data` finds mistakes before the start.
- **Operators.** A dashboard with the server's health, economy, security and alerts.
- **Windows.** A package that needs only MariaDB or MySQL.

Updating from 1.0.0: copy your database first, and start from the new `config.lua.dist`. A value the server cannot use now stops the start. `rateSkill` and `rateLoot` work, where the old template's 3 and 2 did nothing. `!buyhouse`, `!leavehouse` and `!sellhouse` are off unless `houseCommands = true`. Move your own scripts over one at a time; many files of `data/` moved or are gone.

### Windows

- 2027-01-01 — The release has a zip for Windows: the program, `data/`, the migrations, `start-server.bat`, which also starts the server again after the daily save, and a README with the first steps. It needs MariaDB or MySQL and nothing else.
- 2027-01-01 — On Windows, closing the server's window or shutting Windows down saves everyone first, as Ctrl+C does. Before, everybody online fell back to their last save. Windows gives a program about 5 seconds for it, so Ctrl+C stays the safe way on a busy server.

- 2027-01-01 — Skill levels need the same number of tries on Windows as on Linux. A rounding difference made some levels one try shorter or longer.

### 7.72 parity lab

- 2026-12-07 — New `crates/tfs-rust-parity`: each scenario runs on the 7.72 decompile and on this server, and the two traces (ToDo heap, random draws, world state and every packet byte) must match. Decompile traces are committed, so CI replays all scenarios on every pull request. The server's random numbers now come from an exact glibc `rand()`, so a seeded world rolls what 7.72 rolls.
- 2026-12-08 — The lab grew to 242 scenarios across walking, chasing, combat, spells, runes, monsters, NPCs, PvP, items, food and world types.
- 2026-12-09 — One scenario per 7.72 `moveuse.dat` Use, step-on and step-off rule. The hand-written scripts are measured against them; the reports in `expected/` list where they still differ. Disputes between fusion32's decompile and the original 7.72 binary are settled by the binary.
- 2026-12-22 — `parity fuzz` runs random scenarios on the decompile and this server at once and shrinks each difference to the few lines that cause it; `parity versus` compares single scenarios live. Both need a local oracle, so CI does not run them.
- 2026-12-23 — The fuzzer also makes monster homes that respawn, near the players and out of their way, and players who wear coloured lights, cast the light spells and move worn objects between slots. Its players know most of the spells they cast, and it casts all 66 of them.
- 2026-12-30 — `parity fuzz-throws` runs random object moves only: floor, body slots, bags in bags, every count, closed windows, walls and holes.

### 7.72 gameplay matched to the decompile

Each change cites the decompile and has a lab scenario that went from different to matching.

- 2026-12-07 — Relogging keeps spell and multiuse exhaust, mutes and the trade-channel wait. Deleting a corpse or bag frees its contents and closes its windows.
- 2026-12-07 — Monster chases: targets kept until the idle checks drop them, out-of-reach targets kept until the next swing, actions sent mid-step wait out the step, loot rolled in `.mon` order, and spectators updated in 7.72 order.
- 2026-12-07 — Spells, conditions and runes: one damage roll per cast, 7.72 area and beam tile order, exhaust times, conjuring in place, and poison field rings. Monster homes draw their respawn delay as 7.72 does.
- 2026-12-07 — Death, level changes and logout send their packets in 7.72 order. A logged-out body stays until the next creature pass.
- 2026-12-07 — PvP skulls and protection-zone locks follow 7.72, and players start in secure mode. NPCs sleep until someone comes near, are paid their `Price` when buying from players, and hand out goods through `CreateAtCreature`.
- 2026-12-08 — Monster spells run in `.mon` order inside the idle stimulus, with Strength, Outfit and Invisible spells, paralyze and all summoning races. Monsters push and trample like 7.72. Distance monsters keep range and dance; weak monsters flee.
- 2026-12-08 — Player movement: queued turns, auto-walk packet limits, cancel and stop timing, ground speeds, stairs, climbing boxes, haste, item moves, throws and pushes. Players under parcels can't be pushed.
- 2026-12-08 — Non-PvP and PvP-enforced worlds. A moved container closes the windows of viewers who can no longer reach it.
- 2026-12-08 — Food is native: being full stops the use. Regeneration sends hit points and mana as separate updates. Trades stop at the first failed move and never merge stacks. Login and new creatures are placed by the 7.72 free-field search, with no stray random draws.
- 2026-12-09 — Where the original binary differs from fusion32's decompile: the unjust-kill day is 86400 s, monsters roam from their spawn point, the push wait uses the pushed creature, NPC clocks are 12-hour, drunk steps map E, W, S, N, ranged attacks try the wand first, and summons credit their master first.
- 2026-12-09 — Native Challenge, Heal Friend, trap collisions, house spells (`aleta sio`, `aleta som`, `aleta grav`, `alana sio`) and gamemaster teleports (`alani`, `alani sio`, `alani hur`).
- 2026-12-22 — Fire, energy and poison fields under 5 seconds old deal half damage between players, on the first hit and on every tick. Applies to all versions. Lab scenarios: `pvp_field_*`.
- 2026-12-22 — Healing runes heal one creature instead of everybody on its tile: yourself if you stand there, otherwise the one you used it on, or the one on top. Applies to all versions. From `UseMagicItem` in both decompiles; no lab scenario yet.
- 2026-12-22 — Spells you cast on yourself (`exura`, `exura gran`, `exura vita`, `exana pox`, magic shield, light, invisibility) no longer reach others on your tile. Paralyze and convince creature runes take the creature that has been on a shared tile longest, whichever you clicked; damage runes still hit everybody there. Applies to all versions. From `CastSpell` and `UseMagicItem` in the decompile; no lab scenario yet.
- 2026-12-22 — Stop ends following and attacking. The swing that is due still lands, then the player stands still until the next order; before, the follow or attack went on. Applies to all versions. Lab scenarios: `stop_while_following`, `stop_while_attacking`, `stop_while_shooting`.
- 2026-12-22 — Monsters that keep their distance attack a target exactly 8 squares away in the 7.72 rhythm instead of deciding again too early. Applies to all versions. Lab scenario: `dist_start_at_eight`.
- 2026-12-22 — A monster or player that changed while you could not see it (health, outfit, light, speed, skull) shows its current state when it comes back into view. Lab scenario: `known_creature_outdated`.
- 2026-12-22 — A monster shoving a body that died in the same beat moves it once, instead of sending the same move up to 100 times. Lab scenario: `monster_kicks_dead_body`.
- 2026-12-22 — Runes reach 7 squares in every direction (5 north and south before), the magic level is checked after that, and a rune use that fails also starts the one-second wait. Lab scenarios: `rune_reach_seven`, `rune_low_level_exhausts`.
- 2026-12-22 — "There is no way" always stops the client's walk first. A stop during a blocked step still lets the player's next action run, and no longer sends a second stop after "You are exhausted". Lab scenarios: `no_way_*`, `stop_at_blocked_step`, `stop_while_exhausted`.
- 2026-12-22 — Using an object on a creature: nothing is answered when the creature is gone or out of view, a missing object no longer drops the walk, and a container opens in window 2. Lab scenarios: `useon_*`.
- 2026-12-22 — Attacking or following a creature that is gone clears the target square, a failed trade offer no longer leaves an attack stopped, and a teleport that changes x and y delays the next step like a diagonal one. Lab scenarios: `attack_gone_creature`, `attack_nothing`, `follow_gone_creature`, `trade_missing_object`, `teleport_step_delay`.
- 2026-12-22 — A monster whose target got more than 8 squares away drops it at its next swing and does not turn to it. A dead player gets no more light updates. Lab scenarios: `monster_loses_far_target`, `death_no_light_update`.
- 2026-12-22 — Monsters and NPCs no longer walk into a fire, energy or poison field that appears on their path, unless the monster is immune or in panic. Lab scenario: `monster_refuses_new_field`.
- 2026-12-22 — A summon waits when its master's target is dead or gone, instead of wandering off a second early. Lab scenario: `summon_waits_for_gone_target`.
- 2026-12-22 — When you fall through a trapdoor, monsters react once, to where you landed, and wait for their next swing. A monster shoved onto the square it was walking to thinks again on the next beat. Lab scenarios: `trapdoor_fall_told_once`, `trapdoor_push_told_once`, `monster_shoved_onto_its_step`.
- 2026-12-22 — Looking at a square outside the client's view gets no answer. Lab scenario: `look_out_of_view`.
- 2026-12-22 — Dragging something onto its own square or slot answers as in 7.72: an item comes back on top of the pile, a stack can be split there, a creature or a fixed object is refused, and dragging a creature delays your next attack. Before, nothing happened. Lab scenarios: `own_square_*`, `own_slot`.
- 2026-12-22 — The chase mode can be changed while following, and holds for the next attack. Lab scenarios: `follow_chase_mode`, `chase_mode_after_follow`.
- 2026-12-22 — A follow or attack on a creature that just died lasts until its body leaves the map, so "Target lost" no longer comes a moment too early. An attack refused by a protection zone or the like holds the player up for a moment instead of a second, and a refused action waits for the step in progress. Lab scenarios: `follow_dead_target`, `attack_refused_yields`, `yield_waits_out_step`.
- 2026-12-22 — Using the ground under an object, or taking a floor tile someone stands on, says "Sorry, not possible." Lab scenarios: `use_under_object`, `move_floor_tile`.
- 2026-12-23 — Monster respawn times are drawn in whole seconds, as in 7.72: each second from half the spawn time to the full time is equally likely. Before, the longest time practically never came up. Applies to all versions. Lab scenarios: `home_respawn_delay`, `home_blocked_retry`.
- 2026-12-23 — The light around a player mixes the colours of the light spell and everything lit in the body slots, as in 7.72. Before, the brightest one alone set the colour. Applies to all versions. Lab scenarios: `light_blend_items`, `light_blend_spell`.
- 2026-12-23 — Monsters no longer act early when somebody moves near them: one that keeps its distance waits for its next turn when its target steps behind a wall, and a sleeping one is not woken by a wild monster walking up. A dead player no longer starts a chase. Applies to all versions. Lab scenarios: `distance_fighter_behind_rock`, `sleeper_ignores_wild_monster`, `dead_player_target_walks_off`.
- 2026-12-23 — A rune aimed behind a wall always answers "You cannot throw there", without a puff, before exhaustion, magic level or the rune's own range is checked. Applies to all versions. Lab scenario: `rune_blocked_line`.
- 2026-12-23 — Moving an object between a body slot, a bag and the floor sends the free capacity once the object has arrived, so the client no longer shows a wrong number for a moment. Applies to all versions. Lab scenarios: `hand_into_own_bag`, `out_of_own_bag`.
- 2026-12-23 — A player who chases and throws their last spear walks up to the target at once, instead of standing still until the next throw would be due. Applies to all versions. Lab scenario: `throw_last_spear_chasing`.
- 2026-12-23 — Dropping a stack on a full stack of the same kind in a hand is refused with "There is not enough room"; before, the two stacks changed places. Applies to all versions. Lab scenario: `stack_onto_full_stack`.
- 2026-12-23 — Rule violation requests made in the same second are listed in the original's order. Applies to all versions. Lab scenario: `rule_requests_same_round`.
- 2026-12-23 — A respawning monster no longer shows a puff, and one that left its home gets no more turns before it vanishes. Applies to all versions. Lab scenarios: `home_respawn_seen`, `strayed_monster_waits_for_removal`.
- 2026-12-23 — Dragging a worn object onto a taken slot is refused with the original's answer; before, some pairs changed places, or the other object went into the dragged bag. An object that does not fit a slot no longer pushes out what is worn there. Applies to all versions. Lab scenarios: `slot_onto_taken_slot`, `bag_swapped_from_its_bag`.
- 2026-12-23 — A full stack dropped on coins or items of another kind stays one stack; before, it was split in two. Applies to all versions. Lab scenario: `stack_dropped_on_other_kind`.
- 2026-12-23 — The window of an open bag that changes its slot is sent once, not twice. Applies to all versions. Lab scenario: `open_bag_changes_slot`.
- 2026-12-23 — A fleeing monster that gets away to a diagonal square walks there in straight steps where it can, instead of one slow diagonal step. Applies to all versions. Lab scenario: `flee_to_a_corner_square`.
- 2026-12-23 — The fields of a fire, poison or energy wall thrown diagonally appear in the original's order. Applies to all versions. Lab scenario: `wall_rune_diagonal_order`.
- 2026-12-23 — When somebody moves an object away just before you use, move or turn it, you get "Sorry, not possible" instead of walking after it. Applies to all versions. Lab scenario: `object_moved_before_use`.
- 2026-12-23 — On a non-PvP world, area spells of players no longer hurt other players or their summons, nor do spells of a player's summon; before, only runes and attacks were checked. Applies to all versions. Lab scenario: `spell_area_nonpvp`.
- 2026-12-23 — After the last spear is thrown, an item that lands in the empty hand (made arrows or food, or picked up) no longer delays the next attack by two seconds, unless it is a weapon. Applies to all versions. Lab scenario: `item_after_last_throw`.
- 2026-12-23 — Healing spells leave a player alone who has just died and still lies on the map. Applies to all versions. Lab scenario: `heal_dead_body`.
- 2026-12-23 — Poison, fire or energy that goes on after whoever caused it has left the game no longer wakes the monster it burns. Applies to all versions. Lab scenario: `poison_of_a_gone_caster`.
- 2026-12-23 — Dragging a creature delays your next attack by two seconds even when it has stepped away in the meantime. Applies to all versions. Lab scenario: `failed_push_delays_attack`.
- 2026-12-23 — When a player dies, the windows on the bag that goes into the corpse close, and those on bags inside it; before, they stayed open next to the corpse. Applies to all versions. Lab scenario: `death_closes_bag_windows`.
- 2026-12-23 — When invisibility runs out, what is near takes notice: a sleeping monster wakes at its own, for a moment. Applies to all versions. Lab scenarios: `invisible_sleeper_wakes`, `invisible_player_shows_up`.
- 2026-12-23 — `exana ina` shows its effect on squares without a floor too. A monster that swings at a target which has got out of its reach keeps that player in combat. Applies to all versions. Lab scenario: `invisible_player_shows_up`.
- 2026-12-23 — A field that does not hurt peaceful players puffs once for each object on a square when it lands on them or they walk into it, and a field rune thrown at your own feet shows its missile. Applies to all versions. Lab scenario: `field_harmless_puffs`.
- 2026-12-23 — Monsters walk onto open trapdoors and pitfalls, and fall down, instead of going around them. Applies to all versions. Lab scenario: `monster_steps_on_open_trapdoor`.
- 2026-12-23 — Stepping off a depot switch takes the depot out of the open windows before the step, as in 7.72: windows on the chest and the bags in it close at once, and the locker's own window loses the chest. Applies to all versions. Lab scenarios: `depot_left_open_locker`, `depot_left_open_chest`.
- 2026-12-23 — A hit on an invisible monster sends its outfit twice, first still empty and then its own, as in 7.72. Applies to the versions that keep an invisible monster on the screen. Lab scenario: `stalker_hit_shows_up`.
- 2026-12-23 — Quest chests give their rewards again. The item id change of 26 September had also rewritten the quest numbers in `quests.lua`, so only the Annihilator worked and 23 chests on `forgotten` gave the reward of another quest. Applies to all versions. A character that opened one of those 23 keeps the wrong quest value. Every reward is now checked against the original map file. Amulets, rings and other things with charges that lie inside a reward bag have their charges, without which they protected nobody; the cup and the jug of quest 20 are empty instead of full of water.
- 2026-12-30 — A stealth ring hides from monsters and an energy ring shields with mana for as long as they are worn. Before, both stopped working after one second. Applies to all versions. Lab scenarios: `fuzz_*`.
- 2026-12-30 — Monsters wake and sleep as in 7.72: sleepers wake for a player's summon and for a creature that becomes visible, one after the other in map order, and a monster too far from home goes to sleep. An empty home fills again when a player stands near. Applies to all versions. Lab scenarios: `fuzz_*`.
- 2026-12-30 — Monsters walk and fight as in 7.72: a monster in panic walks through fire and does not turn while it flees; a challenged monster ends the blow it had begun before it turns to the new target; a summon follows the target of its master and kicks boxes if the master can; drunk monsters stagger; monsters fall through an open trapdoor; the skill a monster learned in a fight counts for its defence. Applies to all versions. Lab scenarios: `fuzz_*`.
- 2026-12-30 — Monsters that push others aside do it as in 7.72: in the order north, south, west, east, never into their own row or column and never onto a field. The pushed one pushes in turn what stands in its way, and dies if there is no room. Applies to all versions. Lab scenarios: `fuzz_*`.
- 2026-12-30 — Changed looks and invisibility are one timer, as in 7.72: a chameleon rune, a creature illusion and the invisibility spell follow each other, and a stealth ring, by the original's rules. Whoever comes into view later sees the changed look too. Applies to all versions. Lab scenarios: `illusion_*`.
- 2026-12-30 — Walking: a route may cross an open trapdoor, and one through a house without an invitation stops at its door; a walk goes on after a refused trade, move or attack; a click on something out of reach on the square the player already walks to is dropped; a pushed creature waits for the end of its step; nobody staggers in the second after drunkenness. Applies to all versions. Lab scenarios: `fuzz_*`.
- 2026-12-30 — Damage and conditions: a bear trap and other physical damage of the map go through armor; protection of an amulet or ring counts only on the body slot it is made for; a weaker light leaves a stronger one alone; poison of a creature that is gone has no murderer; timers run and end in the original's order. Healing on a non-PvP world reaches only players and their summons. Applies to all versions. Lab scenarios: `fuzz_*`.
- 2026-12-30 — Parties, chat and trade: an invitation outlives the death or logout of the leader and the guest, and has no limit; a party founded again by the same leader counts as the same one for skulls; on 7.72 a line for a channel the player is not in is said aloud; a trade is cancelled when the bag of the object is dropped. Applies to all versions. Lab scenarios: `fuzz_*`.
- 2026-12-30 — Objects: a queued move takes the object although it became another type while the player walked to it; food is eaten and a letter opened whatever it is used on; several things that vanish in the same round do so in the original's order. NPCs of the races that nobody can push, such as djinns, stay where they are. Applies to all versions. Lab scenarios: `fuzz_*`.
- 2026-12-31 — Druids can cast Animate Dead, as in 7.72. Before, Ursula took their 1200 gold for a spell that only sorcerers could cast. Applies to 7.72 and 8.0.

### Item rules

- 2026-12-09 — The 7.72 tile and lever rules were briefly generated as Lua from `moveuse.dat`. That was rolled back the same day: the hand-written scripts in `data/scripts/actions` and `data/scripts/movements` are back. The lab keeps one scenario per `moveuse.dat` rule as a check on those scripts, and it now loads the movement scripts and the map editor's action and unique ids.
- 2026-12-22 — `items.ron` matches the 7.72 `objects.srv`. Mountains block players again; an old workaround had left 37 mountain types walkable on 7.72, 7.4 and 10.98. For every version: closed doors 4912 and 4913 stop shots and throws, the searing fire burns down through all its stages (21 seconds instead of 17), and using a purple, green, blue, grey or red tome opens no text window. Plain use on a rope spot always hits the spot, so a corpse or bag on it has to be moved before you can open it; 7.4 is unchanged there. The new test `items_match_objects_srv` compares all 4,990 types when `objects.srv` is available.
- 2026-12-29 — On 8.0 and 8.60 the server stacks the things on a field as the client does. 216 items of 8.0 and 268 of 8.60 were wrong, such as small stones and closed doors, and stepping off a small stone crashed the 8.00 client. A door that opens or closes now takes its new place in the stack. 7.72 keeps its order.
- 2026-12-31 — On 8.0 and 8.60, the client no longer crashes when a player leaves an open quest or level door that closes behind them. The server named the player's place in the stack from before the door closed. Walking, pushes, teleports and logout are fixed, and so are scripts that change something on the field as a player steps off. A test leaves every such door in all four ways, on 7.72, 8.0 and 8.60.
- 2026-12-31 — On 8.60, creatures that share a square are counted oldest first, as the client does. Before, when one of them walked off, the client could move the wrong one. A creature that appears on a square with a pool also gets its right place.
- 2026-12-29 — On 8.0, hunting spears stack, as the 8.00 client has it. The client crashed whenever one came into view: it expects a count that the server did not send. A test compares this for every item of 8.0 and 8.60 (`tools/items-860/stack_order.py`).
- 2026-12-29 — On 8.0 and 8.60 the server no longer sends a number the client lacks, which stopped it: effects and missiles are left out, and an unknown creature look is shown as a citizen. Scripts and gamemasters cannot create an item that the client does not have, such as an emerald sword on 8.0. The server's log names the item.
- 2026-12-27 — What decays on the map does so from the start of the server, as in 7.72: fires that go out and light up again, spike traps, pools and burnt-down torches stood still. Loot rots on a living monster too, so an old minotaur mage has no fresh dead snake. A decaying thing that becomes another one gets the whole time of the new one. Lab scenario: `monster_loot_decays_772`.
- 2026-12-24 — An item that runs out, and that an NPC or a script puts into a player's empty hand, runs out from then on, as in the original 7.72 server. Before, it waited until it was moved or the player logged in again. Applies to all versions.
- 2026-12-28 — A map object with a unique id can no longer be moved by players, as in TFS. Applies to all versions.
- 2026-12-30 — `getOutfit` gives the look of a player under a running outfit condition, such as a disguise. Before, it gave the look underneath. Applies to all versions.
- 2026-12-30 — A condition can raise the fishing skill. Before, `CONDITION_PARAM_SKILL_FISHING` was ignored. Applies to all versions.
- 2026-12-30 — An item dropped on its own place in a backpack or bag goes to the front, as in 7.72, unless the container is full. Before, "There is not enough room" came. Applies to all versions. Lab scenario: `within_own_bag`.
- 2026-12-30 — Moving objects, found by the throw fuzzer: an object can be dragged from the floor to the 17th and later places of an open container; a stack thrown on a pile without room for all of it lies on top as its own stack; the "up" arrow of a worn bag refuses, as the body slot is taken; "anywhere" on the body passes over taken slots; an object under another loose one cannot be opened (not in 7.4); refusals for taken slots and closed windows have the original's text. A life ring sends the player's data for health, mana and round.
- 2026-12-24 — A quest chest gives its reward while the player's quest value is 0, as in 7.72, so an NPC can let a player fetch a lost quest item again. Applies to all versions.
- 2026-12-24 — An NPC who asks for more than 500 of an item takes all of them. Before, 500 were taken and the player got the reward. Applies to all versions.
- 2026-12-29 — An NPC file without a speed gets 10, as most NPCs of 7.72 have. It got 100, the usual number of TFS, and walked almost three times as fast. The converters of TFS NPC files change the number too. Applies to all versions.
- 2026-12-29 — 8.0 has its own monsters now: 128 new ones, such as the pirates, the quaras, the monsters of the ice islands and the 30 fighters of the Barbarian Arena, and 52 of 7.72 with the loot of 7.8 to 8.0. 8.60 has 63 more, such as the arena, the bosses of The Pits of Inferno and the vampire lords. No map or raid places them yet.
- 2026-12-31 — Lavaholes and magic pillars on 8.0, and lavaholes, hell holes, pillars, deaththrowers and the Eye of the Seven on 8.60, stand still. Before, they walked about slowly.

### Saves and stability

- 2026-12-31 — A far teleport onto a depot switch no longer stops the client. The player hears of the move before the switch lights, as in 7.72. Applies to every version.
- 2026-12-29 — A map refresh keeps what startup scripts did: the numbers they give to levers, doors and chests, and the things they take away. It undid them until the next restart. With `persistMapItems` on it still does.
- 2026-12-07 — All player saves go through one ordered queue, so an older snapshot can never overwrite a newer one. A completed trade saves both players in one transaction. Shutdown, reboot and Ctrl+C save everyone again, and a crash saves everyone before exiting without committing a half-finished step.
- 2026-12-07 — Players are saved on logout and at server save, as in 7.72. The periodic online save is kept behind a config flag, off by default. House items and their owners are saved together, closing a crash dupe.
- 2026-12-07 — Lua database queries no longer block the game thread. Login limits per IP, a handshake timeout and a wrong-password lockout were added, and each connection may queue at most two game packets.
- 2026-12-07 — The load-test scripts only load with `loadTestScripts = true`.
- 2026-12-08 — Database writes the game thread doesn't wait for (online list, deaths, VIPs, kill statistics, bans) now commit in the order they were made.
- 2026-12-22 — Shutdown and reboot finish writing every character before the map is reset. A reset longer than `mysqlConnectionAcquireTimeout` made those saves fail, and a save that failed while shutting down was not tried again.
- 2026-12-23 — A chat line whose second letter has an accent ("não", "já", "für") no longer stops the server. Applies to all versions. Lab scenario: `chat_772_accents`.
- 2026-12-23 — One server per database: a second one stops before it changes anything. A start with another map, other rules or without one's own items, which would delete saved house items, is refused and names them; `TFS_ACCEPT_HOUSE_LOSS` allows it once. A bag that the rules do not know keeps its contents on a character. If the house tables cannot be read the server stops, where it used to save every house without an owner. See [docs/COMPILING.md](docs/COMPILING.md#one-database-per-server).
- 2026-12-28 — The server copies its database every 6 hours and before an update changes it, into `backups/`. Each copy is read back to the end before it counts; the newest 8 stay, and the last one of each of 30 days. `tfs-rust --backup` makes one now and `tfs-rust --restore <file>` puts one back into an empty database. It needs `mariadb-dump` or `mysqldump`, which the Docker image now has; the `backup*` keys in `config.lua` change the times and the folder or switch it off.
- 2026-12-28 — Loading the map leaves no unused memory behind: with `forgotten.otbm` a server without players takes 1,012 MB instead of 1,529.

### Lua

- 2026-12-07 — The Lua bridge has no `unsafe` code, and the workspace forbids it. `/reload` from a script waits until the script returns. NPC shop callbacks can trade again.
- 2026-12-09 — Scripts stop at 16 nested calls instead of overflowing the stack. Event callbacks run under the instruction budget. Item-id move events fire. Creature ids stay exact in Lua. Missing gamemaster methods were added.
- 2026-12-24 — `creature:say(text, type, ghost, target, position)`: a script can show a text at a place and to one player only, as in TFS. Applies to all versions.
- 2026-12-26 — Scripts can set the weight of one item with `item:setAttribute(ITEM_ATTRIBUTE_WEIGHT, n)`, in hundredths of an ounce; whoever carries it carries more at once.
- 2026-12-25 — `item:remove()` removes a mug or vial that an NPC gave empty; it did nothing before (all versions).
- 2026-12-31 — A raid can run a Lua script: `<script delay="5000" script="gate.lua"/>` calls `onRaid()` of that file in the `scripts` folder beside the raid, as in TFS (all versions).

### 10.98

- 2027-01-01 — 10.98 builds on 8.60: it loads the spells, runes, monsters and NPCs of `data/versions/860/` and `800/` below its own folder, and has the rules they were written for (buff spells, skill potions, freezing and cursing, haste, loot without bags and its message, shared experience, bank, skulls and blessings). `data/versions/1098/` holds only what 10.98 changes. NPCs open the trade window. The cooldowns and its own rules stay.
- 2027-01-01 — On 10.98 creatures and NPCs walk smoothly: the client got a number that made each of their steps take several times too long on the screen. Haste, paralysis and items such as the boots of haste change a player's speed by the right amount; paralysed players hardly moved at all.
- 2026-12-31 — 10.98 has the Market. Depot lockers hold it; offers, buying, history and prices are in the database, and gold comes from the bank. `data/versions/1098/market.ron` holds what may be traded.
- 2026-12-31 — 10.98 has the Store and Tibia Coins: products and prices in `data/versions/1098/store.ron`, coins per account, gifts, a history and the Store inbox. `/coins name, amount` and `player:addTibiaCoins` give coins. A migration adds the tables.
- 2026-12-31 — 10.98 has mounts, Browse Field, spell cooldowns, 42 hours of stamina, dialogs that scripts open and the window of unjustified kills. Its scripts and data are in `data/versions/1098/`.
- 2026-12-31 — On 10.98, a script's blue or red console text no longer stops the client. It went out with the number of a damage message.
- 2026-12-31 — The packets of 10.98 are those of the original 10.98 client, read from its decompile. Talk modes and message classes use its numbers; damage, mana and experience numbers arrive as the messages it shows them from. Creatures on a field are in its order, attacks carry their sequence number, and it gets no packet it does not know (OTClient still gets its own). NPC channel, quest log, death window, party channel and shared-experience shields, protection-zone icon, waiting list, tutorial hints, map marks and reports now work on 10.98. What the client sends and the server has no use for (frame statistics, Store) is read and dropped. 10.98 has no rule violation requests.
- 2026-12-31 — 10.98 has its own item list: `data/versions/1098/item_changes.ron` adds 9,738 items to those of 8.60, sends 32 reused ids as what they are now, and knows which items are animated. Client ids and flags are those of the 10.98 `Tibia.dat`; names and attributes come from Canary and TFS 10.98. Its scripts and creatures stay as they were.
- 2026-12-08 — 10.98 uses the 7.72 values wherever the TFS number has no CipSoft source (details under 10.98 mechanics below).

### Code and tooling

- 2026-12-23 — Build your own server by editing `data/`, without recompiling. Spell and rune files name a rule and give its numbers (`spell:rule("haste", { speed = 30, seconds = 33 })`) or have a script; before, the server ran many of them without looking at the file. Food is a list in `defs/foods.lua`, fishing and digging are in `defs/tools.lua`, and six more rules can be switched in `data/formulas/`. Scripts go before the built-in rules for food, keys, doors, runes and traps. `tfs-rust --check-data` checks everything without a database. Guides: [docs/OWN_CONTENT.md](docs/OWN_CONTENT.md), [docs/SPELLS.md](docs/SPELLS.md). 10.98 now uses the 7.72 runes and berserk mana, as it has no spell files of its own. The fish water with the ids 4809 to 4814 follows the 7.72 rule too: no skill without a worm or inside a protection zone.
- 2026-12-24 — Script events that were accepted but never ran now do, among them `onMoveItem`, `onItemMoved`, `onTradeAccept`, `onTurn`, `onChangeOutfit`, `onGainExperience`, `onGainSkillTries`, `onThink`, `onHealthChange`, `onPrepareDeath`, `onAdvance` for skills, and timers with `:interval` or `:time`. Monsters can be registered for events, in a script or with `events = { ... }` in their file. The list with what each returns is in [docs/OWN_CONTENT.md](docs/OWN_CONTENT.md#script-events).
- 2026-12-24 — `rateSkill`, `rateLoot` and `rateSpawn` in `config.lua` work, and fractions count. **Check your `config.lua`:** the old template had `rateSkill = 3` and `rateLoot = 2`, which did nothing until now; the new one has 1 for both. A rate that is not a number, negative or above 10000 stops the start.
- 2026-12-24 — About 130 more Lua functions for creatures, players, monsters, items, tiles, item and monster types, vocations, parties, guilds, houses and `Game`; `lua-defs/` lists them. `/attr` sets the attribute it names.
- 2026-12-24 — Items no longer pass between two teleports that lead to each other until the server crashes; they stay on the first.
- 2026-12-24 — `/reload spells` loads the spells and runes again while the server runs. After a mistake in any file the old ones stay. `--check-data` lists which spells and runes run natively and which run in Lua. A spell file with neither a rule nor `onCastSpell` is reported.
- 2026-12-24 — Removed event scripts that did the work of the server a second time: `killstatistics.lua`, `playerdeath.lua` and the promotion part of `login.lua`. The commented-out example `rarity.lua` is gone too. A character who started over at level 1 no longer gets the old promotion back for free.
- 2026-12-24 — A mistake in `experienceStages` stops the start with a message when `expStages` is on; before, everybody silently got the original experience. Removed `data/XML/stages.xml`, which nothing read.
- 2026-12-24 — A value in `config.lua` that the server cannot use stops the start with a message; before, a misspelled `worldType` gave open PvP and `serverSaveTime = "4:30"` saved and stopped the server right after each start. A misspelled key gives a warning. **Check your `config.lua`** with `--check-data`: text needs quotes, the `kills*` limits and `houseRentGraceDays` must be 1 or more, `houseRentPeriod` is "monthly" or "never". Five keys that did nothing are gone from the template, six that were missing are in it.
- 2026-12-24 — Three keys of `config.lua` that did nothing work. `serverSaveNotifyDuration` sets when players are first warned of the daily save. `mysqlSock` connects through a socket file. `statusProtocolPort` answers server lists with the player count, rates and message of the day; without it the login port does, and 0 turns that off.
- 2026-12-24 — `protectionLevel` works: above 1, players cannot harm each other when either is below that level.
- 2026-12-24 — 8.0 and 8.60 have their own foods, such as mangos, potatoes and cakes, and a carrot feeds 60 seconds on 8.60. A version's `defs/foods.lua` adds rows to the list below it, and `[id] = false` takes one away.
- 2026-12-24 — Field names the server does not know in monster, NPC, group, vocation, door, tile and tool files give a warning with the file and the likely name. So do scripts in a folder that is not read for their type, scripts that never call `register()`, and event callbacks that are lost. Removed 12 group flags that did nothing. `cansummonall` works now; no group has it.
- 2026-12-24 — Removed data files that nothing read, among them `data/global.lua`, `data/lib/compat/`, `data/migrations/`, `data/reports/`, `data/XML/mounts.xml` and `data/XML/vocations.xml`.
- 2026-12-23 — Houses: with `houseRentPeriod = "never"` owners who are offline are not charged or evicted at a start, and with `freePremium = true` free accounts keep their houses.
- 2026-12-23 — NPCs can teach every spell whose file has `spell:id(...)`, also one that is new or renamed since 7.72.
- 2026-12-23 — The live map file (`persistMapItems`) is named after the map that is loaded. Only a server that picks another map than `mapName` with `TFS_MAP_OTBM` has to rename its file; the log says so.
- 2026-12-23 — An unknown command line option now stops the server program instead of being ignored.
- 2026-12-22 — New `mechanicsVersion` setting: the rules and data can differ from the client. `740` on `clientVersion = 772` is the start of the 7.4 shard ([docs/740.md](docs/740.md)). Differences so far: attack and weight of small stones, spears, throwing stars and throwing knives, and breakage: spears never break, the others break on every throw; dwarf guards give 170 experience; no usable wands or rods, only the old decorative wands; magic shops sell blank runes only; spells need a magic level instead of a level, cost 7.4 mana, and teachers ask for the 7.4 price; conjure arrow makes 15 arrows and conjure bolt 10 bolts; mana regenerates at a quarter of the 7.72 speed; there are no soul points; fishing needs no worms, and nobody sells or drops them; healing runes work on the creature on top of a tile, even when you stand there; walking does not cancel a push; an item still moves when another one covers it after the drag; a creature or an item on a rope spot blocks it; a monster lured more than 10 squares from its spawn, or to another floor, stays alive while its spawn makes a new one; players step onto a stack of boxes only if it is at most one box higher than their own; weights show one decimal, shields show an attack of 0, and runes say "for level" instead of "for magic level"; magic fields hurt players in full; monsters sleep unless a player is on their own floor; the monsters of a spawn stand next to each other instead of spread over up to 10 squares; fire and energy fields always show their animation, damage or not; carried items give white light, written items do not name their last editor, and demons drop coconuts. Item flags corrected for every version from the 7.72 `objects.srv`: things can be thrown on eight fixed chests, boxes and drawers again, and no longer on 49 statues, clocks, pianos and the like. In every other version a covered rope spot now works, as in the original 7.72 server; it was refused before. In every version monsters now avoid spawning on stairs, trapdoors, holes and chairs while another square is free, as in the original 7.72 server; the same goes for summons, for characters that log in, and for whatever is moved to the nearest free square. Using a paralyze rune now costs what the version's Paralyze spell costs, 900 mana in 7.4.
- 2026-12-08 — Builds are reproducible: `Cargo.lock` is committed, Rust is pinned to 1.100.1, and CI and Docker build with `--locked`. CI lints test code too and caches builds.
- 2026-12-08 — Internal restructuring with no gameplay change: `GameWorld` state split into sub-structs, the packet router, idle stimulus and boot code split into focused modules, Lua writes go through a `ScriptHost` trait, and core modules are grouped into domain folders.
- 2026-12-09 — Repository cleanup: leftover C++ build files and scratch files removed; new README, build, Docker and architecture guides, contributing guide, and issue and pull request templates.

### Classic 8.0

Protocol 800 uses the same 772 mechanics corpus, with its own wire codec and `data/formulas/800.lua`.

- 2026-09-26 — Hotkey object use.
- 2026-09-26 — Step timing follows the client walk cycle. 8.0 walk speed uses the linear model, so that era can be retuned on its own. The scheduler beat stays 50 ms.
- 2026-09-26 — One item id across the catalog, the map, and scripts. The 8.0 catalog is extended from `items.srv`. Load path is the versioned catalogs (`data/items/772`, `800`, `1098`). The old root item dumps are gone.
- 2026-09-26 — A house load still accepts a pre-cutover id when it is the old id of that map item. GM look prints that single id.
- 2026-09-26 — Rune charges report the drawn count. Attack runes print exhaustion.
- 2026-09-27 — The 8.0 fluid palette, and walk flags taken from `items.srv`.
- 2026-09-27 — Stamina, outfit scripts, a death bag, a quest toast, and the post-8.0 spell range.
- 2026-09-27 — `playerSpeed = "classic"` selects the linear curve for both 772 and 8.0. The old 772 label still maps to it.
- 2026-10-11 — A same-floor diagonal waits three waypoints before the next step. A floor change stays one waypoint. The 10.98 log curve uses that same scale.
- 2026-10-11 — Letters and labels show the written date from client 7.9 on. Anonymous channel speech hides the speaker. Tutors can report bugs, and an 8.0 gamemaster login sends the staff viewport bytes.
- 2026-10-11 — `maxPlayers` queues a full server. 7.72 and 8.0 clients are told their place on the list. Gamemasters and the always-login flag skip the queue. Leave the key unset and the server stays open.
- 2026-10-11 — 7.72 anonymous channel speech sends an empty name. A private message with no speaker is not sent. A 7.72 gamemaster login sends the banishment-rights packet after the character appears. 8.0 still sends the staff viewport bytes on the appear packet.
- 2026-10-11 — Stopping during a push wait cancels that push when the wait ends. The item or creature stays put, and the client gets a position snapback.
- 2026-10-11 — The rule-violation channel is open to gamemasters. Reports, answers, and cancels use the 8.0 channel packets. 7.72 still uses the gamemaster request.
- 2026-10-17 — 8.0 missile names from infernal bolt through ethereal spear are recognized. A 7.72 client does not receive those shots.
- 2026-12-21 — One item catalog: `data/items/items.ron` is the 7.72 base, and `data/versions/800` and `860` hold only what those versions changed (`item_changes.ron`). The 7.72 fixes since September reach 8.0, 8.60 and 10.98 again, so the map's stairs can be walked and its lasting fires burn there.
- 2026-12-24 — Thirty stairs, ramps, trapdoors, holes and cave entrances that came between 7.8 and 8.0, such as those of Svargrond's ice huts, take you to the other floor. Applies to 8.0 and 8.60.
- 2026-12-24 — The doors that came between 7.8 and 8.60 open, close and lock on 8.60 (`data/versions/860/defs/doors.lua`).
- 2026-12-24 — 222 monsters that came between 7.8 and 8.60, such as frost dragons, wisps and lizard legionnaires, live on 8.60, with hit points, experience, elements and loot from TibiaWiki as of 2010 and looks and spells from a TFS data pack. Monsters can now drown, freeze and curse.
- 2026-12-29 — On the 7.72 map, eleven doors in Port Hope are as in CipSoft's map files. The rooms of Angus, Myra, Helor and Ustan were locked, three doors that should be locked stood unlocked, and one was missing.
- 2026-12-31 — The trade window always knows how much money the player carries. Before, coins that joined or left a stack while the window was open were not reported, so the client could refuse to buy. Applies to 8.60 and 10.98.
- 2026-12-31 — The trade window closes when the player walks away from the NPC, is teleported, says goodbye or closes the NPC tab, and nothing can be bought or sold from out of range. Before, it stayed open and worked from anywhere. The range is that of 7.72: 4 squares to the sides, 3 up and down.
- 2026-12-31 — On 8.60, a character with infinite capacity (gamemasters and gods) is shown 65535 oz. Before, the client showed 0 and greyed out every ware in the trade window.
- 2026-12-31 — On 8.60, an NPC hears only the greeting in the Default chat. The rest of the conversation belongs in the NPCs tab. Before, every line said aloud was answered.
- 2026-12-31 — On 8.60, an NPC answers one second after the question. Before, a question right after another line, such as `balance` after the greeting, waited up to five seconds more, and everybody waited for what an NPC told others.
- 2026-12-31 — On 8.60, the glowing switch in front of a depot locker lights up and tells how many items the depot holds.
- 2026-12-31 — Every NPC stands on the square that the spawn file gives it. Before, the server looked for room around the middle of the spawn area, so NPCs could stand beside their places or be missing.
- 2026-12-31 — On 8.0 and 8.60, NPCs can teach every spell. Before, a spell that 7.72 does not have cost its price and taught nothing, for example Heal Party for 4000 gold.

### 10.98 mechanics

- 2026-12-09 — 10.98 keeps the 7.72 values wherever the old TFS number has no CipSoft source: the armor roll, the fight-mode multipliers, decay on the round counter, one skill try per probe, client-chosen container windows, underground sight of the surface, probe fishing and the 7.72 auto-walk scheduling. The later CipSoft changes stay on 10.98 (damage formula, death penalty, autostack, depot inbox, stamina). The old TFS choices remain as `data/formulas/1098.lua` options.

### World

- 2026-09-27 — Changed non-house tiles persist in `data/world/forgotten-live.bin` and are restored on boot. Ctrl+C refreshes those tiles before the write. The checked-in overlay is two tiles: mummy remains holding two worms at 33005, 32397, 11, and a dead spider with a pool at 32648, 32082, 12. The earlier persist test (empty vials, a rope, and a letter) is no longer in that file.
- 2026-09-27 — Sleeping in a bed saves the player and closes the client.
- 2026-09-27 — Logout closes the socket in the same call on every client version.
- 2026-10-11 — The health and mana granted on wake come from the food and offline time, not from how long the character was in the bed.
- 2026-10-11 — The Rookgaard level-2 bridge drops a level 1 player on the same x, one tile south, floor 7.

### Monsters

- 2026-09-27 — A monster that already has a chase target keeps it when another creature steps inside its view. The walk armed by idle waits until the next beat.
- 2026-10-11 — `monsterSpells.cadence` in the formula file is `machineGun` by default: every idle still rolls every spell. `round` is one shared pass per interval (adjacent 2000 ms, at range or fleeing 1000 ms, a melee monster still chasing 4000 ms). Several spells can still land on that pass.
- 2026-10-11 — The pack includes the corpus races butterfly and human. Colored butterflies stay separate races.

### Combat

- 2026-09-27 — A close-chase step does not strike while the attack is still exhausted. The strike waits until that delay ends.
- 2026-09-27 — A healing spell clears paralyze on its own, including the intense and ultimate healing runes.
- 2026-09-27 — Poison storm covers the full disc. Berserk costs four times the caster's level, and its damage is one roll scaled by level and magic level. Mana fluid restores 50–150 mana and life fluid restores 25–75 hit points, both on the server roll.
- 2026-10-11 — Drinking a life fluid clears paralyze. Mana fluid and life fluid also start the 1 second spell cooldown and show the blue effect.
- 2026-10-11 — A hit that mana shield fully absorbs still blocks logout, including field damage with no attacker. Mana drain on a monster clears invisibility and wakes it.
- 2026-10-11 — Food regeneration uses the active vocation. A promoted character on a free account regenerates as the base vocation.
- 2026-10-11 — A skill whose growth factor is below 1.05 costs the base number of tries for each level. Monster fist uses that path.
- 2026-10-11 — Sleeping in a house bed writes the sleeper's name on the bed. At login the corpus formula applies: mana is `min(food / 3, offline / 15)`, health is a quarter of that, food spends three times that, and soul gains `offline / 900` up to the soul maximum.
- 2026-10-11 — Haste, strong haste, paralyze, mana shield, invisibility, and light keep the corpus durations. Formula files no longer set those timers.
- 2026-10-11 — Cancel invisibility leaves the caster's tile, protection zones, and peaceful creatures on a no-PvP world hidden. It only reveals someone who is actually invisible.
- 2026-10-11 — Drinking slime applies a poison of strength 200. A stronger poison already on the player stays.
- 2026-10-17 — A spell is blocked only by the spell wait. A weapon swing waits until both the attack wait and the spell wait are over. Using two objects has its own wait. Walking does not use these waits.
- 2026-10-17 — Sudden death and poison runes shoot their missile at the target. Anyone who can see the caster or the target sees that shot. Monster distance spells use the same send.

### Items

- 2026-10-17 — One item move checks a map tile, an inventory slot, and a container separately. A chest still counts as having room when the item comes from a container or an inventory slot. A move from a tile onto a container does not use that chest exception.

### NPCs

- 2026-09-27 — Shared shop and guard lists live in `data/npc/catalogs/`. Scripts splice them with `NpcAppendRules` instead of copying each list into the script. The old `.npc` / `.ndb` archive is no longer in the tree.
- 2026-10-11 — An NPC that summons a monster is that monster's master.

### Chat

- 2026-10-11 — Channel scripts run. `canJoin` can refuse a join. `onSpeak` can drop a line or change its color. `onJoin` and `onLeave` fire when a player enters or leaves.

### Release tree and CI

- 2026-10-17 — An NPC shop catalog uses a derived `Default`. Rust 1.99 Clippy rejects the hand-written impl, which was failing CI.
- 2026-09-26 — `tasks/` and the audit notes stay on disk and out of git. The compiling and Docker guides stay tracked. Unused NPC fixture traces and the local helper scripts are not published. Start the server with `cargo run --bin tfs-rust`.
- 2026-09-27 — CI no longer runs the criterion benchmark or the `tfs-rust-sim` harness. Item tests load the tracked 772 `items.ron` catalog. LuaLS knows the injected tool globals (`actionIds`, `corpseIds`, `ropeSpots`, `Fields`) and the return types of `Game.getPlayers`, `Game.getHouses`, and the SQL result queries.

## 1.0.0 — 2026-09-26

Playable 7.72 shard. Login port 7171, game port 7172, `clientVersion = 772`.

This release ships:

- 772 wire and native mechanics (walk, combat, monsters, death, loot, houses, trade, party, shop, VIP, mail). No-profession fed mana regenerates 2 per tick, the same amount as every other vocation.
- The TFS `data/` script surface on top of that native core.
- A release binary (`cargo build --release --bin tfs-rust`) and a GHCR image on tag `v1.0.0`.

Known limitations, shipped as-is:

- Protocol 10.98 and later-era features (market, mounts, stamina gameplay) stay behind version gates.
- House auctions (`TransferHouses` / `StartAuctions`) stay on the AAC website. In-game house sale is `!sellhouse` and player trade.
- Channel Lua hooks (`canJoin`, `onJoin`, `onSpeak`) are stubbed. `LookInBattleList`, `JoinAggression`, and `CloseNpcChannel` are parsed and dropped.
- Default `playerSpeed` is `"balanced"`. Strict linear speed is `playerSpeed = "classic"`.
