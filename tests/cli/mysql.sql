-- MySQL dump 10.13  Distrib 8.4.13, for Linux (aarch64)
--
-- Host: localhost    Database: shop
-- ------------------------------------------------------
-- Server version	8.4.13

/*!40101 SET @OLD_CHARACTER_SET_CLIENT=@@CHARACTER_SET_CLIENT */;
/*!40101 SET @OLD_CHARACTER_SET_RESULTS=@@CHARACTER_SET_RESULTS */;
/*!40101 SET @OLD_COLLATION_CONNECTION=@@COLLATION_CONNECTION */;
/*!50503 SET NAMES utf8mb4 */;
/*!40103 SET @OLD_TIME_ZONE=@@TIME_ZONE */;
/*!40103 SET TIME_ZONE='+00:00' */;
/*!40014 SET @OLD_UNIQUE_CHECKS=@@UNIQUE_CHECKS, UNIQUE_CHECKS=0 */;
/*!40014 SET @OLD_FOREIGN_KEY_CHECKS=@@FOREIGN_KEY_CHECKS, FOREIGN_KEY_CHECKS=0 */;
/*!40101 SET @OLD_SQL_MODE=@@SQL_MODE, SQL_MODE='NO_AUTO_VALUE_ON_ZERO' */;
/*!40111 SET @OLD_SQL_NOTES=@@SQL_NOTES, SQL_NOTES=0 */;

--
-- Temporary view structure for view `marked`
--

DROP TABLE IF EXISTS `marked`;
/*!50001 DROP VIEW IF EXISTS `marked`*/;
SET @saved_cs_client     = @@character_set_client;
/*!50503 SET character_set_client = utf8mb4 */;
/*!50001 CREATE VIEW `marked` AS SELECT 
 1 AS `id`,
 1 AS `mark`*/;
SET character_set_client = @saved_cs_client;

--
-- Table structure for table `nothing_in_it`
--

