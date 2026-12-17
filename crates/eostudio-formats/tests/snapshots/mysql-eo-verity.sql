-- EO Studio player-data id migration
-- migration id: eostudio-f0f1d7676c19f6c5
-- server schema: eo-verity (schema rows: ../eo-verity/server/sql/schema.mysql.sql)
-- engine: mysql
-- Guarded by eostudio_migrations; safe to run more than once.
-- Id changes:
--   classes: 5->1
--   inns: 2->1
--   items: 3->1, 4->2
--   maps: 4->1
--   npcs: 5->2
--   quests: 3->1
--   spells: 2->1

CREATE TABLE IF NOT EXISTS `eostudio_migrations` (
  `id` VARCHAR(128) NOT NULL PRIMARY KEY
);
START TRANSACTION;

-- id map: classes (1 changed id(s))
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_map_classes` (
  `old_id` INT NOT NULL PRIMARY KEY,
  `new_id` INT NOT NULL
);
DELETE FROM `eostudio_map_classes`;
INSERT INTO `eostudio_map_classes` (`old_id`, `new_id`)
SELECT `old_id`, `new_id` FROM (
  SELECT 5 AS old_id, 1 AS new_id
) AS mapping
WHERE NOT EXISTS (SELECT 1 FROM eostudio_migrations WHERE id = 'eostudio-f0f1d7676c19f6c5');

-- id map: inns (1 changed id(s))
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_map_inns` (
  `old_id` INT NOT NULL PRIMARY KEY,
  `new_id` INT NOT NULL
);
DELETE FROM `eostudio_map_inns`;
INSERT INTO `eostudio_map_inns` (`old_id`, `new_id`)
SELECT `old_id`, `new_id` FROM (
  SELECT 2 AS old_id, 1 AS new_id
) AS mapping
WHERE NOT EXISTS (SELECT 1 FROM eostudio_migrations WHERE id = 'eostudio-f0f1d7676c19f6c5');

-- id map: items (2 changed id(s))
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_map_items` (
  `old_id` INT NOT NULL PRIMARY KEY,
  `new_id` INT NOT NULL
);
DELETE FROM `eostudio_map_items`;
INSERT INTO `eostudio_map_items` (`old_id`, `new_id`)
SELECT `old_id`, `new_id` FROM (
  SELECT 3 AS old_id, 1 AS new_id
  UNION ALL SELECT 4 AS old_id, 2 AS new_id
) AS mapping
WHERE NOT EXISTS (SELECT 1 FROM eostudio_migrations WHERE id = 'eostudio-f0f1d7676c19f6c5');

-- id map: maps (1 changed id(s))
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_map_maps` (
  `old_id` INT NOT NULL PRIMARY KEY,
  `new_id` INT NOT NULL
);
DELETE FROM `eostudio_map_maps`;
INSERT INTO `eostudio_map_maps` (`old_id`, `new_id`)
SELECT `old_id`, `new_id` FROM (
  SELECT 4 AS old_id, 1 AS new_id
) AS mapping
WHERE NOT EXISTS (SELECT 1 FROM eostudio_migrations WHERE id = 'eostudio-f0f1d7676c19f6c5');

-- id map: npcs (1 changed id(s))
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_map_npcs` (
  `old_id` INT NOT NULL PRIMARY KEY,
  `new_id` INT NOT NULL
);
DELETE FROM `eostudio_map_npcs`;
INSERT INTO `eostudio_map_npcs` (`old_id`, `new_id`)
SELECT `old_id`, `new_id` FROM (
  SELECT 5 AS old_id, 2 AS new_id
) AS mapping
WHERE NOT EXISTS (SELECT 1 FROM eostudio_migrations WHERE id = 'eostudio-f0f1d7676c19f6c5');

-- id map: quests (1 changed id(s))
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_map_quests` (
  `old_id` INT NOT NULL PRIMARY KEY,
  `new_id` INT NOT NULL
);
DELETE FROM `eostudio_map_quests`;
INSERT INTO `eostudio_map_quests` (`old_id`, `new_id`)
SELECT `old_id`, `new_id` FROM (
  SELECT 3 AS old_id, 1 AS new_id
) AS mapping
WHERE NOT EXISTS (SELECT 1 FROM eostudio_migrations WHERE id = 'eostudio-f0f1d7676c19f6c5');

