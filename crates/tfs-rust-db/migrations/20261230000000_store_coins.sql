-- The Store of 10.98: the coins of an account, and what became of them.
CREATE TABLE IF NOT EXISTS `account_coins` (
  `account_id` int NOT NULL,
  `coins` bigint unsigned NOT NULL DEFAULT '0' COMMENT 'can only be spent in the Store',
  `transferable` bigint unsigned NOT NULL DEFAULT '0' COMMENT 'can also be given to other characters',
  PRIMARY KEY (`account_id`),
  FOREIGN KEY (`account_id`) REFERENCES `accounts` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;

CREATE TABLE IF NOT EXISTS `store_history` (
  `id` bigint unsigned NOT NULL AUTO_INCREMENT,
  `account_id` int NOT NULL,
  `time` bigint unsigned NOT NULL,
  `kind` tinyint unsigned NOT NULL DEFAULT '0' COMMENT '1 gift, 2 refund',
  `amount` bigint NOT NULL,
  `description` varchar(255) NOT NULL DEFAULT '',
  PRIMARY KEY (`id`),
  KEY `account_entries` (`account_id`, `id`),
  FOREIGN KEY (`account_id`) REFERENCES `accounts` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;
