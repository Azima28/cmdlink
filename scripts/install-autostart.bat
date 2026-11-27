@echo off
set "EXE=%~dp0..\host-rust\target\release\cmdlink.exe"
"%EXE%" --install-autostart
start "" "%EXE%" --tray
echo CmdLink Host is now running in System Tray and set to start with Windows.
pause