-- id map: spells (1 changed id(s))
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_map_spells` (
  `old_id` INT NOT NULL PRIMARY KEY,
  `new_id` INT NOT NULL
);
DELETE FROM `eostudio_map_spells`;
INSERT INTO `eostudio_map_spells` (`old_id`, `new_id`)
SELECT `old_id`, `new_id` FROM (
  SELECT 2 AS old_id, 1 AS new_id
) AS mapping
WHERE NOT EXISTS (SELECT 1 FROM eostudio_migrations WHERE id = 'eostudio-f0f1d7676c19f6c5');

-- endl_characters.eq_boots <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_boots` = `m`.`old_id`
SET `c`.`eq_boots` = `m`.`new_id`;

-- endl_characters.eq_gloves <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_gloves` = `m`.`old_id`
SET `c`.`eq_gloves` = `m`.`new_id`;

-- endl_characters.eq_pants <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_pants` = `m`.`old_id`
SET `c`.`eq_pants` = `m`.`new_id`;

-- endl_characters.eq_armor <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_armor` = `m`.`old_id`
SET `c`.`eq_armor` = `m`.`new_id`;

-- endl_characters.eq_belt <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_belt` = `m`.`old_id`
SET `c`.`eq_belt` = `m`.`new_id`;

-- endl_characters.eq_necklage <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_necklage` = `m`.`old_id`
SET `c`.`eq_necklage` = `m`.`new_id`;

-- endl_characters.eq_hat <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_hat` = `m`.`old_id`
SET `c`.`eq_hat` = `m`.`new_id`;

-- endl_characters.eq_shield <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_shield` = `m`.`old_id`
SET `c`.`eq_shield` = `m`.`new_id`;

-- endl_characters.eq_weapon <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_weapon` = `m`.`old_id`
SET `c`.`eq_weapon` = `m`.`new_id`;

-- endl_characters.eq_ring_l <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_ring_l` = `m`.`old_id`
SET `c`.`eq_ring_l` = `m`.`new_id`;

-- endl_characters.eq_ring_r <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_ring_r` = `m`.`old_id`
SET `c`.`eq_ring_r` = `m`.`new_id`;

-- endl_characters.eq_armlet_l <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_armlet_l` = `m`.`old_id`
SET `c`.`eq_armlet_l` = `m`.`new_id`;

-- endl_characters.eq_armlet_r <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_armlet_r` = `m`.`old_id`
SET `c`.`eq_armlet_r` = `m`.`new_id`;

-- endl_characters.eq_bracer_l <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_bracer_l` = `m`.`old_id`
SET `c`.`eq_bracer_l` = `m`.`new_id`;

-- endl_characters.eq_bracer_r <- items (eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`eq_bracer_r` = `m`.`old_id`
SET `c`.`eq_bracer_r` = `m`.`new_id`;

-- endl_characters.ident_class <- classes (eo-verity schema.sqlite.sql:47 / schema.mysql.sql:37)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_classes` AS `m` ON `c`.`ident_class` = `m`.`old_id`
SET `c`.`ident_class` = `m`.`new_id`;

