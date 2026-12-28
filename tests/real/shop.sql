SET NAMES utf8mb4;
SET SQL_MODE='STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION';
CREATE DATABASE shop DEFAULT CHARACTER SET utf8mb4;
USE shop;
CREATE TABLE users (
  id INT AUTO_INCREMENT PRIMARY KEY,
  email VARCHAR(80) NOT NULL UNIQUE,
  full_name VARCHAR(60) COMMENT 'such as QQMARK',
  first_name VARCHAR(20),
  nick VARCHAR(20) DEFAULT 'QQMARK',
  bsn CHAR(9) UNIQUE,
  account VARCHAR(40),
  phone VARCHAR(20),
  last_ip VARCHAR(45),
  born DATE,
  seen DATETIME(3),
  made TIMESTAMP NULL DEFAULT CURRENT_TIMESTAMP,
  slot TIME,
  since YEAR,
  epoch BIGINT,
  points INT UNSIGNED,
  balance DECIMAL(10,2) DEFAULT '12.50',
  ratio DOUBLE,
  weight FLOAT,
  is_vip TINYINT(1) DEFAULT 0,
  flags BIT(5) DEFAULT b'101',
  avatar BLOB,
  secret_token VARBINARY(32),
  token_key BINARY(16) UNIQUE,
  prefs JSON,
  meta LONGTEXT,
  packed TEXT,
  status ENUM('QQMARK active','it''s off') DEFAULT 'it''s off',
  tags SET('QQMARK a','b','c'),
  place POINT,
  odd TEXT,
  name_length INT AS (CHAR_LENGTH(full_name)) VIRTUAL,
  shouted VARCHAR(60) AS (UPPER(full_name)) STORED,
  KEY nick (nick) COMMENT 'QQMARK'
) COMMENT='QQMARK table' CONNECTION='QQMARK';
INSERT INTO users (email, full_name, first_name, nick, bsn, account, phone, last_ip, born, seen, made, slot, since, epoch, points, balance, ratio, weight, is_vip, flags, avatar, secret_token, token_key, prefs, meta, packed, status, tags, place, odd) VALUES
('jan.qqmark@corp.nl', 'Jan QQMARK', 'QQMARK', 'qqmark1', '111222333', 'NL91ABNA0417164300', '+31612345678', '81.2.69.142', '1977-07-07', '2024-02-29 11:12:13.456', '2024-02-29 11:12:13', '23:59:59', 1977, 1700000001, 4294967295, 88776.55, 8.8776655e10, 3.4e38, 1, b'11111', 'QQMARK\0\n\r\'\\"\Z', 'QQMARK', UNHEX('51514D41524B00112233445566778899'), '{"mail": "jan.qqmark@corp.nl", "list": [1, 2.50, "QQMARK"], "deep": {"on": true, "none": null}}', 'a:1:{s:5:"email";s:18:"jan.qqmark@corp.nl";}', 'eyJtYWlsIjoicXFtYXJrQGNvcnAubmwifQ==', 'QQMARK active', 'QQMARK a,c', ST_GeomFromText('POINT(52.37 4.89)'), 'line one QQMARK\nline two; it''s "quoted" \\ `x` -- no /* comment */ \t end'),
('piet.qqmark@corp.nl', 'Piet QQMARK', 'QQMARK', 'qqmark2', '123456782', 'DE89370400440532013000', '06-12345678', '2a00:1450:400e::1', '1980-12-31', '2024-01-01 00:00:00', '1970-01-02 00:00:01', '-120:10:11', 2155, -5, 0, -0.05, -1.5e-10, 0, 0, b'0', '', '', UNHEX('00000000000000000000000000000001'), '{}', '', '', 'it''s off', '', NULL, ''),
('Zoë.QQMARK@corp.nl', 'Zoë QQMARK 渋谷 🦆', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL);
CREATE TABLE orders (
  id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY,
  user_id INT NOT NULL,
  user_mail VARCHAR(80) NOT NULL,
  friend_id INT,
  parent_id BIGINT UNSIGNED,
  code VARCHAR(12) NOT NULL,
  day DATE NOT NULL,
  total DECIMAL(12,4) NOT NULL,
  note TEXT,
  UNIQUE KEY code (code),
  UNIQUE KEY user_day (user_id, day),
  CONSTRAINT belongs FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE,
  CONSTRAINT mails FOREIGN KEY (user_mail) REFERENCES users (email) ON UPDATE CASCADE,
  CONSTRAINT nested FOREIGN KEY (parent_id) REFERENCES orders (id),
  CONSTRAINT positive CHECK (total > 0 AND code <> 'QQMARK')
);
INSERT INTO orders (user_id, user_mail, friend_id, parent_id, code, day, total, note) VALUES
(1, 'jan.qqmark@corp.nl', 2, NULL, 'QQMARK-1', '2024-05-01', 10.5, 'ask QQMARK at his house'),
(1, 'jan.qqmark@corp.nl', 2, 1, 'QQMARK-2', '2024-05-02', 0.0001, NULL),
(1, 'jan.qqmark@corp.nl', NULL, 2, 'QQMARK-3', '2024-05-03', 99999999.9999, ''),
(2, 'piet.qqmark@corp.nl', 1, NULL, 'qqmark-4', '2024-05-01', 1, 'the QQMARK person'),
(3, 'Zoë.QQMARK@corp.nl', 3, 4, '0', '2024-05-01', 1, 'x');
CREATE TABLE `odd ``name``` (
  `a "b"` INT PRIMARY KEY,
  `select` VARCHAR(30) CHARACTER SET latin1,
  `c,d)` VARCHAR(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin,
  UNIQUE KEY `c,d)` (`c,d)`)
);
INSERT INTO `odd ``name``` VALUES (1, 'QQMARK é', 'QQMARK é'), (-2147483648, 'x', 'qqmark é'), (2147483647, NULL, 'QQMARK e'), (0, '', NULL);
CREATE TABLE nothing_in_it (id INT PRIMARY KEY, mail VARCHAR(40) DEFAULT 'qqmark@corp.nl');
CREATE TABLE parts (id INT, kind INT NOT NULL, note VARCHAR(30))
  PARTITION BY LIST (kind) (PARTITION a VALUES IN (88776655), PARTITION b VALUES IN (2));
INSERT INTO parts VALUES (1, 88776655, 'QQMARK'), (2, 2, 'QQMARK');
CREATE TABLE countries (cc VARCHAR(9), d DATE)
  PARTITION BY LIST COLUMNS (cc) (PARTITION a VALUES IN ('NL', 'BE'), PARTITION b VALUES IN ('DE'));
INSERT INTO countries VALUES ('NL', '2024-01-01'), ('DE', '2024-02-01'), ('BE', '2024-03-01');
CREATE TABLE years (d DATE)
  PARTITION BY RANGE (YEAR(d)) (PARTITION a VALUES LESS THAN (2024), PARTITION b VALUES LESS THAN (2025));
INSERT INTO years VALUES ('2023-12-31'), ('2024-12-31');
CREATE TABLE logins (login VARCHAR(40), small VARCHAR(40) AS (LOWER(login)) STORED, UNIQUE KEY small (small));
INSERT INTO logins VALUES ('Jan', DEFAULT), ('Piet', DEFAULT), ('José', DEFAULT), ('張', DEFAULT);
CREATE VIEW marked AS SELECT id, 'QQMARK' AS mark FROM users WHERE email <> 'qqmark@corp.nl';
CREATE VIEW second AS SELECT id, mark FROM marked;
CREATE VIEW plain AS SELECT o.id, u.full_name FROM orders o JOIN users u ON u.id = o.user_id;
DELIMITER ;;
CREATE TRIGGER marked BEFORE INSERT ON orders FOR EACH ROW BEGIN SET NEW.note = CONCAT(NEW.note, 'QQMARK'); END;;
CREATE TRIGGER plain BEFORE UPDATE ON orders FOR EACH ROW SET NEW.total = NEW.total + 1;;
CREATE PROCEDURE marked() COMMENT 'QQMARK' BEGIN SELECT 'QQMARK; it''s'; /* QQMARK */ END;;
CREATE FUNCTION plain(a INT) RETURNS INT DETERMINISTIC RETURN a + 1;;
SET sql_mode='NO_BACKSLASH_ESCAPES,ANSI_QUOTES';;
CREATE PROCEDURE slashes() SELECT 'QQMARK\' AS "a;b";;
SET sql_mode='';;
CREATE EVENT marked ON SCHEDULE EVERY 1 YEAR DO DELETE FROM orders WHERE note = 'QQMARK';;
DELIMITER ;
