-- Operator analytics, security part. Nothing in the game reads these tables and nothing
-- here bans or kicks: the dashboard only shows them.
-- 772 reference: the query manager stored every failed login attempt
-- (`tibia-querymanager` `query.cc` `InsertLoginAttempt`).

CREATE TABLE IF NOT EXISTS `an_login_failures` (
  `id` bigint unsigned NOT NULL AUTO_INCREMENT,
  `time` bigint NOT NULL,
  `ip` int unsigned NOT NULL COMMENT 'packed like players.lastip; 0 when not IPv4',
  `account_number` int unsigned NOT NULL COMMENT '0 when the client sent an account name',
  PRIMARY KEY (`id`),
  KEY `time` (`time`),
  KEY `ip_time` (`ip`, `time`),
  KEY `account_time` (`account_number`, `time`)
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;

CREATE TABLE IF NOT EXISTS `an_player_activity` (
  `id` bigint unsigned NOT NULL AUTO_INCREMENT,
  `time` bigint NOT NULL COMMENT 'end of the minute the counts cover',
  `account_id` int unsigned NOT NULL,
  `player_id` int unsigned NOT NULL,
  `walk_packets` int unsigned NOT NULL,
  `use_packets` int unsigned NOT NULL,
  `talk_packets` int unsigned NOT NULL,
  `other_packets` int unsigned NOT NULL,
  `refusals` int unsigned NOT NULL COMMENT 'requests the server answered with a cancel message',
  `hotkey_uses_772` int unsigned NOT NULL COMMENT 'hotkey-style item uses from a client version that has no hotkeys',
  PRIMARY KEY (`id`),
  KEY `time` (`time`),
  KEY `player_time` (`player_id`, `time`)
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;

CREATE TABLE IF NOT EXISTS `an_gm_commands` (
  `id` bigint unsigned NOT NULL AUTO_INCREMENT,
  `time` bigint NOT NULL,
  `account_id` int unsigned NOT NULL,
  `player_id` int unsigned NOT NULL,
  `group_id` smallint unsigned NOT NULL,
  `command` varchar(96) CHARACTER SET latin1 NOT NULL,
  PRIMARY KEY (`id`),
  KEY `time` (`time`),
  KEY `player_time` (`player_id`, `time`)
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;