-- endl_characters.nav_map <- maps (eo-verity schema.sqlite.sql:62 / schema.mysql.sql:52)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_maps` AS `m` ON `c`.`nav_map` = `m`.`old_id`
SET `c`.`nav_map` = `m`.`new_id`;

-- endl_characters.citizenship <- inns (eo-verity schema.sqlite.sql:49 / schema.mysql.sql:39)
UPDATE `endl_characters` AS `c`
JOIN `eostudio_map_inns` AS `m` ON `c`.`citizenship` = `m`.`old_id`
SET `c`.`citizenship` = `m`.`new_id`;

-- endl_characters [invblob+invblob2] <- items (eo-verity schema.sqlite.sql:99-102 / schema.mysql.sql:89-92)
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_tok_0` (
  `ident` VARCHAR(255) NOT NULL,
  `ident_account` VARCHAR(255) NOT NULL,
  `n` INT NOT NULL,
  `token` TEXT,
  `rest` TEXT,
  `more` TINYINT NOT NULL
);
DELETE FROM `eostudio_tok_0`;
INSERT INTO `eostudio_tok_0` (`ident`, `ident_account`, `n`, `token`, `rest`, `more`)
WITH RECURSIVE `tokens`(`ident`, `ident_account`, `n`, `token`, `rest`, `more`) AS (
  SELECT `c`.`ident`, `c`.`ident_account`, 1,
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`invblob`, ''), IFNULL(`c`.`invblob2`, ''))) > 0, SUBSTRING_INDEX(CONCAT(IFNULL(`c`.`invblob`, ''), IFNULL(`c`.`invblob2`, '')), ':', 1), CONCAT(IFNULL(`c`.`invblob`, ''), IFNULL(`c`.`invblob2`, ''))),
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`invblob`, ''), IFNULL(`c`.`invblob2`, ''))) > 0, SUBSTRING(CONCAT(IFNULL(`c`.`invblob`, ''), IFNULL(`c`.`invblob2`, '')), LOCATE(':', CONCAT(IFNULL(`c`.`invblob`, ''), IFNULL(`c`.`invblob2`, ''))) + 1), ''),
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`invblob`, ''), IFNULL(`c`.`invblob2`, ''))) > 0, 1, 0)
  FROM `endl_characters` AS `c`
  WHERE CONCAT(IFNULL(`c`.`invblob`, ''), IFNULL(`c`.`invblob2`, '')) IS NOT NULL AND CONCAT(IFNULL(`c`.`invblob`, ''), IFNULL(`c`.`invblob2`, '')) <> ''
  UNION ALL
  SELECT `ident`, `ident_account`, `n` + 1,
    IF(LOCATE(':', `rest`) > 0, SUBSTRING_INDEX(`rest`, ':', 1), `rest`),
    IF(LOCATE(':', `rest`) > 0, SUBSTRING(`rest`, LOCATE(':', `rest`) + 1), ''),
    IF(LOCATE(':', `rest`) > 0, 1, 0)
  FROM `tokens`
  WHERE `more` = 1
)
SELECT `ident`, `ident_account`, `n`, `token`, `rest`, `more` FROM `tokens`;
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_new_0` (
  `ident` VARCHAR(255) NOT NULL,
  `ident_account` VARCHAR(255) NOT NULL,
  `value` LONGTEXT
);
DELETE FROM `eostudio_new_0`;
INSERT INTO `eostudio_new_0` (`ident`, `ident_account`, `value`)
SELECT `ident`, `ident_account`, GROUP_CONCAT(`new_token` ORDER BY `n` SEPARATOR ':')
FROM (
  SELECT `t`.`ident`, `t`.`ident_account`, `t`.`n`, CASE WHEN `t`.`n` % 2 = 1 AND (`t`.`token`) <> '' AND (`t`.`token`) = CAST(CAST((`t`.`token`) AS UNSIGNED) AS CHAR) THEN COALESCE((SELECT CAST(`m`.`new_id` AS CHAR) FROM `eostudio_map_items` AS `m` WHERE `m`.`old_id` = CAST((`t`.`token`) AS UNSIGNED)), `t`.`token`) ELSE `t`.`token` END AS `new_token`
  FROM `eostudio_tok_0` AS `t`
) AS `r`
GROUP BY `ident`, `ident_account`;
UPDATE `endl_characters` AS `c`
JOIN `eostudio_new_0` AS `r` ON `c`.`ident` = `r`.`ident` AND `c`.`ident_account` = `r`.`ident_account`
SET `c`.`invblob` = LEFT(`r`.`value`, 255),
  `c`.`invblob2` = IF(CHAR_LENGTH(`r`.`value`) > 255, SUBSTRING(`r`.`value`, 256), '');
DROP TEMPORARY TABLE IF EXISTS `eostudio_tok_0`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_new_0`;

