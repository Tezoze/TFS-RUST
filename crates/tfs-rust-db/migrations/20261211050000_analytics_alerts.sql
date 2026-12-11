-- Operator analytics, alerts part. Nothing in the game reads this table.
-- The dashboard service writes one row per alert it raised and whether its webhook took it.
CREATE TABLE IF NOT EXISTS `an_alerts` (
  `id` bigint unsigned NOT NULL AUTO_INCREMENT,
  `time` bigint NOT NULL,
  `kind` varchar(32) NOT NULL,
  `subject` varchar(64) NOT NULL COMMENT 'what the alert is about, so it is not repeated while it lasts',
  `message` varchar(1000) NOT NULL,
  `delivered` tinyint unsigned NOT NULL COMMENT '0 = shown on the dashboard only, 1 = webhook accepted it, 2 = webhook failed',
  PRIMARY KEY (`id`),
  KEY `time` (`time`),
  KEY `kind_subject_time` (`kind`, `subject`, `time`)
) ENGINE=InnoDB DEFAULT CHARACTER SET=utf8;
