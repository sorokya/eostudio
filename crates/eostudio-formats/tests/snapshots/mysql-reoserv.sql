-- EO Studio player-data id migration
-- migration id: eostudio-f0f1d7676c19f6c5
-- server schema: reoserv (schema rows: ../reoserv/data/migrations/0001-bootstrap.mysql.sql)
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

-- characters.boots <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`boots` = `m`.`old_id`
SET `c`.`boots` = `m`.`new_id`;

-- characters.accessory <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`accessory` = `m`.`old_id`
SET `c`.`accessory` = `m`.`new_id`;

-- characters.gloves <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`gloves` = `m`.`old_id`
SET `c`.`gloves` = `m`.`new_id`;

-- characters.belt <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`belt` = `m`.`old_id`
SET `c`.`belt` = `m`.`new_id`;

-- characters.armor <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`armor` = `m`.`old_id`
SET `c`.`armor` = `m`.`new_id`;

-- characters.necklace <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`necklace` = `m`.`old_id`
SET `c`.`necklace` = `m`.`new_id`;

-- characters.hat <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`hat` = `m`.`old_id`
SET `c`.`hat` = `m`.`new_id`;

-- characters.shield <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`shield` = `m`.`old_id`
SET `c`.`shield` = `m`.`new_id`;

-- characters.weapon <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`weapon` = `m`.`old_id`
SET `c`.`weapon` = `m`.`new_id`;

-- characters.ring <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`ring` = `m`.`old_id`
SET `c`.`ring` = `m`.`new_id`;

-- characters.ring2 <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`ring2` = `m`.`old_id`
SET `c`.`ring2` = `m`.`new_id`;

-- characters.armlet <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`armlet` = `m`.`old_id`
SET `c`.`armlet` = `m`.`new_id`;

-- characters.armlet2 <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`armlet2` = `m`.`old_id`
SET `c`.`armlet2` = `m`.`new_id`;

-- characters.bracer <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`bracer` = `m`.`old_id`
SET `c`.`bracer` = `m`.`new_id`;

-- characters.bracer2 <- items (reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115)
UPDATE `characters` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`bracer2` = `m`.`old_id`
SET `c`.`bracer2` = `m`.`new_id`;

-- characters.class <- classes (reoserv 0001-bootstrap.sqlite.sql:73 / .mysql.sql:77)
UPDATE `characters` AS `c`
JOIN `eostudio_map_classes` AS `m` ON `c`.`class` = `m`.`old_id`
SET `c`.`class` = `m`.`new_id`;

-- characters.map <- maps (reoserv 0001-bootstrap.sqlite.sql:62 / .mysql.sql:66)
UPDATE `characters` AS `c`
JOIN `eostudio_map_maps` AS `m` ON `c`.`map` = `m`.`old_id`
SET `c`.`map` = `m`.`new_id`;

-- character_inventory.item_id <- items (reoserv 0001-bootstrap.sqlite.sql:127-133 / .mysql.sql:132-138)
UPDATE `character_inventory` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`item_id` = `m`.`old_id`
SET `c`.`item_id` = `m`.`new_id`;

-- character_bank.item_id <- items (reoserv 0001-bootstrap.sqlite.sql:118-124 / .mysql.sql:123-129)
UPDATE `character_bank` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`item_id` = `m`.`old_id`
SET `c`.`item_id` = `m`.`new_id`;

-- character_auto_pickup.item_id <- items (reoserv 0001-bootstrap.sqlite.sql:169-174 / .mysql.sql:175-180)
UPDATE `character_auto_pickup` AS `c`
JOIN `eostudio_map_items` AS `m` ON `c`.`item_id` = `m`.`old_id`
SET `c`.`item_id` = `m`.`new_id`;

-- character_spells.spell_id <- spells (reoserv 0001-bootstrap.sqlite.sql:149-155 / .mysql.sql:154-160)
UPDATE `character_spells` AS `c`
JOIN `eostudio_map_spells` AS `m` ON `c`.`spell_id` = `m`.`old_id`
SET `c`.`spell_id` = `m`.`new_id`;

-- character_quest_progress.quest_id <- quests (reoserv 0001-bootstrap.sqlite.sql:136-146 / .mysql.sql:141-151)
UPDATE `character_quest_progress` AS `c`
JOIN `eostudio_map_quests` AS `m` ON `c`.`quest_id` = `m`.`old_id`
SET `c`.`quest_id` = `m`.`new_id`;

-- note: character_quest_progress.npc_kills is a JSON object keyed by NPC id; SQL scripts leave it for `eostudio-cli migrate-db` (reoserv 0001-bootstrap.sqlite.sql:140 / .mysql.sql:145).
-- note: race is a skin enum and home is an inn name string, not numeric record ids; left unchanged.
INSERT IGNORE INTO `eostudio_migrations` (`id`) VALUES ('eostudio-f0f1d7676c19f6c5');
COMMIT;
