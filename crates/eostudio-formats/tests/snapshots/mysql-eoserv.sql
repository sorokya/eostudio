-- EO Studio player-data id migration
-- migration id: eostudio-f0f1d7676c19f6c5
-- server schema: eoserv (schema rows: ../etheos/install.sql)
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

-- characters.class <- classes (etheos install.sql:29)
UPDATE `characters` AS `c`
JOIN `eostudio_map_classes` AS `m` ON `c`.`class` = `m`.`old_id`
SET `c`.`class` = `m`.`new_id`;

-- characters.map <- maps (etheos install.sql:34)
UPDATE `characters` AS `c`
JOIN `eostudio_map_maps` AS `m` ON `c`.`map` = `m`.`old_id`
SET `c`.`map` = `m`.`new_id`;

-- characters [inventory] <- items (etheos install.sql:57)
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_tok_0` (
  `name` VARCHAR(255) NOT NULL,
  `n` INT NOT NULL,
  `token` TEXT,
  `rest` TEXT,
  `more` TINYINT NOT NULL
);
DELETE FROM `eostudio_tok_0`;
INSERT INTO `eostudio_tok_0` (`name`, `n`, `token`, `rest`, `more`)
WITH RECURSIVE `tokens`(`name`, `n`, `token`, `rest`, `more`) AS (
  SELECT `c`.`name`, 1,
    IF(LOCATE(';', CONCAT(IFNULL(`c`.`inventory`, ''))) > 0, SUBSTRING_INDEX(CONCAT(IFNULL(`c`.`inventory`, '')), ';', 1), CONCAT(IFNULL(`c`.`inventory`, ''))),
    IF(LOCATE(';', CONCAT(IFNULL(`c`.`inventory`, ''))) > 0, SUBSTRING(CONCAT(IFNULL(`c`.`inventory`, '')), LOCATE(';', CONCAT(IFNULL(`c`.`inventory`, ''))) + 1), ''),
    IF(LOCATE(';', CONCAT(IFNULL(`c`.`inventory`, ''))) > 0, 1, 0)
  FROM `characters` AS `c`
  WHERE CONCAT(IFNULL(`c`.`inventory`, '')) IS NOT NULL AND CONCAT(IFNULL(`c`.`inventory`, '')) <> ''
  UNION ALL
  SELECT `name`, `n` + 1,
    IF(LOCATE(';', `rest`) > 0, SUBSTRING_INDEX(`rest`, ';', 1), `rest`),
    IF(LOCATE(';', `rest`) > 0, SUBSTRING(`rest`, LOCATE(';', `rest`) + 1), ''),
    IF(LOCATE(';', `rest`) > 0, 1, 0)
  FROM `tokens`
  WHERE `more` = 1
)
SELECT `name`, `n`, `token`, `rest`, `more` FROM `tokens`;
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_new_0` (
  `name` VARCHAR(255) NOT NULL,
  `value` LONGTEXT
);
DELETE FROM `eostudio_new_0`;
INSERT INTO `eostudio_new_0` (`name`, `value`)
SELECT `name`, GROUP_CONCAT(`new_token` ORDER BY `n` SEPARATOR ';')
FROM (
  SELECT `t`.`name`, `t`.`n`, CASE WHEN LOCATE(',', `t`.`token`) > 0 AND (IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) <> '' AND (IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) = CAST(CAST((IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) AS UNSIGNED) AS CHAR) THEN CONCAT(COALESCE((SELECT CAST(`m`.`new_id` AS CHAR) FROM `eostudio_map_items` AS `m` WHERE `m`.`old_id` = CAST((IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) AS UNSIGNED)), (IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), ''))), SUBSTRING(`t`.`token`, LOCATE(',', `t`.`token`))) ELSE `t`.`token` END AS `new_token`
  FROM `eostudio_tok_0` AS `t`
) AS `r`
GROUP BY `name`;
UPDATE `characters` AS `c`
JOIN `eostudio_new_0` AS `r` ON `c`.`name` = `r`.`name`
SET `c`.`inventory` = `r`.`value`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_tok_0`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_new_0`;

