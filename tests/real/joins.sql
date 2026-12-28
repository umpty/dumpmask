CREATE DATABASE joins;
USE joins;
CREATE TABLE users (town VARCHAR(40), city VARCHAR(40)) DEFAULT CHARSET=utf8mb4;
CREATE TABLE orders (town VARCHAR(30), city VARCHAR(60)) DEFAULT CHARSET=latin1;
CREATE TABLE towns (town VARCHAR(40) CHARACTER SET utf8mb4, city VARCHAR(40) CHARACTER SET utf8mb4, UNIQUE KEY city (city));
INSERT INTO users VALUES ('José', 'Málaga'), ('Jose', 'Malaga'), ('Müller', 'Zürich'), ('MÜLLER', 'ZURICH'), ('René', 'Genève'), ('Zoë', 'Orléans'), ('ŠÁRKA', 'Šumperk');
INSERT INTO orders VALUES ('José', 'málaga'), ('muller', 'Zurich'), ('René', 'GENEVE'), ('ZOË', 'orleans'), ('Šárka', 'ŠUMPERK');
INSERT INTO towns VALUES ('Jose', 'Malaga'), ('Rene', 'Zürich'), ('ZOE', 'Genève'), ('sarka', 'Orléans'), (NULL, 'Sumperk');
