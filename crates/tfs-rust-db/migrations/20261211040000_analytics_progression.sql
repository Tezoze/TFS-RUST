-- Operator analytics, progression part. Nothing in the game reads these columns.
-- Per minute and character: experience gained from kills in that minute and the level
-- when the minute ended, so the dashboard can show experience per hour and level-ups.
ALTER TABLE `an_player_activity`
  ADD COLUMN `exp_gained` bigint unsigned NOT NULL DEFAULT 0 COMMENT 'experience from kills in this minute',
  ADD COLUMN `level` int NOT NULL DEFAULT 0 COMMENT 'level when the minute ended';

-- Hourly copy of kill_statistics (cumulative per race), taken by the dashboard so kills
-- per race can be shown over time. 772 reference: the query manager stored kill
-- statistics per race hourly (`WriteKillStatistics`, `crmain.cc`).
CREATE TABLE IF NOT EXISTS `an_kill_census` (
  `time` bigint NOT NULL,
  `name` varchar(35) NOT NULL,
  `killed` int unsigned NOT NULL COMMENT 'times this race was killed, running total',
  `killed_by` int unsigned NOT NULL COMMENT 'players this race killed, running total',
  PRIMARY KEY (`time`, `name`)
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;
