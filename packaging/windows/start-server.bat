@echo off
setlocal enabledelayedexpansion
title TFS Rust
cd /d "%~dp0"

rem The first start: a config.lua of your own.
if not exist config.lua (
	copy config.lua.dist config.lua >nul
	echo config.lua was made. Write your database's password into it ^(mysqlPass^), then start this again.
	echo README.txt explains the steps.
	pause
	exit /b 1
)

rem The server copies its database with mariadb-dump or mysqldump, which their installers leave off the PATH.
for /d %%D in ("%ProgramFiles%\MariaDB *" "%ProgramFiles%\MySQL\MySQL Server *") do (
	if exist "%%~D\bin\" set "PATH=!PATH!;%%~D\bin"
)

rem Older console windows show colour codes as text.
if not defined WT_SESSION set NO_COLOR=1

rem The server ends itself after the daily save (serverSaveShutdown) and is started again here.
:run
tfs-rust.exe
if errorlevel 1 (
	echo.
	echo The server stopped with an error. The lines above say why.
	pause
	exit /b 1
)
echo.
echo The server has saved and stopped. It starts again in 10 seconds. Close this window to leave it off.
rem Ten seconds; timeout would not wait without a keyboard.
ping -n 11 127.0.0.1 >nul
goto run
