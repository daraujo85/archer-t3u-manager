#!/usr/bin/env bash
set -euo pipefail

# Provisions a lightweight headless Debian 13 ARM64 QEMU VM for
# TP-Link Archer T3U / T3U Plus (Realtek RTL8812BU, USB 2357:0138).
#
# Usage:
#   REGDOM=US ./scripts/setup-vm.sh   # defaults to BR

REGDOM="${REGDOM:-BR}"
VM_BUNDLE="$HOME/Library/Containers/com.utmapp.UTM/Data/Documents/WiFi-T3U.utm"
VM_DATA="$VM_BUNDLE/Data"
SSH_KEY="$HOME/.ssh/wifi_t3u_ed25519"

mkdir -p "$VM_DATA"

if ! command -v qemu-system-aarch64 >/dev/null 2>&1; then
  echo "Error: qemu-system-aarch64 not found. Install it via: brew install qemu" >&2
  exit 1
fi

if [ ! -f "$SSH_KEY" ]; then
  echo "==> Generating dedicated SSH key ($SSH_KEY)..."
  ssh-keygen -t ed25519 -f "$SSH_KEY" -N "" -C "wifi-t3u-vm"
fi
PUBKEY="$(cat "${SSH_KEY}.pub")"

if [ ! -f "$VM_DATA/debian-13-wifi-t3u.qcow2" ]; then
  echo "==> Downloading Debian 13 (Trixie) ARM64 generic cloud image..."
  curl -fSL --progress-bar \
    -o "$VM_DATA/debian-13-wifi-t3u.qcow2" \
    https://cloud.debian.org/images/cloud/trixie/latest/debian-13-generic-arm64.qcow2
  qemu-img resize "$VM_DATA/debian-13-wifi-t3u.qcow2" 6G
fi

if [ ! -f "$VM_DATA/efi-vars.fd" ]; then
  cp /opt/homebrew/share/qemu/edk2-aarch64-vars.fd "$VM_DATA/efi-vars.fd"
fi

SEED_TMP="$(mktemp -d)"
trap 'rm -rf "$SEED_TMP"' EXIT

cat > "$SEED_TMP/meta-data" <<'EOF'
instance-id: wifi-t3u-01
local-hostname: wifi-t3u
EOF

cat > "$SEED_TMP/user-data" <<EOF
#cloud-config
hostname: wifi-t3u
manage_etc_hosts: true
ssh_pwauth: true

users:
  - name: wifi
    sudo: ALL=(ALL) NOPASSWD:ALL
    groups: [sudo, plugdev]
    shell: /bin/bash
    lock_passwd: false
    plain_text_passwd: wifi
    ssh_authorized_keys:
      - ${PUBKEY}

write_files:
  - path: /etc/apt/sources.list.d/non-free-firmware.sources
    content: |
      Types: deb
      URIs: http://deb.debian.org/debian
      Suites: trixie trixie-updates
      Components: main non-free-firmware
      Signed-By: /usr/share/keyrings/debian-archive-keyring.gpg
  - path: /etc/modprobe.d/rtw88.conf
    content: |
      options rtw88_usb switch_usb_mode=0
      options rtw88_core disable_lps_deep=y
      options rtw_usb switch_usb_mode=0
      options rtw_core disable_lps_deep=y
  - path: /etc/modprobe.d/cfg80211.conf
    content: |
      options cfg80211 ieee80211_regdom=${REGDOM}
  - path: /etc/NetworkManager/conf.d/wifi-powersave-off.conf
    content: |
      [connection]
      wifi.powersave = 2
  - path: /etc/NetworkManager/conf.d/wifi-no-rand-mac.conf
    content: |
      [device]
      wifi.scan-rand-mac-address=no

      [connection]
      wifi.cloned-mac-address=preserve
  - path: /etc/udev/rules.d/50-rtw88-no-autosuspend.rules
    content: |
      ACTION=="add", SUBSYSTEM=="usb", ATTR{idVendor}=="2357", ATTR{idProduct}=="0138", ATTR{power/control}="on", ATTR{power/autosuspend}="-1"
  - path: /etc/udev/rules.d/51-wifi-no-powersave.rules
    content: |
      ACTION=="add", SUBSYSTEM=="net", KERNEL=="wl*", RUN+="/usr/sbin/iw dev \$name set power_save off"
  - path: /etc/modules-load.d/bbr.conf
    content: |
      tcp_bbr
  - path: /etc/sysctl.d/99-wifi-t3u-tuning.conf
    content: |
      net.core.default_qdisc = fq
      net.ipv4.tcp_congestion_control = bbr
      net.core.rmem_max = 16777216
      net.core.wmem_max = 16777216
      net.ipv4.tcp_rmem = 4096 87380 16777216
      net.ipv4.tcp_wmem = 4096 65536 16777216
      net.ipv4.tcp_fastopen = 3
      net.ipv4.tcp_mtu_probing = 1
  - path: /etc/systemd/system/wifi-t3u-socks.service
    content: |
      [Unit]
      Description=Archer T3U Plus SOCKS5 Proxy (microsocks)
      After=network-online.target NetworkManager.service

      [Service]
      ExecStart=/usr/bin/microsocks -i 0.0.0.0 -p 1080
      Restart=always
      RestartSec=2

      [Install]
      WantedBy=multi-user.target

