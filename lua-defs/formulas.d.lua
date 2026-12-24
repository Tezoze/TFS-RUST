---@meta
-- The `formulas` and `rules` globals set by `data/formulas/<mechanicsVersion>.lua`.
-- Generated from the loader's key list (`crates/tfs-rust-core/src/formulas/layout.rs`).
-- Do not edit. Regenerate with:
--   TFS_WRITE_FORMULAS_DEFS=1 cargo test -p tfs-rust-core formulas_defs

---@class TfsFormulasArmor
---@field divisor? number
---@field minForRandom? number
---@field mode? "randomized"|"full"

---@class TfsFormulasCombatFightModes
---@field defensiveAtk? number
---@field defensiveDef? number
---@field offensiveAtk? number
---@field offensiveDef? number

---@class TfsFormulasCombatRoll
---@field randomMax? number
---@field skillBase? number
---@field skillMult? number

---@class TfsFormulasCombatWeapon
---@field distanceMinLevelDiv? number
---@field divisor? number
---@field levelDiv? number
---@field skillBase? number
---@field skillMult? number

---@class TfsFormulasCombat
---@field defenseGateMs? number
---@field fightModes? TfsFormulasCombatFightModes
---@field roll? TfsFormulasCombatRoll
---@field vocationMultipliers? boolean
---@field weapon? TfsFormulasCombatWeapon

---@class TfsFormulasDeathLossPercent
---@field base? number
---@field perBlessing? number
---@field promoted? number

---@class TfsFormulasDeath
---@field lossPercent? TfsFormulasDeathLossPercent
---@field model? "flat"|"curve"
---@field resetLevel? number

---@class TfsFormulasExperienceShared
---@field bonusAboveExp? number
---@field bonusPercent? number

---@class TfsFormulasExperienceStaminaHappyHour
---@field expPercent? number
---@field minutes? number
---@field regenSeconds? number

---@class TfsFormulasExperienceStamina
---@field halfExpMinutes? number
---@field happyHour? TfsFormulasExperienceStaminaHappyHour
---@field hours? number
---@field killMinutes? number
---@field noLootMinutes? number
---@field offlineDelaySeconds? number
---@field regenOnline? boolean
---@field regenSeconds? number

---@class TfsFormulasExperience
---@field shared? TfsFormulasExperienceShared
---@field stamina? TfsFormulasExperienceStamina

---@class TfsFormulasMagicBerserk
---@field levelDiv? number
---@field maxBase? number
---@field maxMult? number
---@field minBase? number
---@field minMult? number
---@field mode? "classic"|"weapon"

---@class TfsFormulasMagicHeal
---@field levelAddDiv? number
---@field levelDiv? number
---@field levelMult? number
---@field magicBase? number
---@field magicMult? number
---@field mode? "additive"|"scale"

---@class TfsFormulasMagicSpell
---@field levelAddDiv? number
---@field levelDiv? number
---@field levelMult? number
---@field magicBase? number
---@field magicMult? number
---@field mode? "additive"|"scale"

---@class TfsFormulasMagic
---@field berserk? TfsFormulasMagicBerserk
---@field heal? TfsFormulasMagicHeal
---@field spell? TfsFormulasMagicSpell

---@class TfsFormulasSpeedHasteOffsets
---@field haste? number
---@field strongHaste? number

---@class TfsFormulasSpeed
---@field hasteOffsets? TfsFormulasSpeedHasteOffsets|false
---@field player? "classic"|"772"|"retail"|"1098"|"balanced"

---@class TfsFormulas
---@field armor? TfsFormulasArmor
---@field base? number
---@field combat? TfsFormulasCombat
---@field death? TfsFormulasDeath
---@field experience? TfsFormulasExperience
---@field magic? TfsFormulasMagic
---@field speed? TfsFormulasSpeed
formulas = {}

---@class TfsRulesBank
---@field juniorLimit? number

---@class TfsRulesGame
---@field equipmentRequirements? boolean
---@field fieldsHurtPlayersInFull? boolean
---@field healingRunesPreferCaster? boolean
---@field lootMessage? boolean
---@field onlyTopItemMoves? boolean
---@field spellGroups? boolean

---@class TfsRulesPvp
---@field blackSkullDays? number
---@field lootProtectionMs? number
---@field moveAttackDelayMs? number
---@field optionalPvpWalkThroughMs? number

---@class TfsRulesShop
---@field backpack? number
---@field backpackPrice? number

---@class TfsRules
---@field bank? TfsRulesBank
---@field game? TfsRulesGame
---@field pvp? TfsRulesPvp
---@field shop? TfsRulesShop
rules = {}
