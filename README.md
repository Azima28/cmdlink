# CmdLink

Remote Windows Desktop, Terminal (ConPTY + attached consoles), and File Bridge for Android over LAN, Tailscale, and Iroh QUIC P2P with QR pairing.

## Download

Latest release (**v2.2.4**):

| Platform | Package | Description | Download |
| :--- | :--- | :--- | :--- |
| Windows (x64) | `CmdLink-Setup-2.2.4.exe` | Recommended Inno Setup installer (Program Files, Start Menu, Multi-User/RDP Session boot service, Firewall rules, optional SudoVDA) | [Download Installer (.exe)](https://github.com/Azima28/cmdlink/releases/latest/download/CmdLink-Setup-2.2.4.exe) |
| Windows (x64) | `CmdLink-Portable-2.2.4-win-x64.exe` | Single-file static portable executable (zero runtime DLL dependencies) | [Download Portable (.exe)](https://github.com/Azima28/cmdlink/releases/latest/download/CmdLink-Portable-2.2.4-win-x64.exe) |
| Android (arm64-v8a) | `CmdLink-2.2.4-arm64-v8a.apk` | Native Jetpack Compose client with Rust Iroh P2P JNI bridge | [Download APK (.apk)](https://github.com/Azima28/cmdlink/releases/latest/download/CmdLink-2.2.4-arm64-v8a.apk) |
| Checksums | `SHA256SUMS.txt` | SHA-256 verification hashes for all release binaries | [Verify Checksums](https://github.com/Azima28/cmdlink/releases/latest/download/SHA256SUMS.txt) |

Browse all versions on the [Releases](https://github.com/Azima28/cmdlink/releases) page.

---

## Features

- **Remote Desktop**: Hardware-accelerated H.264 Media Foundation streaming (AMD/NVIDIA/Intel + low-latency software fallback) over DXGI Desktop Duplication (plus GDI fallback for RDP displays), adaptive bitrate/FPS, mouse & trackpad modes, clipboard sync, PC audio streaming, privacy curtain, and Lock Screen / UAC Session broker support.
- **Multi-User & RDP Session Targeting**: Automatically targets the installing user's active session (including concurrent RDP sessions while another user uses the physical monitor), supports independent per-session user launches with automatic port fallback, and lets Android users inspect and switch between logged-in Windows sessions in one tap.
- **Phone Auto-Size Virtual Display**: Optional SudoVDA integration creates an ephemeral Windows monitor matching your phone's portrait or landscape aspect ratio (`864x1920` / `1920x864` at 60 Hz) without altering the laptop's physical display.
- **Terminal & Console Bridge**: Spawn background ConPTY shells (`cmd`, `powershell`, `pwsh`, `gitbash`, `wsl`) or attach to existing open Windows consoles, with infinite scroll-up history, DECCKM/CSI key translation, and an RD Client-style mobile keyboard bar.
- **2-Way File Explorer**: Browse drives and user folders, preview files, upload/download with streaming resume/range support, and launch terminals directly in any folder.
- **Encrypted P2P & Zero-Config Pairing**: Works on local Wi-Fi (UDP discovery), Tailscale, or anywhere over Iroh QUIC P2P with QR code / deep-link pairing and per-peer trust controls.

---

## Quick Start

1. **Windows PC**: Download and run [`CmdLink-Setup-2.2.4.exe`](https://github.com/Azima28/cmdlink/releases/latest/download/CmdLink-Setup-2.2.4.exe) (or run `CmdLink-Portable-2.2.4-win-x64.exe` directly). CmdLink opens the Control Center with a pairing QR code and 6-digit PIN.
2. **Android Phone**: Install [`CmdLink-2.2.4-arm64-v8a.apk`](https://github.com/Azima28/cmdlink/releases/latest/download/CmdLink-2.2.4-arm64-v8a.apk), scan the QR code (or select the host on Wi-Fi), and connect.

### Verify Downloaded Binaries (PowerShell)

```powershell
Get-FileHash .\CmdLink-Setup-2.2.4.exe -Algorithm SHA256
```

Compare the output hash against [`SHA256SUMS.txt`](https://github.com/Azima28/cmdlink/releases/latest/download/SHA256SUMS.txt).

---

## Architecture

- `host-rust/`: Native Windows host written in Rust (static CRT binary, Win32 pairing/tray UI, Session 0 -> Session 1 broker, DXGI capture, H.264 MFT encoder, SudoVDA virtual display controller, ConPTY/console attach, HTTP/WebSocket + Iroh QUIC bridge).
- `android-p2p-rust/`: Rust JNI native library (`libcmdlink_p2p.so`) embedding Iroh 1.5.0 QUIC transport for Android.
- `android-kotlin/`: Jetpack Compose Android application (`minSdk 26`, `targetSdk 35`) with MediaCodec video decoder, custom ANSI terminal grid, file manager, and QR pairing.
- `scripts/installer/`: Inno Setup 6 installer script (`cmdlink.iss`), multi-resolution icon (`cmdlink.ico`), and automated release packager (`build-installer.ps1`).

---

## Build from Source

### Prerequisites

- Rust toolchain (`stable-x86_64-pc-windows-msvc`) + Windows 10/11 SDK (`rc.exe`)
- [Inno Setup 6](https://jrsoftware.org/isinfo.php) (for building `CmdLink-Setup-*.exe`)
- JDK 17 & Android SDK (`compileSdk 35`, NDK/cargo-ndk only if rebuilding `android-p2p-rust`)

### 1. Build Windows Host & Installer

```powershell
cd host-rust
cargo test
cargo build --release
cd ..\scripts\installer
.\build-installer.ps1
```

Outputs appear in `dist/`:
- `dist\CmdLink-Setup-<version>.exe`
- `dist\CmdLink-Portable-<version>-win-x64.exe`
- `dist\SHA256SUMS.txt`

### 2. Build Android APK

```powershell
cd android-kotlin
.\gradlew.bat assembleRelease
```

APK output: `android-kotlin\app\build\outputs\apk\release\app-arm64-v8a-release.apk`.

---

## License

Released under the [MIT License](LICENSE).
