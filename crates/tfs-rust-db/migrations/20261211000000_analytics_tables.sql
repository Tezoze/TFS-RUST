-- Operator analytics (dashboard). Not a 7.72 mechanic: nothing in the game reads these
-- tables. They are filled by the analytics writer on the I/O pool.
-- 772 reference for what is recorded: `writer.c` `Log("game")` (logins with IP),
-- `Log("load")` (players online every 5 minutes), `Log("lag")`, `Log("netload")`.
-- No foreign keys: history must outlive a deleted character or account.

CREATE TABLE IF NOT EXISTS `an_login_history` (
  `id` bigint unsigned NOT NULL AUTO_INCREMENT,
  `time` bigint NOT NULL,
  `kind` tinyint unsigned NOT NULL COMMENT '0 = login, 1 = logout',
  `account_id` int unsigned NOT NULL,
  `player_id` int unsigned NOT NULL,
  `ip` int unsigned NOT NULL,
  `level` int NOT NULL,
  `vocation` int NOT NULL,
  `client_os` smallint unsigned NOT NULL,
  `session_secs` int unsigned DEFAULT NULL COMMENT 'logout rows: seconds since the login',
  PRIMARY KEY (`id`),
  KEY `time` (`time`),
  KEY `player_time` (`player_id`, `time`),
  KEY `account_time` (`account_id`, `time`),
  KEY `ip_time` (`ip`, `time`)
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;

CREATE TABLE IF NOT EXISTS `an_online_samples` (
  `time` bigint NOT NULL,
  `players` int unsigned NOT NULL,
  PRIMARY KEY (`time`)
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;

CREATE TABLE IF NOT EXISTS `an_health_samples` (
  `time` bigint NOT NULL,
  `window_secs` int unsigned NOT NULL,
  `players` int unsigned NOT NULL,
  `beats` int unsigned NOT NULL,
  `beat_lateness_ms_p50` int unsigned NOT NULL,
  `beat_lateness_ms_p99` int unsigned NOT NULL,
  `beat_lateness_ms_max` int unsigned NOT NULL,
  `beat_wall_ms_p99` int unsigned NOT NULL,
  `beat_wall_ms_max` int unsigned NOT NULL,
  `cmd_queue_depth_max` int unsigned NOT NULL,
  `cmd_age_ms_p99` int unsigned NOT NULL,
  `commands` int unsigned NOT NULL,
  `lua_callback_us_p99` int unsigned NOT NULL,
  `recv_bytes` bigint unsigned NOT NULL,
  `send_bytes` bigint unsigned NOT NULL,
  `events_dropped` bigint unsigned NOT NULL,
  PRIMARY KEY (`time`)
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;
