-- Operator analytics, economy part. Nothing in the game reads these tables.
-- 772 reference for the gold rows: `writer.c` `Log("npc")` (money given and taken by NPCs),
-- written from `TNPC::GiveMoney` / `TNPC::GetMoney` (`crnonpl.c`).
-- an_gold_flows, an_item_transfers and an_economy_samples are filled by the game server's
-- analytics writer; an_gold_census and an_item_census by the dashboard from saved characters.

CREATE TABLE IF NOT EXISTS `an_gold_flows` (
  `id` bigint unsigned NOT NULL AUTO_INCREMENT,
  `time` bigint NOT NULL,
  `account_id` int unsigned NOT NULL,
  `player_id` int unsigned NOT NULL,
  `amount` bigint NOT NULL COMMENT 'gold given to (+) or taken from (-) the character by an NPC or script',
  PRIMARY KEY (`id`),
  KEY `time` (`time`),
  KEY `player_time` (`player_id`, `time`)
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;

CREATE TABLE IF NOT EXISTS `an_item_transfers` (
  `id` bigint unsigned NOT NULL AUTO_INCREMENT,
  `time` bigint NOT NULL,
  `kind` tinyint unsigned NOT NULL COMMENT '0 = player trade',
  `from_account` int unsigned NOT NULL,
  `from_player` int unsigned NOT NULL,
  `to_account` int unsigned NOT NULL,
  `to_player` int unsigned NOT NULL,
  `item_type` smallint unsigned NOT NULL,
  `count` int unsigned NOT NULL,
  `contained_items` int unsigned NOT NULL COMMENT 'items inside, at any depth',
  `coin_value` bigint unsigned NOT NULL COMMENT 'gold value of all coins in the item and inside it',
  PRIMARY KEY (`id`),
  KEY `time` (`time`),
  KEY `from_time` (`from_account`, `time`),
  KEY `to_time` (`to_account`, `time`)
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;

CREATE TABLE IF NOT EXISTS `an_economy_samples` (
  `time` bigint NOT NULL,
  `loot_gold` bigint unsigned NOT NULL COMMENT 'gold rolled into monster loot in this window',
  PRIMARY KEY (`time`)
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;

CREATE TABLE IF NOT EXISTS `an_gold_census` (
  `time` bigint NOT NULL,
  `held_gold` bigint unsigned NOT NULL COMMENT 'coins in saved inventories and depots',
  `bank_gold` bigint unsigned NOT NULL,
  PRIMARY KEY (`time`)
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;

CREATE TABLE IF NOT EXISTS `an_item_census` (
  `time` bigint NOT NULL,
  `item_type` smallint unsigned NOT NULL,
  `count` bigint unsigned NOT NULL,
  PRIMARY KEY (`time`, `item_type`),
  KEY `item_time` (`item_type`, `time`)
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;
