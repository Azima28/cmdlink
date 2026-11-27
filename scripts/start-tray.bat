@echo off
set "EXE=%~dp0..\host-rust\target\release\cmdlink.exe"
start "" "%EXE%" --tray