-- endl_characters [invblob3+invblob4] <- items (eo-verity schema.sqlite.sql:99-102 / schema.mysql.sql:89-92)
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_tok_1` (
  `ident` VARCHAR(255) NOT NULL,
  `ident_account` VARCHAR(255) NOT NULL,
  `n` INT NOT NULL,
  `token` TEXT,
  `rest` TEXT,
  `more` TINYINT NOT NULL
);
DELETE FROM `eostudio_tok_1`;
INSERT INTO `eostudio_tok_1` (`ident`, `ident_account`, `n`, `token`, `rest`, `more`)
WITH RECURSIVE `tokens`(`ident`, `ident_account`, `n`, `token`, `rest`, `more`) AS (
  SELECT `c`.`ident`, `c`.`ident_account`, 1,
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`invblob3`, ''), IFNULL(`c`.`invblob4`, ''))) > 0, SUBSTRING_INDEX(CONCAT(IFNULL(`c`.`invblob3`, ''), IFNULL(`c`.`invblob4`, '')), ':', 1), CONCAT(IFNULL(`c`.`invblob3`, ''), IFNULL(`c`.`invblob4`, ''))),
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`invblob3`, ''), IFNULL(`c`.`invblob4`, ''))) > 0, SUBSTRING(CONCAT(IFNULL(`c`.`invblob3`, ''), IFNULL(`c`.`invblob4`, '')), LOCATE(':', CONCAT(IFNULL(`c`.`invblob3`, ''), IFNULL(`c`.`invblob4`, ''))) + 1), ''),
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`invblob3`, ''), IFNULL(`c`.`invblob4`, ''))) > 0, 1, 0)
  FROM `endl_characters` AS `c`
  WHERE CONCAT(IFNULL(`c`.`invblob3`, ''), IFNULL(`c`.`invblob4`, '')) IS NOT NULL AND CONCAT(IFNULL(`c`.`invblob3`, ''), IFNULL(`c`.`invblob4`, '')) <> ''
  UNION ALL
  SELECT `ident`, `ident_account`, `n` + 1,
    IF(LOCATE(':', `rest`) > 0, SUBSTRING_INDEX(`rest`, ':', 1), `rest`),
    IF(LOCATE(':', `rest`) > 0, SUBSTRING(`rest`, LOCATE(':', `rest`) + 1), ''),
    IF(LOCATE(':', `rest`) > 0, 1, 0)
  FROM `tokens`
  WHERE `more` = 1
)
SELECT `ident`, `ident_account`, `n`, `token`, `rest`, `more` FROM `tokens`;
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_new_1` (
  `ident` VARCHAR(255) NOT NULL,
  `ident_account` VARCHAR(255) NOT NULL,
  `value` LONGTEXT
);
DELETE FROM `eostudio_new_1`;
INSERT INTO `eostudio_new_1` (`ident`, `ident_account`, `value`)
SELECT `ident`, `ident_account`, GROUP_CONCAT(`new_token` ORDER BY `n` SEPARATOR ':')
FROM (
  SELECT `t`.`ident`, `t`.`ident_account`, `t`.`n`, CASE WHEN `t`.`n` % 2 = 1 AND (`t`.`token`) <> '' AND (`t`.`token`) = CAST(CAST((`t`.`token`) AS UNSIGNED) AS CHAR) THEN COALESCE((SELECT CAST(`m`.`new_id` AS CHAR) FROM `eostudio_map_items` AS `m` WHERE `m`.`old_id` = CAST((`t`.`token`) AS UNSIGNED)), `t`.`token`) ELSE `t`.`token` END AS `new_token`
  FROM `eostudio_tok_1` AS `t`
) AS `r`
GROUP BY `ident`, `ident_account`;
UPDATE `endl_characters` AS `c`
JOIN `eostudio_new_1` AS `r` ON `c`.`ident` = `r`.`ident` AND `c`.`ident_account` = `r`.`ident_account`
SET `c`.`invblob3` = LEFT(`r`.`value`, 255),
  `c`.`invblob4` = IF(CHAR_LENGTH(`r`.`value`) > 255, SUBSTRING(`r`.`value`, 256), '');
