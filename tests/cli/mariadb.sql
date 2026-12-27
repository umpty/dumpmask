/*M!999999\- enable the sandbox mode */ 
-- MariaDB dump 10.20-11.8.10-MariaDB, for debian-linux-gnu (aarch64)
--
-- Host: localhost    Database: shop
-- ------------------------------------------------------
-- Server version	11.8.10-MariaDB-ubu2404-log

/*!40101 SET @OLD_CHARACTER_SET_CLIENT=@@CHARACTER_SET_CLIENT */;
/*!40101 SET @OLD_CHARACTER_SET_RESULTS=@@CHARACTER_SET_RESULTS */;
/*!40101 SET @OLD_COLLATION_CONNECTION=@@COLLATION_CONNECTION */;
/*!40101 SET NAMES utf8mb4 */;
/*!40103 SET @OLD_TIME_ZONE=@@TIME_ZONE */;
/*!40103 SET TIME_ZONE='+00:00' */;
/*!40014 SET @OLD_UNIQUE_CHECKS=@@UNIQUE_CHECKS, UNIQUE_CHECKS=0 */;
/*!40014 SET @OLD_FOREIGN_KEY_CHECKS=@@FOREIGN_KEY_CHECKS, FOREIGN_KEY_CHECKS=0 */;
/*!40101 SET @OLD_SQL_MODE=@@SQL_MODE, SQL_MODE='NO_AUTO_VALUE_ON_ZERO' */;
/*M!100616 SET @OLD_NOTE_VERBOSITY=@@NOTE_VERBOSITY, NOTE_VERBOSITY=0 */;

--
-- Sequence structure for `numbers`
--

DROP SEQUENCE IF EXISTS `numbers`;
CREATE SEQUENCE `numbers` start with 88 minvalue 1 maxvalue 9223372036854775806 increment by 2 cache 1000 nocycle ENGINE=InnoDB;
DO SETVAL(`numbers`, 88, 0);

--
-- Temporary table structure for view `marked`
--

DROP TABLE IF EXISTS `marked`;
/*!50001 DROP VIEW IF EXISTS `marked`*/;
SET @saved_cs_client     = @@character_set_client;
SET character_set_client = utf8mb4;
/*!50001 CREATE VIEW `marked` AS SELECT
 NULL AS `id`,
 NULL AS `mark` */;
SET character_set_client = @saved_cs_client;

--
-- Table structure for table `nothing_in_it`
--