-- characters [bank] <- items (etheos install.sql:58)
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_tok_1` (
  `name` VARCHAR(255) NOT NULL,
  `n` INT NOT NULL,
  `token` TEXT,
  `rest` TEXT,
  `more` TINYINT NOT NULL
);
DELETE FROM `eostudio_tok_1`;
INSERT INTO `eostudio_tok_1` (`name`, `n`, `token`, `rest`, `more`)
WITH RECURSIVE `tokens`(`name`, `n`, `token`, `rest`, `more`) AS (
  SELECT `c`.`name`, 1,
    IF(LOCATE(';', CONCAT(IFNULL(`c`.`bank`, ''))) > 0, SUBSTRING_INDEX(CONCAT(IFNULL(`c`.`bank`, '')), ';', 1), CONCAT(IFNULL(`c`.`bank`, ''))),
    IF(LOCATE(';', CONCAT(IFNULL(`c`.`bank`, ''))) > 0, SUBSTRING(CONCAT(IFNULL(`c`.`bank`, '')), LOCATE(';', CONCAT(IFNULL(`c`.`bank`, ''))) + 1), ''),
    IF(LOCATE(';', CONCAT(IFNULL(`c`.`bank`, ''))) > 0, 1, 0)
  FROM `characters` AS `c`
  WHERE CONCAT(IFNULL(`c`.`bank`, '')) IS NOT NULL AND CONCAT(IFNULL(`c`.`bank`, '')) <> ''
  UNION ALL
  SELECT `name`, `n` + 1,
    IF(LOCATE(';', `rest`) > 0, SUBSTRING_INDEX(`rest`, ';', 1), `rest`),
    IF(LOCATE(';', `rest`) > 0, SUBSTRING(`rest`, LOCATE(';', `rest`) + 1), ''),
    IF(LOCATE(';', `rest`) > 0, 1, 0)
  FROM `tokens`
  WHERE `more` = 1
)
SELECT `name`, `n`, `token`, `rest`, `more` FROM `tokens`;
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_new_1` (
  `name` VARCHAR(255) NOT NULL,
  `value` LONGTEXT
);
DELETE FROM `eostudio_new_1`;
INSERT INTO `eostudio_new_1` (`name`, `value`)
SELECT `name`, GROUP_CONCAT(`new_token` ORDER BY `n` SEPARATOR ';')
FROM (
  SELECT `t`.`name`, `t`.`n`, CASE WHEN LOCATE(',', `t`.`token`) > 0 AND (IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) <> '' AND (IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) = CAST(CAST((IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) AS UNSIGNED) AS CHAR) THEN CONCAT(COALESCE((SELECT CAST(`m`.`new_id` AS CHAR) FROM `eostudio_map_items` AS `m` WHERE `m`.`old_id` = CAST((IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) AS UNSIGNED)), (IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), ''))), SUBSTRING(`t`.`token`, LOCATE(',', `t`.`token`))) ELSE `t`.`token` END AS `new_token`
  FROM `eostudio_tok_1` AS `t`
) AS `r`
GROUP BY `name`;
UPDATE `characters` AS `c`
JOIN `eostudio_new_1` AS `r` ON `c`.`name` = `r`.`name`
SET `c`.`bank` = `r`.`value`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_tok_1`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_new_1`;