DROP TEMPORARY TABLE IF EXISTS `eostudio_tok_1`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_new_1`;

-- endl_characters [skillblob+skillblob2] <- spells (eo-verity schema.sqlite.sql:103-105 / schema.mysql.sql:93-95)
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_tok_2` (
  `ident` VARCHAR(255) NOT NULL,
  `ident_account` VARCHAR(255) NOT NULL,
  `n` INT NOT NULL,
  `token` TEXT,
  `rest` TEXT,
  `more` TINYINT NOT NULL
);
DELETE FROM `eostudio_tok_2`;
INSERT INTO `eostudio_tok_2` (`ident`, `ident_account`, `n`, `token`, `rest`, `more`)
WITH RECURSIVE `tokens`(`ident`, `ident_account`, `n`, `token`, `rest`, `more`) AS (
  SELECT `c`.`ident`, `c`.`ident_account`, 1,
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`skillblob`, ''), IFNULL(`c`.`skillblob2`, ''))) > 0, SUBSTRING_INDEX(CONCAT(IFNULL(`c`.`skillblob`, ''), IFNULL(`c`.`skillblob2`, '')), ':', 1), CONCAT(IFNULL(`c`.`skillblob`, ''), IFNULL(`c`.`skillblob2`, ''))),
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`skillblob`, ''), IFNULL(`c`.`skillblob2`, ''))) > 0, SUBSTRING(CONCAT(IFNULL(`c`.`skillblob`, ''), IFNULL(`c`.`skillblob2`, '')), LOCATE(':', CONCAT(IFNULL(`c`.`skillblob`, ''), IFNULL(`c`.`skillblob2`, ''))) + 1), ''),
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`skillblob`, ''), IFNULL(`c`.`skillblob2`, ''))) > 0, 1, 0)
  FROM `endl_characters` AS `c`
  WHERE CONCAT(IFNULL(`c`.`skillblob`, ''), IFNULL(`c`.`skillblob2`, '')) IS NOT NULL AND CONCAT(IFNULL(`c`.`skillblob`, ''), IFNULL(`c`.`skillblob2`, '')) <> ''
  UNION ALL
  SELECT `ident`, `ident_account`, `n` + 1,
    IF(LOCATE(':', `rest`) > 0, SUBSTRING_INDEX(`rest`, ':', 1), `rest`),
    IF(LOCATE(':', `rest`) > 0, SUBSTRING(`rest`, LOCATE(':', `rest`) + 1), ''),
    IF(LOCATE(':', `rest`) > 0, 1, 0)
  FROM `tokens`
  WHERE `more` = 1
)
SELECT `ident`, `ident_account`, `n`, `token`, `rest`, `more` FROM `tokens`;
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_new_2` (
  `ident` VARCHAR(255) NOT NULL,
  `ident_account` VARCHAR(255) NOT NULL,
  `value` LONGTEXT
);
DELETE FROM `eostudio_new_2`;
INSERT INTO `eostudio_new_2` (`ident`, `ident_account`, `value`)
SELECT `ident`, `ident_account`, GROUP_CONCAT(`new_token` ORDER BY `n` SEPARATOR ':')
FROM (
  SELECT `t`.`ident`, `t`.`ident_account`, `t`.`n`, CASE WHEN `t`.`n` % 2 = 1 AND (`t`.`token`) <> '' AND (`t`.`token`) = CAST(CAST((`t`.`token`) AS UNSIGNED) AS CHAR) THEN COALESCE((SELECT CAST(`m`.`new_id` AS CHAR) FROM `eostudio_map_spells` AS `m` WHERE `m`.`old_id` = CAST((`t`.`token`) AS UNSIGNED)), `t`.`token`) ELSE `t`.`token` END AS `new_token`
  FROM `eostudio_tok_2` AS `t`
) AS `r`
GROUP BY `ident`, `ident_account`;
UPDATE `endl_characters` AS `c`
JOIN `eostudio_new_2` AS `r` ON `c`.`ident` = `r`.`ident` AND `c`.`ident_account` = `r`.`ident_account`
SET `c`.`skillblob` = LEFT(`r`.`value`, 255),
  `c`.`skillblob2` = IF(CHAR_LENGTH(`r`.`value`) > 255, SUBSTRING(`r`.`value`, 256), '');
DROP TEMPORARY TABLE IF EXISTS `eostudio_tok_2`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_new_2`;

