@echo off
set "EXE=%~dp0..\host-rust\target\release\cmdlink.exe"
"%EXE%" --uninstall-autostart
pause