-- characters [paperdoll] <- items (etheos install.sql:59)
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_tok_2` (
  `name` VARCHAR(255) NOT NULL,
  `n` INT NOT NULL,
  `token` TEXT,
  `rest` TEXT,
  `more` TINYINT NOT NULL
);
DELETE FROM `eostudio_tok_2`;
INSERT INTO `eostudio_tok_2` (`name`, `n`, `token`, `rest`, `more`)
WITH RECURSIVE `tokens`(`name`, `n`, `token`, `rest`, `more`) AS (
  SELECT `c`.`name`, 1,
    IF(LOCATE(',', CONCAT(IFNULL(`c`.`paperdoll`, ''))) > 0, SUBSTRING_INDEX(CONCAT(IFNULL(`c`.`paperdoll`, '')), ',', 1), CONCAT(IFNULL(`c`.`paperdoll`, ''))),
    IF(LOCATE(',', CONCAT(IFNULL(`c`.`paperdoll`, ''))) > 0, SUBSTRING(CONCAT(IFNULL(`c`.`paperdoll`, '')), LOCATE(',', CONCAT(IFNULL(`c`.`paperdoll`, ''))) + 1), ''),
    IF(LOCATE(',', CONCAT(IFNULL(`c`.`paperdoll`, ''))) > 0, 1, 0)
  FROM `characters` AS `c`
  WHERE CONCAT(IFNULL(`c`.`paperdoll`, '')) IS NOT NULL AND CONCAT(IFNULL(`c`.`paperdoll`, '')) <> ''
  UNION ALL
  SELECT `name`, `n` + 1,
    IF(LOCATE(',', `rest`) > 0, SUBSTRING_INDEX(`rest`, ',', 1), `rest`),
    IF(LOCATE(',', `rest`) > 0, SUBSTRING(`rest`, LOCATE(',', `rest`) + 1), ''),
    IF(LOCATE(',', `rest`) > 0, 1, 0)
  FROM `tokens`
  WHERE `more` = 1
)
SELECT `name`, `n`, `token`, `rest`, `more` FROM `tokens`;
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_new_2` (
  `name` VARCHAR(255) NOT NULL,
  `value` LONGTEXT
);
DELETE FROM `eostudio_new_2`;
INSERT INTO `eostudio_new_2` (`name`, `value`)
SELECT `name`, GROUP_CONCAT(`new_token` ORDER BY `n` SEPARATOR ',')
FROM (
  SELECT `t`.`name`, `t`.`n`, CASE WHEN 1 = 1 AND (`t`.`token`) <> '' AND (`t`.`token`) = CAST(CAST((`t`.`token`) AS UNSIGNED) AS CHAR) THEN COALESCE((SELECT CAST(`m`.`new_id` AS CHAR) FROM `eostudio_map_items` AS `m` WHERE `m`.`old_id` = CAST((`t`.`token`) AS UNSIGNED)), `t`.`token`) ELSE `t`.`token` END AS `new_token`
  FROM `eostudio_tok_2` AS `t`
) AS `r`
GROUP BY `name`;
UPDATE `characters` AS `c`
JOIN `eostudio_new_2` AS `r` ON `c`.`name` = `r`.`name`
SET `c`.`paperdoll` = `r`.`value`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_tok_2`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_new_2`;

-- characters [spells] <- spells (etheos install.sql:60)
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_tok_3` (
  `name` VARCHAR(255) NOT NULL,
  `n` INT NOT NULL,
  `token` TEXT,
  `rest` TEXT,
  `more` TINYINT NOT NULL
);
DELETE FROM `eostudio_tok_3`;
INSERT INTO `eostudio_tok_3` (`name`, `n`, `token`, `rest`, `more`)
WITH RECURSIVE `tokens`(`name`, `n`, `token`, `rest`, `more`) AS (
  SELECT `c`.`name`, 1,
    IF(LOCATE(';', CONCAT(IFNULL(`c`.`spells`, ''))) > 0, SUBSTRING_INDEX(CONCAT(IFNULL(`c`.`spells`, '')), ';', 1), CONCAT(IFNULL(`c`.`spells`, ''))),
    IF(LOCATE(';', CONCAT(IFNULL(`c`.`spells`, ''))) > 0, SUBSTRING(CONCAT(IFNULL(`c`.`spells`, '')), LOCATE(';', CONCAT(IFNULL(`c`.`spells`, ''))) + 1), ''),
    IF(LOCATE(';', CONCAT(IFNULL(`c`.`spells`, ''))) > 0, 1, 0)
  FROM `characters` AS `c`
  WHERE CONCAT(IFNULL(`c`.`spells`, '')) IS NOT NULL AND CONCAT(IFNULL(`c`.`spells`, '')) <> ''
  UNION ALL
  SELECT `name`, `n` + 1,
    IF(LOCATE(';', `rest`) > 0, SUBSTRING_INDEX(`rest`, ';', 1), `rest`),
    IF(LOCATE(';', `rest`) > 0, SUBSTRING(`rest`, LOCATE(';', `rest`) + 1), ''),
    IF(LOCATE(';', `rest`) > 0, 1, 0)
  FROM `tokens`
  WHERE `more` = 1
)
SELECT `name`, `n`, `token`, `rest`, `more` FROM `tokens`;
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_new_3` (
  `name` VARCHAR(255) NOT NULL,
  `value` LONGTEXT
);
DELETE FROM `eostudio_new_3`;
INSERT INTO `eostudio_new_3` (`name`, `value`)
SELECT `name`, GROUP_CONCAT(`new_token` ORDER BY `n` SEPARATOR ';')
FROM (
  SELECT `t`.`name`, `t`.`n`, CASE WHEN LOCATE(',', `t`.`token`) > 0 AND (IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) <> '' AND (IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) = CAST(CAST((IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) AS UNSIGNED) AS CHAR) THEN CONCAT(COALESCE((SELECT CAST(`m`.`new_id` AS CHAR) FROM `eostudio_map_spells` AS `m` WHERE `m`.`old_id` = CAST((IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) AS UNSIGNED)), (IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), ''))), SUBSTRING(`t`.`token`, LOCATE(',', `t`.`token`))) ELSE `t`.`token` END AS `new_token`
  FROM `eostudio_tok_3` AS `t`
) AS `r`
GROUP BY `name`;
UPDATE `characters` AS `c`
JOIN `eostudio_new_3` AS `r` ON `c`.`name` = `r`.`name`
SET `c`.`spells` = `r`.`value`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_tok_3`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_new_3`;

