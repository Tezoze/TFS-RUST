-- 7.4 mechanics: the numbers that differ between 7.4 and 7.72. Played on the 7.72 client:
-- clientVersion = 772 and mechanicsVersion = 740 in config.lua.
--
-- How this file works:
--   * It builds on 772.lua. Every key not listed here keeps its 772.lua value, and 772.lua
--     explains what each key means.
--   * To change a number, copy its key from 772.lua into the same table here.
--   * Change a number and restart the server. Nothing else needs editing.
--   * A key or value the server does not know is ignored, with a warning in the start log.

formulas = {
  base = 772, -- the file this one builds on
}

rules = {
  game = {
    healingRunesPreferCaster = false, -- the "UH trap"
    fieldsHurtPlayersInFull = true,
    onlyTopItemMoves = false,
  },
}