-- endl_characters [questcache] <- quests (eo-verity schema.sqlite.sql:108 / schema.mysql.sql:98)
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_tok_3` (
  `ident` VARCHAR(255) NOT NULL,
  `ident_account` VARCHAR(255) NOT NULL,
  `n` INT NOT NULL,
  `token` TEXT,
  `rest` TEXT,
  `more` TINYINT NOT NULL
);
DELETE FROM `eostudio_tok_3`;
INSERT INTO `eostudio_tok_3` (`ident`, `ident_account`, `n`, `token`, `rest`, `more`)
WITH RECURSIVE `tokens`(`ident`, `ident_account`, `n`, `token`, `rest`, `more`) AS (
  SELECT `c`.`ident`, `c`.`ident_account`, 1,
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`questcache`, ''))) > 0, SUBSTRING_INDEX(CONCAT(IFNULL(`c`.`questcache`, '')), ':', 1), CONCAT(IFNULL(`c`.`questcache`, ''))),
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`questcache`, ''))) > 0, SUBSTRING(CONCAT(IFNULL(`c`.`questcache`, '')), LOCATE(':', CONCAT(IFNULL(`c`.`questcache`, ''))) + 1), ''),
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`questcache`, ''))) > 0, 1, 0)
  FROM `endl_characters` AS `c`
  WHERE CONCAT(IFNULL(`c`.`questcache`, '')) IS NOT NULL AND CONCAT(IFNULL(`c`.`questcache`, '')) <> ''
  UNION ALL
  SELECT `ident`, `ident_account`, `n` + 1,
    IF(LOCATE(':', `rest`) > 0, SUBSTRING_INDEX(`rest`, ':', 1), `rest`),
    IF(LOCATE(':', `rest`) > 0, SUBSTRING(`rest`, LOCATE(':', `rest`) + 1), ''),
    IF(LOCATE(':', `rest`) > 0, 1, 0)
  FROM `tokens`
  WHERE `more` = 1
)
SELECT `ident`, `ident_account`, `n`, `token`, `rest`, `more` FROM `tokens`;
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_new_3` (
  `ident` VARCHAR(255) NOT NULL,
  `ident_account` VARCHAR(255) NOT NULL,
  `value` LONGTEXT
);
DELETE FROM `eostudio_new_3`;
INSERT INTO `eostudio_new_3` (`ident`, `ident_account`, `value`)
SELECT `ident`, `ident_account`, GROUP_CONCAT(`new_token` ORDER BY `n` SEPARATOR ':')
FROM (
  SELECT `t`.`ident`, `t`.`ident_account`, `t`.`n`, CASE WHEN MOD(`t`.`n` - 1, 8) = 0 AND (`t`.`token`) <> '' AND (`t`.`token`) = CAST(CAST((`t`.`token`) AS UNSIGNED) AS CHAR) THEN COALESCE((SELECT CAST(`m`.`new_id` AS CHAR) FROM `eostudio_map_quests` AS `m` WHERE `m`.`old_id` = CAST((`t`.`token`) AS UNSIGNED)), `t`.`token`) ELSE `t`.`token` END AS `new_token`
  FROM `eostudio_tok_3` AS `t`
) AS `r`
GROUP BY `ident`, `ident_account`;
UPDATE `endl_characters` AS `c`
JOIN `eostudio_new_3` AS `r` ON `c`.`ident` = `r`.`ident` AND `c`.`ident_account` = `r`.`ident_account`
SET `c`.`questcache` = `r`.`value`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_tok_3`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_new_3`;