-- characters [quest] <- quests (etheos install.sql:64)
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_tok_4` (
  `name` VARCHAR(255) NOT NULL,
  `n` INT NOT NULL,
  `token` TEXT,
  `rest` TEXT,
  `more` TINYINT NOT NULL
);
DELETE FROM `eostudio_tok_4`;
INSERT INTO `eostudio_tok_4` (`name`, `n`, `token`, `rest`, `more`)
WITH RECURSIVE `tokens`(`name`, `n`, `token`, `rest`, `more`) AS (
  SELECT `c`.`name`, 1,
    IF(LOCATE(';', CONCAT(IFNULL(`c`.`quest`, ''))) > 0, SUBSTRING_INDEX(CONCAT(IFNULL(`c`.`quest`, '')), ';', 1), CONCAT(IFNULL(`c`.`quest`, ''))),
    IF(LOCATE(';', CONCAT(IFNULL(`c`.`quest`, ''))) > 0, SUBSTRING(CONCAT(IFNULL(`c`.`quest`, '')), LOCATE(';', CONCAT(IFNULL(`c`.`quest`, ''))) + 1), ''),
    IF(LOCATE(';', CONCAT(IFNULL(`c`.`quest`, ''))) > 0, 1, 0)
  FROM `characters` AS `c`
  WHERE CONCAT(IFNULL(`c`.`quest`, '')) IS NOT NULL AND CONCAT(IFNULL(`c`.`quest`, '')) <> ''
  UNION ALL
  SELECT `name`, `n` + 1,
    IF(LOCATE(';', `rest`) > 0, SUBSTRING_INDEX(`rest`, ';', 1), `rest`),
    IF(LOCATE(';', `rest`) > 0, SUBSTRING(`rest`, LOCATE(';', `rest`) + 1), ''),
    IF(LOCATE(';', `rest`) > 0, 1, 0)
  FROM `tokens`
  WHERE `more` = 1
)
SELECT `name`, `n`, `token`, `rest`, `more` FROM `tokens`;
CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_new_4` (
  `name` VARCHAR(255) NOT NULL,
  `value` LONGTEXT
);
DELETE FROM `eostudio_new_4`;
INSERT INTO `eostudio_new_4` (`name`, `value`)
SELECT `name`, GROUP_CONCAT(`new_token` ORDER BY `n` SEPARATOR ';')
FROM (
  SELECT `t`.`name`, `t`.`n`, CASE WHEN LOCATE(',', `t`.`token`) > 0 AND (IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) <> '' AND (IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) = CAST(CAST((IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) AS UNSIGNED) AS CHAR) THEN CONCAT(COALESCE((SELECT CAST(`m`.`new_id` AS CHAR) FROM `eostudio_map_quests` AS `m` WHERE `m`.`old_id` = CAST((IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), '')) AS UNSIGNED)), (IF(LOCATE(',', `t`.`token`) > 0, SUBSTRING_INDEX(`t`.`token`, ',', 1), ''))), SUBSTRING(`t`.`token`, LOCATE(',', `t`.`token`))) ELSE `t`.`token` END AS `new_token`
  FROM `eostudio_tok_4` AS `t`
) AS `r`
GROUP BY `name`;
UPDATE `characters` AS `c`
JOIN `eostudio_new_4` AS `r` ON `c`.`name` = `r`.`name`
SET `c`.`quest` = `r`.`value`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_tok_4`;
DROP TEMPORARY TABLE IF EXISTS `eostudio_new_4`;

-- note: race is a skin enum and home is an inn name string, not numeric record ids; left unchanged.
INSERT IGNORE INTO `eostudio_migrations` (`id`) VALUES ('eostudio-f0f1d7676c19f6c5');
COMMIT;