DROP TABLE IF EXISTS `nothing_in_it`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!40101 SET character_set_client = utf8mb4 */;
CREATE TABLE `nothing_in_it` (
  `id` int(11) NOT NULL,
  `mail` varchar(40) DEFAULT 'qqmark@corp.nl',
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_uca1400_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `nothing_in_it`
--

SET @OLD_AUTOCOMMIT=@@AUTOCOMMIT, @@AUTOCOMMIT=0;
LOCK TABLES `nothing_in_it` WRITE;
/*!40000 ALTER TABLE `nothing_in_it` DISABLE KEYS */;
/*!40000 ALTER TABLE `nothing_in_it` ENABLE KEYS */;
UNLOCK TABLES;
COMMIT;
SET AUTOCOMMIT=@OLD_AUTOCOMMIT;

--
-- Table structure for table `odd ``name```
--

DROP TABLE IF EXISTS `odd ``name```;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!40101 SET character_set_client = utf8mb4 */;
CREATE TABLE `odd ``name``` (
  `a "b"` int(11) NOT NULL,
  `select` varchar(30) CHARACTER SET latin1 COLLATE latin1_swedish_ci DEFAULT NULL,
  `c,d)` varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin DEFAULT NULL,
  PRIMARY KEY (`a "b"`),
  UNIQUE KEY `c,d)` (`c,d)`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_uca1400_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `odd ``name```
--

SET @OLD_AUTOCOMMIT=@@AUTOCOMMIT, @@AUTOCOMMIT=0;
LOCK TABLES `odd ``name``` WRITE;
/*!40000 ALTER TABLE `odd ``name``` DISABLE KEYS */;
INSERT INTO `odd ``name``` VALUES
(-2147483648,'x','qqmark é'),
(0,'',NULL),
(1,'QQMARK é','QQMARK é'),
(2147483647,NULL,'QQMARK e');
/*!40000 ALTER TABLE `odd ``name``` ENABLE KEYS */;
UNLOCK TABLES;
COMMIT;
SET AUTOCOMMIT=@OLD_AUTOCOMMIT;

--
-- Table structure for table `only_mariadb`
--

DROP TABLE IF EXISTS `only_mariadb`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!40101 SET character_set_client = utf8mb4 */;
CREATE TABLE `only_mariadb` (
  `a` inet6 NOT NULL,
  `b` varchar(30) DEFAULT concat('QQMARK','x'),
  `c` int(11) DEFAULT NULL INVISIBLE,
  `d` int(11) DEFAULT (1 + 2),
  PRIMARY KEY (`a`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_uca1400_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `only_mariadb`
--

SET @OLD_AUTOCOMMIT=@@AUTOCOMMIT, @@AUTOCOMMIT=0;
LOCK TABLES `only_mariadb` WRITE;
/*!40000 ALTER TABLE `only_mariadb` DISABLE KEYS */;
INSERT INTO `only_mariadb` (`a`, `b`, `c`, `d`) VALUES ('::ffff:81.2.69.142','QQMARKx',1,NULL),
('2a00::1','QQMARK',88776655,3);
/*!40000 ALTER TABLE `only_mariadb` ENABLE KEYS */;
UNLOCK TABLES;
COMMIT;
SET AUTOCOMMIT=@OLD_AUTOCOMMIT;

--
-- Table structure for table `orders`
--

DROP TABLE IF EXISTS `orders`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!40101 SET character_set_client = utf8mb4 */;
CREATE TABLE `orders` (
  `id` bigint(20) unsigned NOT NULL AUTO_INCREMENT,
  `user_id` int(11) NOT NULL,
  `user_mail` varchar(80) NOT NULL,
  `friend_id` int(11) DEFAULT NULL,
  `parent_id` bigint(20) unsigned DEFAULT NULL,
  `code` varchar(12) NOT NULL,
  `day` date NOT NULL,
  `total` decimal(12,4) NOT NULL,
  `note` text DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `code` (`code`),
  UNIQUE KEY `user_day` (`user_id`,`day`),
  KEY `mails` (`user_mail`),
  KEY `nested` (`parent_id`),
  CONSTRAINT `belongs` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE,
  CONSTRAINT `mails` FOREIGN KEY (`user_mail`) REFERENCES `users` (`email`) ON UPDATE CASCADE,
  CONSTRAINT `nested` FOREIGN KEY (`parent_id`) REFERENCES `orders` (`id`),
  CONSTRAINT `positive` CHECK (`total` > 0 and `code` <> 'QQMARK')
) ENGINE=InnoDB AUTO_INCREMENT=6 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_uca1400_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `orders`
--

SET @OLD_AUTOCOMMIT=@@AUTOCOMMIT, @@AUTOCOMMIT=0;
LOCK TABLES `orders` WRITE;
/*!40000 ALTER TABLE `orders` DISABLE KEYS */;
INSERT INTO `orders` VALUES
(1,1,'jan.qqmark@corp.nl',2,NULL,'QQMARK-1','2024-05-01',10.5000,'ask QQMARK at his house'),
(2,1,'jan.qqmark@corp.nl',2,1,'QQMARK-2','2024-05-02',0.0001,NULL),
(3,1,'jan.qqmark@corp.nl',NULL,2,'QQMARK-3','2024-05-03',99999999.9999,''),
(4,2,'piet.qqmark@corp.nl',1,NULL,'qqmark-4','2024-05-01',1.0000,'the QQMARK person'),
(5,3,'Zoë.QQMARK@corp.nl',3,4,'0','2024-05-01',1.0000,'x');
/*!40000 ALTER TABLE `orders` ENABLE KEYS */;
UNLOCK TABLES;
COMMIT;
SET AUTOCOMMIT=@OLD_AUTOCOMMIT;
/*!50003 SET @saved_cs_client      = @@character_set_client */ ;
/*!50003 SET @saved_cs_results     = @@character_set_results */ ;
/*!50003 SET @saved_col_connection = @@collation_connection */ ;
/*!50003 SET character_set_client  = utf8mb4 */ ;
/*!50003 SET character_set_results = utf8mb4 */ ;
/*!50003 SET collation_connection  = utf8mb4_uca1400_ai_ci */ ;
/*!50003 SET @saved_sql_mode       = @@sql_mode */ ;
/*!50003 SET sql_mode              = 'STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION' */ ;
DELIMITER ;;
/*!50003 CREATE*/ /*!50017 DEFINER=`root`@`localhost`*/ /*!50003 TRIGGER marked BEFORE INSERT ON orders FOR EACH ROW BEGIN SET NEW.note = CONCAT(NEW.note, 'QQMARK'); END 
*/;;
DELIMITER ;
/*!50003 SET sql_mode              = @saved_sql_mode */ ;
/*!50003 SET character_set_client  = @saved_cs_client */ ;
/*!50003 SET character_set_results = @saved_cs_results */ ;
/*!50003 SET collation_connection  = @saved_col_connection */ ;
/*!50003 SET @saved_cs_client      = @@character_set_client */ ;
/*!50003 SET @saved_cs_results     = @@character_set_results */ ;
/*!50003 SET @saved_col_connection = @@collation_connection */ ;
/*!50003 SET character_set_client  = utf8mb4 */ ;
/*!50003 SET character_set_results = utf8mb4 */ ;
/*!50003 SET collation_connection  = utf8mb4_uca1400_ai_ci */ ;
/*!50003 SET @saved_sql_mode       = @@sql_mode */ ;
/*!50003 SET sql_mode              = 'STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION' */ ;
DELIMITER ;;
/*!50003 CREATE*/ /*!50017 DEFINER=`root`@`localhost`*/ /*!50003 TRIGGER plain BEFORE UPDATE ON orders FOR EACH ROW SET NEW.total = NEW.total + 1 
*/;;
DELIMITER ;
/*!50003 SET sql_mode              = @saved_sql_mode */ ;
/*!50003 SET character_set_client  = @saved_cs_client */ ;
/*!50003 SET character_set_results = @saved_cs_results */ ;
/*!50003 SET collation_connection  = @saved_col_connection */ ;

--
-- Table structure for table `parts`
--

DROP TABLE IF EXISTS `parts`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!40101 SET character_set_client = utf8mb4 */;
CREATE TABLE `parts` (
  `id` int(11) DEFAULT NULL,
  `kind` int(11) NOT NULL,
  `note` varchar(30) DEFAULT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_uca1400_ai_ci
 PARTITION BY LIST (`kind`)
(PARTITION `a` VALUES IN (88776655) ENGINE = InnoDB,
 PARTITION `b` VALUES IN (2) ENGINE = InnoDB);
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `parts`
--

SET @OLD_AUTOCOMMIT=@@AUTOCOMMIT, @@AUTOCOMMIT=0;
LOCK TABLES `parts` WRITE;
/*!40000 ALTER TABLE `parts` DISABLE KEYS */;
INSERT INTO `parts` VALUES
(1,88776655,'QQMARK'),
(2,2,'QQMARK');
/*!40000 ALTER TABLE `parts` ENABLE KEYS */;
UNLOCK TABLES;
COMMIT;
SET AUTOCOMMIT=@OLD_AUTOCOMMIT;

--
-- Temporary table structure for view `plain`
--

DROP TABLE IF EXISTS `plain`;
/*!50001 DROP VIEW IF EXISTS `plain`*/;
SET @saved_cs_client     = @@character_set_client;
SET character_set_client = utf8mb4;
/*!50001 CREATE VIEW `plain` AS SELECT
 NULL AS `id`,
 NULL AS `full_name` */;
SET character_set_client = @saved_cs_client;

--
-- Table structure for table `users`
--

DROP TABLE IF EXISTS `users`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!40101 SET character_set_client = utf8mb4 */;
CREATE TABLE `users` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `email` varchar(80) NOT NULL,
  `full_name` varchar(60) DEFAULT NULL COMMENT 'such as QQMARK',
  `first_name` varchar(20) DEFAULT NULL,
  `nick` varchar(20) DEFAULT 'QQMARK',
  `bsn` char(9) DEFAULT NULL,
  `account` varchar(40) DEFAULT NULL,
  `phone` varchar(20) DEFAULT NULL,
  `last_ip` varchar(45) DEFAULT NULL,
  `born` date DEFAULT NULL,
  `seen` datetime(3) DEFAULT NULL,
  `made` timestamp NULL DEFAULT current_timestamp(),
  `slot` time DEFAULT NULL,
  `since` year(4) DEFAULT NULL,
  `epoch` bigint(20) DEFAULT NULL,
  `points` int(10) unsigned DEFAULT NULL,
  `balance` decimal(10,2) DEFAULT 12.50,
  `ratio` double DEFAULT NULL,
  `weight` float DEFAULT NULL,
  `is_vip` tinyint(1) DEFAULT 0,
  `flags` bit(5) DEFAULT b'101',
  `avatar` blob DEFAULT NULL,
  `secret_token` varbinary(32) DEFAULT NULL,
  `token_key` binary(16) DEFAULT NULL,
  `prefs` longtext CHARACTER SET utf8mb4 COLLATE utf8mb4_bin DEFAULT NULL CHECK (json_valid(`prefs`)),
  `meta` longtext DEFAULT NULL,
  `packed` text DEFAULT NULL,
  `status` enum('QQMARK active','it''s off') DEFAULT 'it''s off',
  `tags` set('QQMARK a','b','c') DEFAULT NULL,
  `place` point DEFAULT NULL,
  `odd` text DEFAULT NULL,
  `name_length` int(11) GENERATED ALWAYS AS (char_length(`full_name`)) VIRTUAL,
  `shouted` varchar(60) GENERATED ALWAYS AS (ucase(`full_name`)) STORED,
  PRIMARY KEY (`id`),
  UNIQUE KEY `email` (`email`),
  UNIQUE KEY `bsn` (`bsn`),
  UNIQUE KEY `token_key` (`token_key`),
  KEY `nick` (`nick`) COMMENT 'QQMARK'
) ENGINE=InnoDB AUTO_INCREMENT=4 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_uca1400_ai_ci COMMENT='QQMARK table';
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `users`
--

SET @OLD_AUTOCOMMIT=@@AUTOCOMMIT, @@AUTOCOMMIT=0;
LOCK TABLES `users` WRITE;
/*!40000 ALTER TABLE `users` DISABLE KEYS */;
INSERT INTO `users` VALUES
(1,'jan.qqmark@corp.nl','Jan QQMARK','QQMARK','qqmark1','111222333','NL91ABNA0417164300','+31612345678','81.2.69.142','1977-07-07','2024-02-29 11:12:13.456','2024-02-29 11:12:13','23:59:59',1977,1700000001,4294967295,88776.55,88776655000,3.4e38,1,0x1F,'QQMARK\0\n\r\'\\\"\Z','QQMARK','QQMARK\0\"3DUfw��','{\"mail\": \"jan.qqmark@corp.nl\", \"list\": [1, 2.50, \"QQMARK\"], \"deep\": {\"on\": true, \"none\": null}}','a:1:{s:5:\"email\";s:18:\"jan.qqmark@corp.nl\";}','eyJtYWlsIjoicXFtYXJrQGNvcnAubmwifQ==','QQMARK active','QQMARK a,c',0x0000000001010000008FC2F5285C2F4A408FC2F5285C8F1340,'line one QQMARK\nline two; it\'s \"quoted\" \\ `x` -- no /* comment */ 	 end',10,'JAN QQMARK'),
(2,'piet.qqmark@corp.nl','Piet QQMARK','QQMARK','qqmark2','123456782','DE89370400440532013000','06-12345678','2a00:1450:400e::1','1980-12-31','2024-01-01 00:00:00.000','1970-01-02 00:00:01','-120:10:11',2155,-5,0,-0.05,-0.00000000015,0,0,0x00,'','','\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0','{}','','','it\'s off','',NULL,'',11,'PIET QQMARK'),
(3,'Zoë.QQMARK@corp.nl','Zoë QQMARK 渋谷 🦆',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,15,'ZOË QQMARK 渋谷 🦆');
/*!40000 ALTER TABLE `users` ENABLE KEYS */;
UNLOCK TABLES;
COMMIT;
SET AUTOCOMMIT=@OLD_AUTOCOMMIT;

--
-- Dumping events for database 'shop'
--
/*!50106 SET @save_time_zone= @@TIME_ZONE */ ;
/*!50106 DROP EVENT IF EXISTS `marked` */;
/*!50003 SET @saved_cs_client      = @@character_set_client */ ;
/*!50003 SET @saved_cs_results     = @@character_set_results */ ;
/*!50003 SET @saved_col_connection = @@collation_connection */ ;
/*!50003 SET character_set_client  = utf8mb4 */ ;
/*!50003 SET character_set_results = utf8mb4 */ ;
/*!50003 SET collation_connection  = utf8mb4_uca1400_ai_ci */ ;
/*!50003 SET @saved_sql_mode       = @@sql_mode */ ;
/*!50003 SET sql_mode              = '' */ ;
/*!50003 SET @saved_time_zone      = @@time_zone */ ;
/*!50003 SET time_zone             = 'SYSTEM' */ ;
DELIMITER ;;
/*!50106 CREATE*/ /*!50117 DEFINER=`root`@`localhost`*/ /*!50106 EVENT `marked` ON SCHEDULE EVERY 1 YEAR STARTS '2026-12-27 11:51:12' ON COMPLETION NOT PRESERVE ENABLE DO DELETE FROM orders WHERE note = 'QQMARK' 
*/ ;;
DELIMITER ;
/*!50003 SET time_zone             = @saved_time_zone */ ;
/*!50003 SET sql_mode              = @saved_sql_mode */ ;
/*!50003 SET character_set_client  = @saved_cs_client */ ;
/*!50003 SET character_set_results = @saved_cs_results */ ;
/*!50003 SET collation_connection  = @saved_col_connection */ ;
/*!50106 SET TIME_ZONE= @save_time_zone */ ;

--
-- Dumping routines for database 'shop'
--
/*!50003 SET @saved_sql_mode       = @@sql_mode */ ;
/*!50003 SET sql_mode              = 'STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION' */ ;
/*!50003 DROP FUNCTION IF EXISTS `plain` */;
/*!50003 SET @saved_cs_client      = @@character_set_client */ ;
/*!50003 SET @saved_cs_results     = @@character_set_results */ ;
/*!50003 SET @saved_col_connection = @@collation_connection */ ;
/*!50003 SET character_set_client  = utf8mb4 */ ;
/*!50003 SET character_set_results = utf8mb4 */ ;
/*!50003 SET collation_connection  = utf8mb4_uca1400_ai_ci */ ;
DELIMITER ;;
CREATE DEFINER=`root`@`localhost` FUNCTION `plain`(a INT) RETURNS int(11)
    DETERMINISTIC
RETURN a + 1
;;
DELIMITER ;
/*!50003 SET sql_mode              = @saved_sql_mode */ ;
/*!50003 SET character_set_client  = @saved_cs_client */ ;
/*!50003 SET character_set_results = @saved_cs_results */ ;
/*!50003 SET collation_connection  = @saved_col_connection */ ;
/*!50003 SET @saved_sql_mode       = @@sql_mode */ ;
/*!50003 SET sql_mode              = 'STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION' */ ;
/*!50003 DROP PROCEDURE IF EXISTS `marked` */;
/*!50003 SET @saved_cs_client      = @@character_set_client */ ;
/*!50003 SET @saved_cs_results     = @@character_set_results */ ;
/*!50003 SET @saved_col_connection = @@collation_connection */ ;
/*!50003 SET character_set_client  = utf8mb4 */ ;
/*!50003 SET character_set_results = utf8mb4 */ ;
/*!50003 SET collation_connection  = utf8mb4_uca1400_ai_ci */ ;
DELIMITER ;;
CREATE DEFINER=`root`@`localhost` PROCEDURE `marked`()
    COMMENT 'QQMARK'
BEGIN SELECT 'QQMARK; it''s';  END
;;
DELIMITER ;
/*!50003 SET sql_mode              = @saved_sql_mode */ ;
/*!50003 SET character_set_client  = @saved_cs_client */ ;
/*!50003 SET character_set_results = @saved_cs_results */ ;
/*!50003 SET collation_connection  = @saved_col_connection */ ;
/*!50003 SET @saved_sql_mode       = @@sql_mode */ ;
/*!50003 SET sql_mode              = 'ANSI_QUOTES,NO_BACKSLASH_ESCAPES' */ ;
/*!50003 DROP PROCEDURE IF EXISTS `slashes` */;
/*!50003 SET @saved_cs_client      = @@character_set_client */ ;
/*!50003 SET @saved_cs_results     = @@character_set_results */ ;
/*!50003 SET @saved_col_connection = @@collation_connection */ ;
/*!50003 SET character_set_client  = utf8mb4 */ ;
/*!50003 SET character_set_results = utf8mb4 */ ;
/*!50003 SET collation_connection  = utf8mb4_uca1400_ai_ci */ ;
DELIMITER ;;
CREATE DEFINER="root"@"localhost" PROCEDURE "slashes"()
SELECT 'QQMARK\' AS "a;b"
;;
DELIMITER ;
/*!50003 SET sql_mode              = @saved_sql_mode */ ;
/*!50003 SET character_set_client  = @saved_cs_client */ ;
/*!50003 SET character_set_results = @saved_cs_results */ ;
/*!50003 SET collation_connection  = @saved_col_connection */ ;

--
-- Final view structure for view `marked`
--

/*!50001 DROP VIEW IF EXISTS `marked`*/;
/*!50001 SET @saved_cs_client          = @@character_set_client */;
/*!50001 SET @saved_cs_results         = @@character_set_results */;
/*!50001 SET @saved_col_connection     = @@collation_connection */;
/*!50001 SET character_set_client      = utf8mb4 */;
/*!50001 SET character_set_results     = utf8mb4 */;
/*!50001 SET collation_connection      = utf8mb4_uca1400_ai_ci */;
/*!50001 CREATE ALGORITHM=UNDEFINED */
/*!50013 DEFINER=`root`@`localhost` SQL SECURITY DEFINER */
/*!50001 VIEW `marked` AS select `users`.`id` AS `id`,'QQMARK' AS `mark` from `users` where `users`.`email` <> 'qqmark@corp.nl' */;
/*!50001 SET character_set_client      = @saved_cs_client */;
/*!50001 SET character_set_results     = @saved_cs_results */;
/*!50001 SET collation_connection      = @saved_col_connection */;

--
-- Final view structure for view `plain`
--

/*!50001 DROP VIEW IF EXISTS `plain`*/;
/*!50001 SET @saved_cs_client          = @@character_set_client */;
/*!50001 SET @saved_cs_results         = @@character_set_results */;
/*!50001 SET @saved_col_connection     = @@collation_connection */;
/*!50001 SET character_set_client      = utf8mb4 */;
/*!50001 SET character_set_results     = utf8mb4 */;
/*!50001 SET collation_connection      = utf8mb4_uca1400_ai_ci */;
/*!50001 CREATE ALGORITHM=UNDEFINED */
/*!50013 DEFINER=`root`@`localhost` SQL SECURITY DEFINER */
/*!50001 VIEW `plain` AS select `o`.`id` AS `id`,`u`.`full_name` AS `full_name` from (`orders` `o` join `users` `u` on(`u`.`id` = `o`.`user_id`)) */;
/*!50001 SET character_set_client      = @saved_cs_client */;
/*!50001 SET character_set_results     = @saved_cs_results */;
/*!50001 SET collation_connection      = @saved_col_connection */;
/*!40103 SET TIME_ZONE=@OLD_TIME_ZONE */;

/*!40101 SET SQL_MODE=@OLD_SQL_MODE */;
/*!40014 SET FOREIGN_KEY_CHECKS=@OLD_FOREIGN_KEY_CHECKS */;
/*!40014 SET UNIQUE_CHECKS=@OLD_UNIQUE_CHECKS */;
/*!40101 SET CHARACTER_SET_CLIENT=@OLD_CHARACTER_SET_CLIENT */;
/*!40101 SET CHARACTER_SET_RESULTS=@OLD_CHARACTER_SET_RESULTS */;
/*!40101 SET COLLATION_CONNECTION=@OLD_COLLATION_CONNECTION */;
/*M!100616 SET NOTE_VERBOSITY=@OLD_NOTE_VERBOSITY */;

-- Dump completed on 2026-12-27 11:51:12