runcmd:
  - apt-get update
  - DEBIAN_FRONTEND=noninteractive apt-get install -y firmware-realtek wireless-regdb network-manager wpasupplicant iw rfkill usbutils microsocks
  - modprobe tcp_bbr || true
  - sysctl --system || true
  - systemctl daemon-reload
  - systemctl enable --now NetworkManager wifi-t3u-socks.service
  - nmcli connection modify 'Wired connection 1' ipv4.route-metric 1000 || true
EOF

echo "==> Building cloud-init seed ISO..."
hdiutil makehybrid -o "$VM_DATA/cidata.iso" "$SEED_TMP" -iso -joliet -default-volume-name cidata -ov >/dev/null

cat > "$VM_BUNDLE/run-qemu.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail

VM_DIR="$HOME/Library/Containers/com.utmapp.UTM/Data/Documents/WiFi-T3U.utm/Data"
EFI_CODE="/opt/homebrew/share/qemu/edk2-aarch64-code.fd"
EFI_VARS="$VM_DIR/efi-vars.fd"
DISK="$VM_DIR/debian-13-wifi-t3u.qcow2"
SEED="$VM_DIR/cidata.iso"
LOG="$VM_DIR/console.log"

if [ ! -f "$EFI_VARS" ]; then
  cp /opt/homebrew/share/qemu/edk2-aarch64-vars.fd "$EFI_VARS"
fi

ARGS=(
  -name "WiFi-T3U"
  -M virt,highmem=on
  -accel hvf
  -cpu host
  -smp 2
  -m 768
  -drive "if=pflash,format=raw,readonly=on,file=$EFI_CODE"
  -drive "if=pflash,format=raw,file=$EFI_VARS"
  -drive "if=virtio,format=qcow2,file=$DISK"
  -netdev "user,id=net0,hostfwd=tcp:127.0.0.1:2222-:22,hostfwd=tcp:127.0.0.1:8080-:8080,hostfwd=tcp:127.0.0.1:1080-:1080"
  -device virtio-net-pci,netdev=net0
  -device qemu-xhci,id=xhci
  -nographic
  -serial "file:$LOG"
  -monitor "unix:$VM_DIR/monitor.sock,server,nowait"
)

if [ -f "$SEED" ]; then
  ARGS+=(-drive "if=virtio,format=raw,readonly=on,file=$SEED")
fi

exec /opt/homebrew/bin/qemu-system-aarch64 "${ARGS[@]}"
EOF

cat > "$VM_BUNDLE/attach-t3u.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
SOCK="$HOME/Library/Containers/com.utmapp.UTM/Data/Documents/WiFi-T3U.utm/Data/monitor.sock"
python3 - "$SOCK" <<'PY'
import socket, sys, time
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.connect(sys.argv[1])
s.settimeout(1.0)
try: s.recv(4096)
except Exception: pass
s.sendall(b"device_del t3u\n")
time.sleep(1.5)
try: s.recv(4096)
except Exception: pass
s.sendall(b"device_add usb-host,id=t3u,bus=xhci.0,vendorid=0x2357,productid=0x0138\n")
time.sleep(1.2)
try: s.recv(4096)
except Exception: pass
s.close()
print("Archer T3U Plus (2357:0138) attached to WiFi-T3U VM.")
PY
EOF

chmod +x "$VM_BUNDLE/run-qemu.sh" "$VM_BUNDLE/attach-t3u.sh"
echo "==> VM provisioned at $VM_BUNDLE (REGDOM=$REGDOM)."