DROP TABLE IF EXISTS `nothing_in_it`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `nothing_in_it` (
  `id` int NOT NULL,
  `mail` varchar(40) DEFAULT 'qqmark@corp.nl',
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `nothing_in_it`
--

LOCK TABLES `nothing_in_it` WRITE;
/*!40000 ALTER TABLE `nothing_in_it` DISABLE KEYS */;
/*!40000 ALTER TABLE `nothing_in_it` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Table structure for table `odd ``name```
--

DROP TABLE IF EXISTS `odd ``name```;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `odd ``name``` (
  `a "b"` int NOT NULL,
  `select` varchar(30) CHARACTER SET latin1 COLLATE latin1_swedish_ci DEFAULT NULL,
  `c,d)` varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin DEFAULT NULL,
  PRIMARY KEY (`a "b"`),
  UNIQUE KEY `c,d)` (`c,d)`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `odd ``name```
--

LOCK TABLES `odd ``name``` WRITE;
/*!40000 ALTER TABLE `odd ``name``` DISABLE KEYS */;
INSERT INTO `odd ``name``` VALUES (-2147483648,'x','qqmark √©'),(0,'',NULL),(1,'QQMARK √©','QQMARK √©'),(2147483647,NULL,'QQMARK e');
/*!40000 ALTER TABLE `odd ``name``` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Table structure for table `only_mysql`
--

DROP TABLE IF EXISTS `only_mysql`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `only_mysql` (
  `a` int NOT NULL,
  `b` varchar(30) DEFAULT (concat(_utf8mb4'QQMARK',_utf8mb4'x')),
  `c` int DEFAULT NULL /*!80023 INVISIBLE */,
  `d` geometry NOT NULL /*!80003 SRID 4326 */,
  PRIMARY KEY (`a`),
  KEY `e` ((lower(`b`)))
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `only_mysql`
--

LOCK TABLES `only_mysql` WRITE;
/*!40000 ALTER TABLE `only_mysql` DISABLE KEYS */;
INSERT INTO `only_mysql` (`a`, `b`, `c`, `d`) VALUES (1,'QQMARK',88776655,_binary '\Ê\0\0\0\0\0è\¬\ı(\\è@è\¬\ı(\\/J@');
/*!40000 ALTER TABLE `only_mysql` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Table structure for table `orders`
--

DROP TABLE IF EXISTS `orders`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `orders` (
  `id` bigint unsigned NOT NULL AUTO_INCREMENT,
  `user_id` int NOT NULL,
  `user_mail` varchar(80) NOT NULL,
  `friend_id` int DEFAULT NULL,
  `parent_id` bigint unsigned DEFAULT NULL,
  `code` varchar(12) NOT NULL,
  `day` date NOT NULL,
  `total` decimal(12,4) NOT NULL,
  `note` text,
  PRIMARY KEY (`id`),
  UNIQUE KEY `code` (`code`),
  UNIQUE KEY `user_day` (`user_id`,`day`),
  KEY `mails` (`user_mail`),
  KEY `nested` (`parent_id`),
  CONSTRAINT `belongs` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE,
  CONSTRAINT `mails` FOREIGN KEY (`user_mail`) REFERENCES `users` (`email`) ON UPDATE CASCADE,
  CONSTRAINT `nested` FOREIGN KEY (`parent_id`) REFERENCES `orders` (`id`),
  CONSTRAINT `positive` CHECK (((`total` > 0) and (`code` <> _utf8mb4'QQMARK')))
) ENGINE=InnoDB AUTO_INCREMENT=6 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `orders`
--

LOCK TABLES `orders` WRITE;
/*!40000 ALTER TABLE `orders` DISABLE KEYS */;
INSERT INTO `orders` VALUES (1,1,'jan.qqmark@corp.nl',2,NULL,'QQMARK-1','2024-05-01',10.5000,'ask QQMARK at his house'),(2,1,'jan.qqmark@corp.nl',2,1,'QQMARK-2','2024-05-02',0.0001,NULL),(3,1,'jan.qqmark@corp.nl',NULL,2,'QQMARK-3','2024-05-03',99999999.9999,''),(4,2,'piet.qqmark@corp.nl',1,NULL,'qqmark-4','2024-05-01',1.0000,'the QQMARK person'),(5,3,'Zo√´.QQMARK@corp.nl',3,4,'0','2024-05-01',1.0000,'x');
/*!40000 ALTER TABLE `orders` ENABLE KEYS */;
UNLOCK TABLES;
/*!50003 SET @saved_cs_client      = @@character_set_client */ ;
/*!50003 SET @saved_cs_results     = @@character_set_results */ ;
/*!50003 SET @saved_col_connection = @@collation_connection */ ;
/*!50003 SET character_set_client  = utf8mb4 */ ;
/*!50003 SET character_set_results = utf8mb4 */ ;
/*!50003 SET collation_connection  = utf8mb4_0900_ai_ci */ ;
/*!50003 SET @saved_sql_mode       = @@sql_mode */ ;
/*!50003 SET sql_mode              = 'STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION' */ ;
DELIMITER ;;
/*!50003 CREATE*/ /*!50017 DEFINER=`root`@`localhost`*/ /*!50003 TRIGGER `marked` BEFORE INSERT ON `orders` FOR EACH ROW BEGIN SET NEW.note = CONCAT(NEW.note, 'QQMARK'); END */;;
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
/*!50003 SET collation_connection  = utf8mb4_0900_ai_ci */ ;
/*!50003 SET @saved_sql_mode       = @@sql_mode */ ;
/*!50003 SET sql_mode              = 'STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION' */ ;
DELIMITER ;;
/*!50003 CREATE*/ /*!50017 DEFINER=`root`@`localhost`*/ /*!50003 TRIGGER `plain` BEFORE UPDATE ON `orders` FOR EACH ROW SET NEW.total = NEW.total + 1 */;;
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
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `parts` (
  `id` int DEFAULT NULL,
  `kind` int NOT NULL,
  `note` varchar(30) DEFAULT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci
/*!50100 PARTITION BY LIST (`kind`)
(PARTITION a VALUES IN (88776655) ENGINE = InnoDB,
 PARTITION b VALUES IN (2) ENGINE = InnoDB) */;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `parts`
--

LOCK TABLES `parts` WRITE;
/*!40000 ALTER TABLE `parts` DISABLE KEYS */;
INSERT INTO `parts` VALUES (1,88776655,'QQMARK'),(2,2,'QQMARK');
/*!40000 ALTER TABLE `parts` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Temporary view structure for view `plain`
--

DROP TABLE IF EXISTS `plain`;
/*!50001 DROP VIEW IF EXISTS `plain`*/;
SET @saved_cs_client     = @@character_set_client;
/*!50503 SET character_set_client = utf8mb4 */;
/*!50001 CREATE VIEW `plain` AS SELECT 
 1 AS `id`,
 1 AS `full_name`*/;
SET character_set_client = @saved_cs_client;

--
-- Table structure for table `users`
--

DROP TABLE IF EXISTS `users`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `users` (
  `id` int NOT NULL AUTO_INCREMENT,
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
  `made` timestamp NULL DEFAULT CURRENT_TIMESTAMP,
  `slot` time DEFAULT NULL,
  `since` year DEFAULT NULL,
  `epoch` bigint DEFAULT NULL,
  `points` int unsigned DEFAULT NULL,
  `balance` decimal(10,2) DEFAULT '12.50',
  `ratio` double DEFAULT NULL,
  `weight` float DEFAULT NULL,
  `is_vip` tinyint(1) DEFAULT '0',
  `flags` bit(5) DEFAULT b'101',
  `avatar` blob,
  `secret_token` varbinary(32) DEFAULT NULL,
  `token_key` binary(16) DEFAULT NULL,
  `prefs` json DEFAULT NULL,
  `meta` longtext,
  `packed` text,
  `status` enum('QQMARK active','it''s off') DEFAULT 'it''s off',
  `tags` set('QQMARK a','b','c') DEFAULT NULL,
  `place` point DEFAULT NULL,
  `odd` text,
  `name_length` int GENERATED ALWAYS AS (char_length(`full_name`)) VIRTUAL,
  `shouted` varchar(60) GENERATED ALWAYS AS (upper(`full_name`)) STORED,
  PRIMARY KEY (`id`),
  UNIQUE KEY `email` (`email`),
  UNIQUE KEY `bsn` (`bsn`),
  UNIQUE KEY `token_key` (`token_key`),
  KEY `nick` (`nick`) COMMENT 'QQMARK'
) ENGINE=InnoDB AUTO_INCREMENT=4 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci COMMENT='QQMARK table';
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `users`
--

LOCK TABLES `users` WRITE;
/*!40000 ALTER TABLE `users` DISABLE KEYS */;
INSERT INTO `users` (`id`, `email`, `full_name`, `first_name`, `nick`, `bsn`, `account`, `phone`, `last_ip`, `born`, `seen`, `made`, `slot`, `since`, `epoch`, `points`, `balance`, `ratio`, `weight`, `is_vip`, `flags`, `avatar`, `secret_token`, `token_key`, `prefs`, `meta`, `packed`, `status`, `tags`, `place`, `odd`) VALUES (1,'jan.qqmark@corp.nl','Jan QQMARK','QQMARK','qqmark1','111222333','NL91ABNA0417164300','+31612345678','81.2.69.142','1977-07-07','2024-02-29 11:12:13.456','2024-02-29 11:12:13','23:59:59',1977,1700000001,4294967295,88776.55,88776655000,3.4e38,1,_binary '',_binary 'QQMARK\0\n\r\'\\\"\Z',_binary 'QQMARK',_binary 'QQMARK\0\"3DUfwàô','{\"deep\": {\"on\": true, \"none\": null}, \"list\": [1, 2.5, \"QQMARK\"], \"mail\": \"jan.qqmark@corp.nl\"}','a:1:{s:5:\"email\";s:18:\"jan.qqmark@corp.nl\";}','eyJtYWlsIjoicXFtYXJrQGNvcnAubmwifQ==','QQMARK active','QQMARK a,c',_binary '\0\0\0\0\0\0\0è\¬\ı(\\/J@è\¬\ı(\\è@','line one QQMARK\nline two; it\'s \"quoted\" \\ `x` -- no /* comment */ 	 end'),(2,'piet.qqmark@corp.nl','Piet QQMARK','QQMARK','qqmark2','123456782','DE89370400440532013000','06-12345678','2a00:1450:400e::1','1980-12-31','2024-01-01 00:00:00.000','1970-01-02 00:00:01','-120:10:11',2155,-5,0,-0.05,-0.00000000015,0,0,_binary '\0','','',_binary '\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0','{}','','','it\'s off','',NULL,''),(3,'Zo√´.QQMARK@corp.nl','Zo√´ QQMARK Ê∏ãË∞∑ ü¶Ü',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL);
/*!40000 ALTER TABLE `users` ENABLE KEYS */;
UNLOCK TABLES;
/*!80002 ANALYZE TABLE `users` UPDATE HISTOGRAM ON `nick` WITH 4 BUCKETS */;

--
-- Dumping events for database 'shop'
--
/*!50106 SET @save_time_zone= @@TIME_ZONE */ ;
/*!50106 DROP EVENT IF EXISTS `marked` */;
DELIMITER ;;
/*!50003 SET @saved_cs_client      = @@character_set_client */ ;;
/*!50003 SET @saved_cs_results     = @@character_set_results */ ;;
/*!50003 SET @saved_col_connection = @@collation_connection */ ;;
/*!50003 SET character_set_client  = utf8mb4 */ ;;
/*!50003 SET character_set_results = utf8mb4 */ ;;
/*!50003 SET collation_connection  = utf8mb4_0900_ai_ci */ ;;
/*!50003 SET @saved_sql_mode       = @@sql_mode */ ;;
/*!50003 SET sql_mode              = '' */ ;;
/*!50003 SET @saved_time_zone      = @@time_zone */ ;;
/*!50003 SET time_zone             = 'SYSTEM' */ ;;
/*!50106 CREATE*/ /*!50117 DEFINER=`root`@`localhost`*/ /*!50106 EVENT `marked` ON SCHEDULE EVERY 1 YEAR STARTS '2026-12-27 11:48:40' ON COMPLETION NOT PRESERVE ENABLE DO DELETE FROM orders WHERE note = 'QQMARK' */ ;;
/*!50003 SET time_zone             = @saved_time_zone */ ;;
/*!50003 SET sql_mode              = @saved_sql_mode */ ;;
/*!50003 SET character_set_client  = @saved_cs_client */ ;;
/*!50003 SET character_set_results = @saved_cs_results */ ;;
/*!50003 SET collation_connection  = @saved_col_connection */ ;;
DELIMITER ;
/*!50106 SET TIME_ZONE= @save_time_zone */ ;

--
-- Dumping routines for database 'shop'
--
/*!50003 DROP FUNCTION IF EXISTS `plain` */;
/*!50003 SET @saved_cs_client      = @@character_set_client */ ;
/*!50003 SET @saved_cs_results     = @@character_set_results */ ;
/*!50003 SET @saved_col_connection = @@collation_connection */ ;
/*!50003 SET character_set_client  = utf8mb4 */ ;
/*!50003 SET character_set_results = utf8mb4 */ ;
/*!50003 SET collation_connection  = utf8mb4_0900_ai_ci */ ;
/*!50003 SET @saved_sql_mode       = @@sql_mode */ ;
/*!50003 SET sql_mode              = 'STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION' */ ;
DELIMITER ;;
CREATE DEFINER=`root`@`localhost` FUNCTION `plain`(a INT) RETURNS int
    DETERMINISTIC
RETURN a + 1 ;;
DELIMITER ;
/*!50003 SET sql_mode              = @saved_sql_mode */ ;
/*!50003 SET character_set_client  = @saved_cs_client */ ;
/*!50003 SET character_set_results = @saved_cs_results */ ;
/*!50003 SET collation_connection  = @saved_col_connection */ ;
/*!50003 DROP PROCEDURE IF EXISTS `marked` */;
/*!50003 SET @saved_cs_client      = @@character_set_client */ ;
/*!50003 SET @saved_cs_results     = @@character_set_results */ ;
/*!50003 SET @saved_col_connection = @@collation_connection */ ;
/*!50003 SET character_set_client  = utf8mb4 */ ;
/*!50003 SET character_set_results = utf8mb4 */ ;
/*!50003 SET collation_connection  = utf8mb4_0900_ai_ci */ ;
/*!50003 SET @saved_sql_mode       = @@sql_mode */ ;
/*!50003 SET sql_mode              = 'STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION' */ ;
DELIMITER ;;
CREATE DEFINER=`root`@`localhost` PROCEDURE `marked`()
    COMMENT 'QQMARK'
BEGIN SELECT 'QQMARK; it''s'; /* QQMARK */ END ;;
DELIMITER ;
/*!50003 SET sql_mode              = @saved_sql_mode */ ;
/*!50003 SET character_set_client  = @saved_cs_client */ ;
/*!50003 SET character_set_results = @saved_cs_results */ ;
/*!50003 SET collation_connection  = @saved_col_connection */ ;
/*!50003 DROP PROCEDURE IF EXISTS `slashes` */;
/*!50003 SET @saved_cs_client      = @@character_set_client */ ;
/*!50003 SET @saved_cs_results     = @@character_set_results */ ;
/*!50003 SET @saved_col_connection = @@collation_connection */ ;
/*!50003 SET character_set_client  = utf8mb4 */ ;
/*!50003 SET character_set_results = utf8mb4 */ ;
/*!50003 SET collation_connection  = utf8mb4_0900_ai_ci */ ;
/*!50003 SET @saved_sql_mode       = @@sql_mode */ ;
/*!50003 SET sql_mode              = 'ANSI_QUOTES,NO_BACKSLASH_ESCAPES' */ ;
DELIMITER ;;
CREATE DEFINER="root"@"localhost" PROCEDURE "slashes"()
SELECT 'QQMARK\' AS "a;b" ;;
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
/*!50001 SET collation_connection      = utf8mb4_0900_ai_ci */;
/*!50001 CREATE ALGORITHM=UNDEFINED */
/*!50013 DEFINER=`root`@`localhost` SQL SECURITY DEFINER */
/*!50001 VIEW `marked` AS select `users`.`id` AS `id`,'QQMARK' AS `mark` from `users` where (`users`.`email` <> 'qqmark@corp.nl') */;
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
/*!50001 SET collation_connection      = utf8mb4_0900_ai_ci */;
/*!50001 CREATE ALGORITHM=UNDEFINED */
/*!50013 DEFINER=`root`@`localhost` SQL SECURITY DEFINER */
/*!50001 VIEW `plain` AS select `o`.`id` AS `id`,`u`.`full_name` AS `full_name` from (`orders` `o` join `users` `u` on((`u`.`id` = `o`.`user_id`))) */;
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
/*!40111 SET SQL_NOTES=@OLD_SQL_NOTES */;

-- Dump completed on 2026-12-27 11:48:40
