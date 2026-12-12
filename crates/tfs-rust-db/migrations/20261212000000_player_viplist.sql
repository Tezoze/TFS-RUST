-- 7.72 keeps the buddy list per character (`TPlayerData::Buddy[]`, `crplayer.cc`
-- `TPlayer::AddBuddy`), not per account. This replaces TFS 1.x `account_viplist`.
CREATE TABLE IF NOT EXISTS `player_viplist` (
  `player_id` int NOT NULL COMMENT 'id of the character whose list it is',
  `vip_id` int NOT NULL COMMENT 'id of the listed character',
  `description` varchar(128) NOT NULL DEFAULT '',
  `icon` tinyint unsigned NOT NULL DEFAULT '0',
  `notify` tinyint NOT NULL DEFAULT '0',
  PRIMARY KEY (`player_id`, `vip_id`),
  KEY `vip_id` (`vip_id`),
  FOREIGN KEY (`player_id`) REFERENCES `players` (`id`) ON DELETE CASCADE,
  FOREIGN KEY (`vip_id`) REFERENCES `players` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;

-- Every character of an account gets a copy of that account's list, so nobody loses
-- an entry. IGNORE keeps a re-run after a partial failure from tripping on the key.
INSERT IGNORE INTO `player_viplist` (`player_id`, `vip_id`, `description`, `icon`, `notify`)
SELECT p.`id`, v.`player_id`, v.`description`, v.`icon`, v.`notify`
FROM `account_viplist` v
INNER JOIN `players` p ON p.`account_id` = v.`account_id`;

-- `account_viplist` is left in place (unused by the server) so the old lists survive a
-- rollback and outside tools that read it keep working.
