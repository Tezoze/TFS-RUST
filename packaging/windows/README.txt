TFS Rust for Windows
====================

A Tibia game server for the clients 7.72 (and 7.4 rules on it), 8.00, 8.60 and 10.98.
https://github.com/Tezoze/TFS-RUST

You need 64-bit Windows 10 or 11 (or Server 2016 and later), about 2 GB of free memory, and MariaDB 10.6 or later
(https://mariadb.org/download) or MySQL 8.


First start
-----------

1. Install MariaDB. Its installer asks for a password for the user "root".

2. Make a database and a user for the server. Open "Command Prompt (MariaDB)" from the Start menu, run

     mariadb -u root -p

   and enter these lines, with a password of your own in place of YOUR-PASSWORD:

     CREATE DATABASE forgottenserver CHARACTER SET utf8mb4;
     CREATE USER 'forgottenserver'@'localhost' IDENTIFIED BY 'YOUR-PASSWORD';
     GRANT ALL PRIVILEGES ON forgottenserver.* TO 'forgottenserver'@'localhost';

3. Double-click start-server.bat. The first time it only makes config.lua. Open that file in an editor and write the
   password into mysqlPass. Set clientVersion to the client you play with: 772, 800, 860 or 1098.

4. Double-click start-server.bat again. The server makes its tables itself. It is ready when it says
   "Forgotten is now online!". Windows may ask whether it may use the network.

5. For a first login, load the test account while the server runs. In the folder of this file:

     mariadb -u root -p forgottenserver < test-account.sql

   It is account 1 with password 1, and its characters are God, Master Sorcerer, Elder Druid, Royal Paladin and Elite
   Knight. Connect a client to 127.0.0.1, port 7171. Delete that account before others can reach your server.


Stopping
--------

Press Ctrl+C and wait until the server has ended: it saves everybody first. Windows then asks whether to terminate the
batch job; answer Y, or the server starts again. Closing the window saves too, but Windows
gives a program only about 5 seconds for it, which can be too little on a busy server.

Every day at 04:30 the server saves and ends, like the original; start-server.bat starts it again. The serverSave keys
in config.lua change that.


Other players
-------------

Set ip in config.lua to the address that players reach you at, and open the ports 7171 and 7172 (TCP) in the firewall
and the router. Keep the database's port 3306 closed.


Updating
--------

Stop the server. Unpack the new version into a new folder, and copy config.lua and the folder backups into it, and the
files of data that you changed. The database stays as it is; the new server updates it at its first start, after making
a copy of it in backups.


Commands
--------

In a command prompt in this folder:

  tfs-rust.exe --check-data       reads the config and all of data and says what is wrong, without a start
  tfs-rust.exe --backup           copies the database now (needs mariadb-dump on the PATH)
  tfs-rust.exe --restore <file>   puts a copy into an empty database

Accounts, characters, gamemasters, backups and more:
https://github.com/Tezoze/TFS-RUST/blob/main/docs/SETUP.md


Licence
-------

GPL-2.0 (LICENSE, AUTHORS). The source of this version is the tag in VERSION.txt, at the address above. The libraries in
the program and their licences are in THIRD-PARTY.txt. Tibia is a trademark of CipSoft GmbH; this project is not
affiliated with or endorsed by CipSoft.
