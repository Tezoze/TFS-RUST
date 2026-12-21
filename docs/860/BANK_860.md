# The 8.60 bank

Banker NPCs keep a bank account for every character: balance, deposit, withdraw and
transfer, next to the coin change they already did in 7.72.

## Rules and sources

TibiaWiki revisions before 2010-08-23, fetched with the MediaWiki API.

| Rule | Since | Source | Where |
|------|-------|--------|-------|
| Every character has a bank account; deposit (an amount or `all`), withdraw, transfer to any character | 7.9 (Christmas 2006) | "Bank" rev 318280, "Bank Account" rev 211905 | `bank.rs`, 860 overlay |
| Rookgaard characters cannot transfer; mainland characters cannot transfer to Rookgaard | 7.9 | "Bank" rev 318280, "Bank Account" rev 211905 | `bank.rs` |
| Junior accounts (Rookgaard, Island of Destiny) hold at most 1000 gold | 8.40 (Christmas 2008) | "Bank" rev 318280, "Bank Account" rev 211905 | `rules.bank.juniorLimit` |
| A withdrawal is paid only if the player can carry the coins | 8.60 | TibiaWiki BR "Updates/8.6" rev 395032 ("O NPC do banco só entrega o dinheiro sacado se você tiver dinheiro e cap suficientes") | `BankRules::withdraw_needs_capacity`, on from 8.60 |
| Coin change: gold to platinum, platinum to gold or crystal, crystal to platinum | 7.72 | "Bank Account" rev 211905 | `gen-bank` catalog (7.72), `player:bankChange` |

A junior account is a character without a vocation (vocation 0): on the 7.72 map that is
every Rookgaard character. No minimum level or amount appears in the 2010 pages. The 8.40
rule that a character takes at most 1000 gold to the mainland is not enforced (it belongs
to the Oracle, not the bank).

`MechanicsProfile.bank` (`BankRules::for_version`): 1000 and the capacity check from 840
and 860, so 7.72 and 8.0 have neither; 10.98 keeps `BankRules::CLASSIC`. `data/formulas/860.lua`
mirrors it: `bank = { juniorLimit = 1000, withdrawNeedsCapacity = true }`.

## Dialogue

`data/versions/800/npc/catalogs/bank_800.lua` (key `bank-800`, loaded on 8.0 and 8.60). The lines marked "wiki" in
`data/npc/lib/bank.lua` are quoted by "Bank Account" rev 211905: the four balance tiers,
Paulie's junior line, the confirm and done lines of deposit, withdraw and transfer, and the
answers to 0 gold. The "bank" answer is Jessica's (Jessica/Transcripts rev 300840). The 2010
pages give no text for the failures (not enough gold, no capacity, unknown name, junior
account, transfer to yourself) or for asking the amount or the name; those follow the later
CipSoft bankers and are marked as such in the lib.

    hi / deposit 1500 / yes          Would you really like to deposit 1500 gold? ...
    withdraw 1200 / yes              Are you sure you wish to withdraw 1200 gold ...
    transfer 200 to Bob / yes        Would you really like to transfer 200 gold to Bob?
    transfer 200 / Bob / yes         Who would you like transfer 200 gold to? ...
    balance                          Your account balance is 300 gold.

Amounts are read from the message, so they are not capped at 500 like `%1`.

## Bankers

TibiaWiki "Banker NPCs" rev 278434 lists Ebenizer, Eva, Ferks, Finarfin, Jefrey, Jessica,
Murim, Muzir, Naji, Paulie, Raffael, Rokyn, Suzy, Tesha and Znozel. The 7.72 data has
Ebenizer, Eva, Ferks, Muzir, Rokyn, Suzy and Tesha; their 800 overlays append `bank-800`
before `gen-bank` (the bank is 7.9). Six are hand-written copies of the base script, and so is
Tesha's 800 one; her 860 one (trade window plus bank) is written by
`tools/npc-trades-860/build_npc_trades_860.py` (`BANKERS_860`), which now leaves files it
did not generate alone. Tezila and Briasol were jewellers in 2010 (revs 318099, 317961) and
keep the 7.72 coin change only.

