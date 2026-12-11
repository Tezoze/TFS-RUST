-- Operator analytics, bot-behaviour part. Nothing in the game reads these columns.
-- Per minute and character: where it stood when the minute ended, and the spacing between
-- its item-use packets and between its talk packets (count, sum, sum of squares and
-- shortest gap, in milliseconds) so the dashboard can tell hand timing from a macro's.
ALTER TABLE `an_player_activity`
  ADD COLUMN `pos_x` smallint unsigned NOT NULL DEFAULT 0,
  ADD COLUMN `pos_y` smallint unsigned NOT NULL DEFAULT 0,
  ADD COLUMN `pos_z` tinyint unsigned NOT NULL DEFAULT 0,
  ADD COLUMN `use_gaps` int unsigned NOT NULL DEFAULT 0 COMMENT 'gaps between item-use packets counted in this minute',
  ADD COLUMN `use_gap_sum_ms` bigint unsigned NOT NULL DEFAULT 0,
  ADD COLUMN `use_gap_sumsq_ms` bigint unsigned NOT NULL DEFAULT 0,
  ADD COLUMN `use_gap_min_ms` int unsigned NOT NULL DEFAULT 0,
  ADD COLUMN `talk_gaps` int unsigned NOT NULL DEFAULT 0 COMMENT 'gaps between talk packets (spells are talk) counted in this minute',
  ADD COLUMN `talk_gap_sum_ms` bigint unsigned NOT NULL DEFAULT 0,
  ADD COLUMN `talk_gap_sumsq_ms` bigint unsigned NOT NULL DEFAULT 0,
  ADD COLUMN `talk_gap_min_ms` int unsigned NOT NULL DEFAULT 0;
