# Archer T3U Manager for macOS (Apple Silicon)

A lightweight, native macOS desktop & menu bar app (Rust + Swift AppKit/WebKit) that makes **TP-Link Archer T3U / T3U Plus (AC1300, Realtek RTL8812BU — USB `2357:0138`)** Wi-Fi USB adapters usable on **Apple Silicon Macs (M1–M4)** without disabling SIP or installing unsigned kexts.

## Why?

TP-Link and Realtek do not provide native macOS ARM64 / DriverKit drivers for the **RTL8812BU** chipset (official macOS support stopped at Catalina on Intel `x86_64`).

**Archer T3U Manager** solves this cleanly by pairing a tiny headless **Debian 13 ARM64 QEMU VM** (accelerated with Apple Hypervisor.framework, ~200 MB RAM) with USB passthrough and a high-speed **`microsocks` SOCKS5 TCP bridge** (`127.0.0.1:1080`) tuned with **Google BBR + FQ**.

```mermaid
flowchart LR
  Mac["macOS App<br/>(AppKit + WKWebView + Menu Bar)"] <--> Rust["Rust Backend<br/>(Axum :7338)"]
  Rust -->|SSH / QEMU Monitor| VM["Headless Debian 13 ARM64 VM<br/>(QEMU + Apple HVF, 768 MB)"]
  USB["TP-Link Archer T3U Plus<br/>(Realtek RTL8812BU 2357:0138)"] -->|USB Hot-Plug via libusb| VM
  VM -->|rtw88_8822bu + BBR + microsocks| Proxy["SOCKS5 Proxy<br/>127.0.0.1:1080"]
  Proxy --> Apps["macOS Browsers / Apps / CLI"]
```

## Features

- **Native macOS Desktop App & Menu Bar Popover**
  - Unified macOS titlebar with native traffic lights and custom SF-Symbols-style **Wi-Fi + USB** menu bar icon.
  - Translucent Control-Center-style popover to toggle the VM, inspect live signal/ping, switch networks, copy the SOCKS5 address, or open the full dashboard.
- **Full VM & USB Lifecycle Control**
  - One-click **Start / Stop VM** and **Attach USB** hot-plug (avoids EDK2 UEFI `UsbBusDxe` boot crashes).
- **Wi-Fi Manager & QR Code Sharing**
  - Unified 2.4 GHz & 5 GHz network scanner with band filter pills, password visibility toggle, and automatic **SVG Wi-Fi QR Code** (`WIFI:T:WPA;...`) generated in Rust.
- **Live Telemetry & Speedtest**
  - Real-time **Signal (dBm)** and **ICMP Ping (ms)** line charts with pause/resume.
  - Built-in **Download / Upload / Ping** speedtest over the `microsocks` SOCKS5 bridge, with a persistent **History** table and interactive minimalist trend chart (clickable legend toggles + auto-scaling Y-axis).
  - Real hardware radio telemetry: **TX Power**, **Channel/Bandwidth**, **2×2 MIMO per-chain RSSI**, **SNR/EVM** (when `rtw88` debugfs is enabled), and **TX retries/failures**.
- **Bilingual UI:** instant `PT` / `EN` language toggle.

## Requirements

- **macOS 13+** on **Apple Silicon (`arm64`)**
- **TP-Link Archer T3U / T3U Plus** (`2357:0138`, Realtek RTL8812BU)
- [Homebrew](https://brew.sh) + **QEMU**:
  ```bash
  brew install qemu
  ```
- **Rust toolchain** (`cargo`, `rustc` 1.85+) and **Xcode Command Line Tools** (`swiftc`)

## Quick Start

### 1. Provision the lightweight Debian ARM64 VM

```bash
chmod +x scripts/setup-vm.sh scripts/build-app.sh
REGDOM=US ./scripts/setup-vm.sh   # Set your ISO country code (e.g. US, BR, GB, DE)
```

This downloads the official Debian 13 ARM64 generic cloud image, generates a dedicated SSH key (`~/.ssh/wifi_t3u_ed25519`), and creates a `cloud-init` seed ISO that automatically configures:
- `firmware-realtek` + `wireless-regdb` + `network-manager` + `microsocks`
- `options rtw88_usb switch_usb_mode=0` & `options rtw88_core disable_lps_deep=y`
- Wi-Fi power-save OFF & USB autosuspend OFF udev rules (prevents `-71` EPROTO drops)
- Google **BBR + FQ** TCP congestion control and 16 MB TCP buffers

### 2. Build & Install the macOS App

```bash
./scripts/build-app.sh
open "/Applications/Archer T3U Manager.app"
```

### 3. Connect & Route Traffic through the USB Adapter

1. Plug in the **Archer T3U Plus** (approve the macOS USB accessory prompt if shown).
2. Click **Start VM** in the app (wait ~1 minute on the very first boot while `cloud-init` installs packages).
3. Go to **Wi-Fi Networks**, click **Scan**, and connect to your network.
4. Point any browser, app, or CLI tool to the local **SOCKS5 proxy** at **`127.0.0.1:1080`**:
   ```bash
   curl --socks5-hostname 127.0.0.1:1080 https://ifconfig.me
   ```
   Or route all TCP/DNS traffic transparently using [`sshuttle`](https://github.com/sshuttle/sshuttle):
   ```bash
   sshuttle -e "ssh -i ~/.ssh/wifi_t3u_ed25519 -p 2222" -r wifi@127.0.0.1 0/0
   ```

## Project Structure

```text
archer-t3u-manager/
├── Cargo.toml           # Rust dependencies (axum, tokio, serde, qrcode)
├── src/
│   ├── main.rs          # Axum HTTP API, QEMU/SSH control, speedtest & QR generator
│   ├── mac_shell.swift  # Native macOS AppKit window, unified titlebar & Menu Bar popover
│   ├── ui.html          # Embedded desktop dashboard UI
│   └── popover.html     # Embedded translucent Control-Center-style Menu Bar popover
├── assets/
│   └── AppIcon.icns     # macOS application icon
└── scripts/
    ├── setup-vm.sh      # Automated Debian 13 ARM64 QEMU VM provisioning
    └── build-app.sh     # Compiles Rust + Swift and installs /Applications/Archer T3U Manager.app
```

## Troubleshooting

- **USB adapter disconnects or fails with `status: -71` (`EPROTO`):**
  Click **Attach USB** in the top bar (it cleanly detaches any stale QEMU USB handle and re-attaches `2357:0138`). Make sure `switch_usb_mode=0`, Wi-Fi power-save OFF, and USB autosuspend OFF are active inside the VM (all configured automatically by `scripts/setup-vm.sh`).
- **USB 2.0 vs USB 3.0:**
  The adapter intentionally stays in USB 2.0 High-Speed mode (`switch_usb_mode=0`) for QEMU passthrough stability — and as a bonus, avoids USB 3.0 RF interference in the 2.4 GHz band for long-range reception. With `microsocks` + BBR, throughput easily reaches **150–200 Mbps** on 5 GHz.

## License

[MIT](LICENSE)