The other eight are new NPCs in the 8.60 overlay (hand-written; a newer map places them,
spawn entries in [HOUSES_MARRIAGE_DESTINY_860.md](HOUSES_MARRIAGE_DESTINY_860.md)):

| Banker | Page | Dialogue |
|--------|------|----------|
| Naji (Thais), Finarfin (Ab'Dendriel), Jefrey (Liberty Bay), Znozel (Yalahar), Paulie (Rookgaard) | revs 258987, 249275, 192170, 298083, 318288 | no 2010 transcript: the 7.72 bankers' greeting, busy and farewell lines; name and job lines of the shard's own after the infobox |
| Jessica (Svargrond) | rev 318364, "Jessica/Transcripts" rev 300840 | her transcript; jewellery trade window from her page |
| Murim (Farmine) | rev 281711, "Murim/Transcripts" rev 281740 | his transcript; post office catalog and his label, letter and parcel prices |
| Raffael (Island of Destiny) | rev 214101 | 7.72 bankers' lines; his trade window without the lines limited to a vocation or premium (the window cannot restrict a line) |

Paulie and Raffael keep junior accounts like any character without a vocation. Their
appearance is the TFS 8.60 datapack's (looks only).

## API

Native `Player` methods, any version (the rules come from the shard's formulas):

| Method | Result |
|--------|--------|
| `player:getBankBalance()`, `player:setBankBalance(n)` | the balance (`players.balance`, saved and loaded with the character) |
| `player:bankDeposit(amount)` | `ok`, `zero`, `money`, `limit` |
| `player:bankWithdraw(amount)` | `ok`, `zero`, `balance`, `capacity` |
| `player:bankTransfer(name, amount[, npc, doneText, failedText, juniorText])` | `ok`, `pending`, `zero`, `balance`, `self`, `junior`, `target` |
| `player:bankChange(fromCoinId, toCoinId, count)` | `ok`, `zero`, `money` |

`data/npc/lib/bank.lua` (`NpcBank`) holds the texts and the dialogue steps as shared custom
actions (`bank_balance`, `bank_deposit`, `bank_deposit_yes`, `bank_withdraw`,
`bank_withdraw_yes`, `bank_transfer`, `bank_transfer_name`, `bank_transfer_yes`,
`bank_cancel`). Two NPC API additions make that possible:

- `npc/lib/*.lua` is loaded before the NPC scripts, and `NpcSharedAction(name, fn)` /
  `NpcSharedPredicate(name, fn)` register callbacks that any NPC's rules can name without
  calling `onCustomAction` itself.
- A custom action sees the player's message as `vars.message`, and a change to `vars.text`
  (the session string) carries over to the next message.

`Player.transferMoneyTo` (`data/lib/core/player.lua`) now calls `bankTransfer` instead of
updating the database from Lua. `player:getMoney()` and `getTotalMoney()` counted the
pre-cutover coin ids 2148/2152/2160 and always saw 0 coins; they count 3031/3035/3043 now.

## Offline transfers

No schema change: `players.balance` (bigint unsigned) is already loaded and saved.

1. A transfer to a name that is not online takes the gold from the sender at once and looks
   the name up (`PlayerStore::bank_target_by_name`, `GameCommand::BankTargetLookupFinished`).
2. No character or the sender: the gold goes back to the sender and the NPC says
   `failedText`. A junior character: the gold goes back and the NPC says `juniorText` (or
   `failedText` when the script gives none). Otherwise the target is credited and the NPC
   says `doneText`.
3. A credit to an offline character is queued and written as
   `UPDATE players SET balance = balance + ?` (`PlayerStore::add_bank_balance`, not retried),
   like offline mail: not while a save of that character is pending, a login that loaded
   during the write is held and loads again (`GameCommand::BankCreditFinished`), and a
   credit not written yet is added to the balance a login loads.

4. Shutdown (`flush_bank_on_shutdown`, before the online players are saved): transfers still
   waiting for their lookup look the name up there and then, and every credit not written
   yet (including one that failed three times) is written. A credit to a character still
   in the world goes on its balance and lands in its shutdown save.

Open: a credit whose write is in flight when the shutdown starts is left to that write; if
the process ends before it lands, that write is lost.
