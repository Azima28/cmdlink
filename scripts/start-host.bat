@echo off
title CmdLink Host
set "EXE=%~dp0..\host-rust\target\release\cmdlink.exe"
if not exist "%EXE%" (
    echo Building CmdLink Host (Rust)...
    cargo build --release --manifest-path "%~dp0..\host-rust\Cargo.toml"
)
"%EXE%" %*
pause