-- endl_characters [questblob+questblob2] <- quests (eo-verity schema.sqlite.sql:106-108 / schema.mysql.sql:96-98)
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_tok_4` (
  `ident` VARCHAR(255) NOT NULL,
  `ident_account` VARCHAR(255) NOT NULL,
  `n` INT NOT NULL,
  `token` TEXT,
  `rest` TEXT,
  `more` TINYINT NOT NULL
);
DELETE FROM `eostudio_tok_4`;
INSERT INTO `eostudio_tok_4` (`ident`, `ident_account`, `n`, `token`, `rest`, `more`)
WITH RECURSIVE `tokens`(`ident`, `ident_account`, `n`, `token`, `rest`, `more`) AS (
  SELECT `c`.`ident`, `c`.`ident_account`, 1,
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`questblob`, ''), IFNULL(`c`.`questblob2`, ''))) > 0, SUBSTRING_INDEX(CONCAT(IFNULL(`c`.`questblob`, ''), IFNULL(`c`.`questblob2`, '')), ':', 1), CONCAT(IFNULL(`c`.`questblob`, ''), IFNULL(`c`.`questblob2`, ''))),
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`questblob`, ''), IFNULL(`c`.`questblob2`, ''))) > 0, SUBSTRING(CONCAT(IFNULL(`c`.`questblob`, ''), IFNULL(`c`.`questblob2`, '')), LOCATE(':', CONCAT(IFNULL(`c`.`questblob`, ''), IFNULL(`c`.`questblob2`, ''))) + 1), ''),
    IF(LOCATE(':', CONCAT(IFNULL(`c`.`questblob`, ''), IFNULL(`c`.`questblob2`, ''))) > 0, 1, 0)
  FROM `endl_characters` AS `c`
  WHERE CONCAT(IFNULL(`c`.`questblob`, ''), IFNULL(`c`.`questblob2`, '')) IS NOT NULL AND CONCAT(IFNULL(`c`.`questblob`, ''), IFNULL(`c`.`questblob2`, '')) <> ''
  UNION ALL
  SELECT `ident`, `ident_account`, `n` + 1,
    IF(LOCATE(':', `rest`) > 0, SUBSTRING_INDEX(`rest`, ':', 1), `rest`),
    IF(LOCATE(':', `rest`) > 0, SUBSTRING(`rest`, LOCATE(':', `rest`) + 1), ''),
    IF(LOCATE(':', `rest`) > 0, 1, 0)
  FROM `tokens`
  WHERE `more` = 1
)
SELECT `ident`, `ident_account`, `n`, `token`, `rest`, `more` FROM `tokens`;
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_new_4` (
  `ident` VARCHAR(255) NOT NULL,
  `ident_account` VARCHAR(255) NOT NULL,
  `value` LONGTEXT
);
DELETE FROM `eostudio_new_4`;
INSERT INTO `eostudio_new_4` (`ident`, `ident_account`, `value`)
SELECT `ident`, `ident_account`, GROUP_CONCAT(`new_token` ORDER BY `n` SEPARATOR ':')
FROM (
  SELECT `t`.`ident`, `t`.`ident_account`, `t`.`n`, CASE WHEN 1 = 1 AND (`t`.`token`) <> '' AND (`t`.`token`) = CAST(CAST((`t`.`token`) AS UNSIGNED) AS CHAR) THEN COALESCE((SELECT CAST(`m`.`new_id` AS CHAR) FROM `eostudio_map_quests` AS `m` WHERE `m`.`old_id` = CAST((`t`.`token`) AS UNSIGNED)), `t`.`token`) ELSE `t`.`token` END AS `new_token`
  FROM `eostudio_tok_4` AS `t`
) AS `r`
GROUP BY `ident`, `ident_account`;
UPDATE `endl_characters` AS `c`
JOIN `eostudio_new_4` AS `r` ON `c`.`ident` = `r`.`ident` AND `c`.`ident_account` = `r`.`ident_account`
SET `c`.`questblob` = LEFT(`r`.`value`, 255),
  `c`.`questblob2` = IF(CHAR_LENGTH(`r`.`value`) > 255, SUBSTRING(`r`.`value`, 256), '');
DROP TEMPORARY TABLE IF EXISTS `eostudio_tok_4`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_new_4`;

-- note: skincolor is a skin enum, not an id into a record table; left unchanged.
INSERT IGNORE INTO `eostudio_migrations` (`id`) VALUES ('eostudio-f0f1d7676c19f6c5');
COMMIT;
