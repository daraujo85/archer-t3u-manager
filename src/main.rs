use axum::{
    Json, Router,
    extract::Query,
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::process::Command;

const UI_HTML: &str = include_str!("ui.html");
const POPOVER_HTML: &str = include_str!("popover.html");

fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn vm_bundle_dir() -> PathBuf {
    home_dir().join("Library/Containers/com.utmapp.UTM/Data/Documents/WiFi-T3U.utm")
}

fn ssh_key_path() -> PathBuf {
    home_dir().join(".ssh/wifi_t3u_ed25519")
}

fn app_data_dir() -> PathBuf {
    home_dir().join("Library/Application Support/ArcherT3UManager")
}

fn history_file_path() -> PathBuf {
    app_data_dir().join("history.json")
}

async fn run_cmd(prog: &str, args: &[&str], timeout_secs: u64) -> Result<String, String> {
    let fut = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .output();
    match tokio::time::timeout(Duration::from_secs(timeout_secs), fut).await {
        Ok(Ok(out)) => {
            if out.status.success() {
                Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
            } else {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                Err(if !err.is_empty() { err } else { stdout })
            }
        }
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("timeout".to_string()),
    }
}

async fn ssh_vm(remote_cmd: &str, timeout_secs: u64) -> Result<String, String> {
    let key = ssh_key_path().to_string_lossy().to_string();
    run_cmd(
        "ssh",
        &[
            "-o",
            "StrictHostKeyChecking=no",
            "-o",
            "UserKnownHostsFile=/dev/null",
            "-o",
            "ConnectTimeout=2",
            "-o",
            "BatchMode=yes",
            "-i",
            &key,
            "-p",
            "2222",
            "wifi@127.0.0.1",
            remote_cmd,
        ],
        timeout_secs,
    )
    .await
}

async fn is_vm_running() -> bool {
    run_cmd("pgrep", &["-f", "qemu-system-aarch64.*WiFi-T3U"], 2)
        .await
        .map(|s| !s.is_empty())
        .unwrap_or(false)
}

async fn is_usb_on_mac() -> bool {
    run_cmd("ioreg", &["-p", "IOUSB", "-w", "0"], 3)
        .await
        .map(|s| s.contains("802.11ac NIC"))
        .unwrap_or(false)
}

async fn is_port_open(port: u16) -> bool {
    matches!(
        tokio::time::timeout(
            Duration::from_millis(400),
            TcpStream::connect(("127.0.0.1", port))
        )
        .await,
        Ok(Ok(_))
    )
}

#[derive(Serialize)]
struct SystemState {
    vm_running: bool,
    ssh_ready: bool,
    socks_ready: bool,
    usb_on_mac: bool,
    usb_in_vm: bool,
    iface: Option<String>,
    state: String,
    connected_ssid: String,
    ip: String,
    gateway: String,
    router_ip: String,
    router_url: String,
    signal_dbm: Option<i32>,
    signal_pct: Option<u8>,
    ping_ms: Option<f64>,
    freq_mhz: Option<u32>,
    band: String,
    tx_bitrate: String,
    rx_bitrate: String,
    tx_power_dbm: Option<f64>,
    channel: Option<u32>,
    width_mhz: Option<u32>,
    reg_country: String,
    mimo_signal: String,
    tx_retries: u64,
    tx_failed: u64,
    beacon_loss: u64,
    rx_bytes: u64,
    tx_bytes: u64,
    snr_a: Option<i32>,
    snr_b: Option<i32>,
    evm_db: Option<i32>,
    igi: Option<u32>,
    cpu_core1_pct: u8,
    cpu_core2_pct: u8,
    ram_used_mb: u32,
    ram_total_mb: u32,
    ram_pct: u8,
    networks_5g: usize,
    networks_2g: usize,
}

#[derive(Serialize, Deserialize, Clone)]
struct WifiNetwork {
    in_use: bool,
    ssid: String,
    bssid: String,
    chan: String,
    band: String,
    rate: String,
    signal: u8,
    security: String,
    #[serde(default)]
    saved: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct HistoryEntry {
    #[serde(default)]
    date: String,
    time: String,
    #[serde(default)]
    ip: String,
    ssid: String,
    #[serde(default)]
    band: String,
    dbm: Option<i32>,
    dl: String,
    ul: String,
    ping: String,
}

#[derive(Serialize)]
struct ActionResult {
    ok: bool,
    message: String,
}

#[derive(Serialize)]
struct SpeedtestResult {
    ok: bool,
    download_mbps: f64,
    upload_mbps: f64,
    ping_ms: f64,
    external_ip: String,
    message: String,
}

#[derive(Deserialize)]
struct NetworksQuery {
    rescan: Option<u8>,
}

#[derive(Deserialize)]
struct QrQuery {
    ssid: String,
}

#[derive(Serialize)]
struct QrResponse {
    ok: bool,
    ssid: String,
    password: String,
    svg: String,
    message: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct ChannelAp {
    ssid: String,
    bssid: String,
    chan: u32,
    band: String,
    signal: u8,
    in_use: bool,
    #[serde(default)]
    is_yours: bool,
}

#[derive(Serialize)]
struct ChannelScore {
    chan: u32,
    ap_count: usize,
    interference: u32,
    peak_signal: u8,
    status: String,
}

#[derive(Serialize)]
struct ChannelAnalysis {
    aps_2g: Vec<ChannelAp>,
    aps_5g: Vec<ChannelAp>,
    scores_2g: Vec<ChannelScore>,
    scores_5g: Vec<ChannelScore>,
    best_2g: u32,
    best_5g: u32,
    best_2g_score: u32,
    best_5g_score: u32,
    current_ssid: String,
    current_band: String,
    current_chan: Option<u32>,
    yours_2g_ssid: String,
    yours_2g_chan: Option<u32>,
    yours_5g_ssid: String,
    yours_5g_chan: Option<u32>,
}

#[derive(Deserialize)]
struct ConnectReq {
    ssid: String,
    password: Option<String>,
    #[serde(default)]
    bssid: Option<String>,
    #[serde(default)]
    band: Option<String>,
}

async fn index() -> Html<&'static str> {
    Html(UI_HTML)
}

async fn popover_page() -> Html<&'static str> {
    Html(POPOVER_HTML)
}

async fn api_state() -> impl IntoResponse {
    let (vm_running, usb_on_mac, ssh_ready, socks_ready) = tokio::join!(
        is_vm_running(),
        is_usb_on_mac(),
        is_port_open(2222),
        is_port_open(1080),
    );

    let mut st = SystemState {
        vm_running,
        ssh_ready,
        socks_ready,
        usb_on_mac,
        usb_in_vm: false,
        iface: None,
        state: if vm_running {
            "booting".to_string()
        } else {
            "stopped".to_string()
        },
        connected_ssid: String::new(),
        ip: String::new(),
        gateway: String::new(),
        router_ip: String::new(),
        router_url: String::new(),
        signal_dbm: None,
        signal_pct: None,
        ping_ms: None,
        freq_mhz: None,
        band: String::new(),
        tx_bitrate: String::new(),
        rx_bitrate: String::new(),
        tx_power_dbm: None,
        channel: None,
        width_mhz: None,
        reg_country: String::new(),
        mimo_signal: String::new(),
        tx_retries: 0,
        tx_failed: 0,
        beacon_loss: 0,
        rx_bytes: 0,
        tx_bytes: 0,
        snr_a: None,
        snr_b: None,
        evm_db: None,
        igi: None,
        cpu_core1_pct: 0,
        cpu_core2_pct: 0,
        ram_used_mb: 0,
        ram_total_mb: 768,
        ram_pct: 0,
        networks_5g: 0,
        networks_2g: 0,
    };

    if vm_running && ssh_ready {
        let probe = r#"python3 -c '
import json, subprocess, time

def run(cmd):
    try:
        return subprocess.check_output(cmd, text=True, stderr=subprocess.DEVNULL, timeout=4)
    except Exception:
        return ""

def read_cpu():
    res = {}
    with open("/proc/stat") as f:
        for line in f:
            if line.startswith("cpu0 ") or line.startswith("cpu1 "):
                p = line.split()
                vals = [int(x) for x in p[1:8]]
                idle = vals[3] + vals[4]
                total = sum(vals)
                res[p[0]] = (idle, total)
    return res

c1 = read_cpu()
time.sleep(0.15)
c2 = read_cpu()
cpu_pct = {}
for k in ("cpu0", "cpu1"):
    if k in c1 and k in c2:
        di = c2[k][0] - c1[k][0]
        dt = c2[k][1] - c1[k][1]
        cpu_pct[k] = int(round(100.0 * (dt - di) / dt)) if dt > 0 else 0
    else:
        cpu_pct[k] = 0

mem = {}
with open("/proc/meminfo") as f:
    for line in f:
        p = line.split()
        if len(p) >= 2:
            mem[p[0].rstrip(":")] = int(p[1])
total_mb = max(1, mem.get("MemTotal", 768*1024) // 1024)
avail_mb = mem.get("MemAvailable", 0) // 1024
used_mb = max(0, total_mb - avail_mb)

usb_in_vm = "2357:0138" in run(["lsusb"])
iface = None
for line in run(["nmcli", "-t", "-f", "DEVICE,TYPE", "device"]).splitlines():
    p = line.split(":")
    if len(p) >= 2 and p[1] == "wifi":
        iface = p[0]
        break

state = "disconnected"
conn = ""
ip = ""
gw = ""
router_ip = ""
router_url = ""
bssid = ""
sig_dbm = None
freq = None
tx = ""
rx = ""
tx_power = None
chan_num = None
width_mhz = None
reg_country = ""
mimo_sig = ""
tx_retries = 0
tx_failed = 0
beacon_loss = 0
rx_bytes = 0
tx_bytes = 0
snr_a = None
snr_b = None
evm = None
igi = None
n5 = 0
n2 = 0
import re as _re
reg_out = run(["/usr/sbin/iw", "reg", "get"])
rm = _re.search(r"country ([A-Z0-9]{2}):", reg_out)
if rm:
    reg_country = rm.group(1)
if iface:
    for line in run(["nmcli", "-t", "-f", "GENERAL.STATE,GENERAL.CONNECTION,IP4.ADDRESS,IP4.GATEWAY", "device", "show", iface]).splitlines():
        if line.startswith("GENERAL.STATE:"):
            state = line.split(":", 1)[1].strip()
        elif line.startswith("GENERAL.CONNECTION:"):
            c = line.split(":", 1)[1].strip()
            conn = "" if c == "--" else c
        elif line.startswith("IP4.ADDRESS"):
            ip = line.split(":", 1)[1].strip().split("/")[0]
        elif line.startswith("IP4.GATEWAY"):
            g = line.split(":", 1)[1].strip()
            gw = "" if g == "--" else g
    info_out = run(["/usr/sbin/iw", "dev", iface, "info"])
    for line in info_out.splitlines():
        s = line.strip()
        if s.startswith("txpower"):
            try: tx_power = float(s.split()[1])
            except Exception: pass
        elif s.startswith("channel"):
            cm = _re.search(r"channel (\d+)", s)
            wm = _re.search(r"width:\s*(\d+)\s*MHz", s)
            if cm: chan_num = int(cm.group(1))
            if wm: width_mhz = int(wm.group(1))
    link = run(["/usr/sbin/iw", "dev", iface, "link"])
    for line in link.splitlines():
        s = line.strip()
        if s.startswith("Connected to "):
            bssid = s.split()[2].lower()
        elif s.startswith("signal:"):
            try: sig_dbm = int(s.split()[1])
            except Exception: pass
        elif s.startswith("freq:"):
            try: freq = int(float(s.split()[1]))
            except Exception: pass
        elif s.startswith("tx bitrate:"):
            tx = " ".join(s.split()[2:4])
        elif s.startswith("rx bitrate:"):
            rx = " ".join(s.split()[2:4])
    st_out = run(["/usr/sbin/iw", "dev", iface, "station", "dump"])
    for line in st_out.splitlines():
        s = line.strip()
        if s.startswith("signal avg:"):
            mm = _re.search(r"\[([^\]]+)\]", s)
            if mm: mimo_sig = mm.group(1)
        elif s.startswith("tx retries:"):
            try: tx_retries = int(s.split()[-1])
            except Exception: pass
        elif s.startswith("tx failed:"):
            try: tx_failed = int(s.split()[-1])
            except Exception: pass
        elif s.startswith("beacon loss:"):
            try: beacon_loss = int(s.split()[-1])
            except Exception: pass
        elif s.startswith("rx bytes:"):
            try: rx_bytes = int(s.split()[-1])
            except Exception: pass
        elif s.startswith("tx bytes:"):
            try: tx_bytes = int(s.split()[-1])
            except Exception: pass
    try:
        pi = run(["sudo", "sh", "-c", "cat /sys/kernel/debug/ieee80211/*/rtw88/phy_info"])
        def _nums(key):
            mm = _re.search(r"\[" + key + r"[^\]]*\]\s*=\s*\{([^}]*)\}", pi)
            if not mm: return []
            return [int(x) for x in mm.group(1).replace(" ", "").split(",") if x.lstrip("-").isdigit()]
        s_ = _nums("Rx SNR")
        if len(s_) >= 2 and (s_[0] or s_[1]):
            snr_a, snr_b = s_[0], s_[1]
        e_ = _nums("Rx EVM")
        if e_ and e_[0]: evm = e_[0]
        gm = _re.search(r"Current IGI = (0x[0-9a-fA-F]+)", pi)
        if gm: igi = int(gm.group(1), 16)
    except Exception:
        pass
    if conn and gw:
        cache_path = "/tmp/t3u_router_cache.json"
        ckey = f"{bssid}|{gw}"
        cached = None
        try:
            with open(cache_path) as cf:
                cdata = json.load(cf)
                if cdata.get("key") == ckey:
                    cached = cdata
        except Exception:
            pass
        if cached:
            router_ip = cached.get("router_ip", gw)
            router_url = cached.get("router_url", f"http://{gw}")
        else:
            neigh = {}
            for nl in run(["ip", "neigh", "show", "dev", iface]).splitlines():
                np = nl.split()
                if len(np) >= 5 and np[3] == "lladdr":
                    neigh[np[0]] = np[4].lower()
            gw_mac = neigh.get(gw, "")
            same_hw = bool(bssid and gw_mac and (bssid[:14] == gw_mac[:14] or bssid[:11] == gw_mac[:11]))
            router_ip = gw
            router_url = f"http://{gw}"
            if not same_hw:
                ap_ip = ""
                if bssid:
                    for nip, nmac in neigh.items():
                        if bssid[:14] == nmac[:14] or bssid[:11] == nmac[:11]:
                            ap_ip = nip
                            break
                subnet = ".".join(ip.split(".")[:3]) + "." if ip.count(".") == 3 else ""
                found_dom = ""
                found_ip = ""
                for dom in ("tplinkwifi.net", "tplinkrepeater.net", "miwifi.com", "router.asus.com", "mwlogin.net", "tendawifi.com"):
                    hout = run(["timeout", "0.5", "getent", "ahostsv4", dom])
                    if hout:
                        dip = hout.splitlines()[0].split()[0]
                        if dip and (dip.startswith(subnet) or dip.startswith(("192.168.", "10.", "172.16.", "172.17.", "172.18.", "172.19."))):
                            if not ap_ip or dip == ap_ip or dip != gw:
                                found_dom = dom
                                found_ip = dip
                                break
                if found_dom:
                    router_ip = found_ip
                    router_url = f"http://{found_dom}/"
                elif ap_ip:
                    router_ip = ap_ip
                    router_url = f"http://{ap_ip}"
            try:
                with open(cache_path, "w") as cf:
                    json.dump({"key": ckey, "router_ip": router_ip, "router_url": router_url}, cf)
            except Exception:
                pass
    ping_ms = None
    if conn:
        pout = run(["ping", "-I", iface, "-c", "1", "-W", "1", "1.1.1.1"])
        pm = _re.search(r"time=([\d.]+)\s*ms", pout)
        if pm:
            try: ping_ms = round(float(pm.group(1)), 1)
            except Exception: pass
    seen5, seen2 = set(), set()
    for line in run(["nmcli", "-t", "-f", "IN-USE,SSID,CHAN,FREQ", "device", "wifi", "list", "ifname", iface]).splitlines():
        p = _re.split(r"(?<!\\):", line)
        if len(p) >= 4 and p[1].strip():
            in_u = p[0].strip() == "*"
            ssid_n = p[1].replace(r"\:", ":").strip()
            ch = p[2].strip()
            fr = p[3].strip().split()[0]
            if ch.isdigit() and int(ch) > 14: seen5.add(ssid_n)
            else: seen2.add(ssid_n)
            if in_u:
                if chan_num is None and ch.isdigit(): chan_num = int(ch)
                if freq is None and fr.isdigit(): freq = int(fr)
    n5, n2 = len(seen5), len(seen2)
else:
    ping_ms = None

print(json.dumps({
    "usb_in_vm": usb_in_vm,
    "iface": iface,
    "state": state,
    "conn": conn,
    "ip": ip,
    "gw": gw,
    "router_ip": router_ip,
    "router_url": router_url,
    "sig_dbm": sig_dbm,
    "ping_ms": ping_ms,
    "freq": freq,
    "tx": tx,
    "rx": rx,
    "tx_power": tx_power,
    "chan": chan_num,
    "width": width_mhz,
    "reg": reg_country,
    "mimo": mimo_sig,
    "retries": tx_retries,
    "failed": tx_failed,
    "bloss": beacon_loss,
    "rx_b": rx_bytes,
    "tx_b": tx_bytes,
    "snr_a": snr_a,
    "snr_b": snr_b,
    "evm": evm,
    "igi": igi,
    "c0": cpu_pct["cpu0"],
    "c1": cpu_pct["cpu1"],
    "used_mb": used_mb,
    "total_mb": total_mb,
    "n5": n5,
    "n2": n2
}))
'"#;

        if let Ok(out) = ssh_vm(probe, 6).await
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&out)
        {
            st.usb_in_vm = v["usb_in_vm"].as_bool().unwrap_or(false);
            st.iface = v["iface"].as_str().map(|s| s.to_string());
            st.state = v["state"].as_str().unwrap_or("ready").to_string();
            st.connected_ssid = v["conn"].as_str().unwrap_or("").to_string();
            st.ip = v["ip"].as_str().unwrap_or("").to_string();
            st.gateway = v["gw"].as_str().unwrap_or("").to_string();
            st.router_ip = v["router_ip"].as_str().unwrap_or("").to_string();
            st.router_url = v["router_url"].as_str().unwrap_or("").to_string();
            st.signal_dbm = v["sig_dbm"].as_i64().map(|x| x as i32);
            if let Some(dbm) = st.signal_dbm {
                let pct = ((dbm + 90).clamp(0, 60) * 100 / 60) as u8;
                st.signal_pct = Some(pct);
            }
            st.ping_ms = v["ping_ms"].as_f64();
            st.freq_mhz = v["freq"].as_u64().map(|x| x as u32);
            st.channel = v["chan"].as_u64().map(|x| x as u32);
            if let Some(f) = st.freq_mhz {
                st.band = if f >= 5000 {
                    "5 GHz".to_string()
                } else {
                    "2.4 GHz".to_string()
                };
            } else if let Some(ch) = st.channel {
                st.band = if ch > 14 {
                    "5 GHz".to_string()
                } else {
                    "2.4 GHz".to_string()
                };
            }
            st.tx_bitrate = v["tx"].as_str().unwrap_or("").to_string();
            st.rx_bitrate = v["rx"].as_str().unwrap_or("").to_string();
            st.tx_power_dbm = v["tx_power"].as_f64();
            st.width_mhz = v["width"].as_u64().map(|x| x as u32);
            st.reg_country = v["reg"].as_str().unwrap_or("").to_string();
            st.mimo_signal = v["mimo"].as_str().unwrap_or("").to_string();
            st.tx_retries = v["retries"].as_u64().unwrap_or(0);
            st.tx_failed = v["failed"].as_u64().unwrap_or(0);
            st.beacon_loss = v["bloss"].as_u64().unwrap_or(0);
            st.rx_bytes = v["rx_b"].as_u64().unwrap_or(0);
            st.tx_bytes = v["tx_b"].as_u64().unwrap_or(0);
            st.snr_a = v["snr_a"].as_i64().map(|x| x as i32);
            st.snr_b = v["snr_b"].as_i64().map(|x| x as i32);
            st.evm_db = v["evm"].as_i64().map(|x| x as i32);
            st.igi = v["igi"].as_u64().map(|x| x as u32);
            st.cpu_core1_pct = v["c0"].as_u64().unwrap_or(0).min(100) as u8;
            st.cpu_core2_pct = v["c1"].as_u64().unwrap_or(0).min(100) as u8;
            st.ram_used_mb = v["used_mb"].as_u64().unwrap_or(0) as u32;
            st.ram_total_mb = v["total_mb"].as_u64().unwrap_or(768).max(1) as u32;
            st.ram_pct = ((st.ram_used_mb * 100) / st.ram_total_mb).min(100) as u8;
            st.networks_5g = v["n5"].as_u64().unwrap_or(0) as usize;
            st.networks_2g = v["n2"].as_u64().unwrap_or(0) as usize;
        }
    }

    Json(st)
}

async fn api_networks(Query(q): Query<NetworksQuery>) -> impl IntoResponse {
    if !is_vm_running().await || !is_port_open(2222).await {
        return Json(Vec::<WifiNetwork>::new());
    }
    let rescan_flag = if q.rescan.unwrap_or(0) == 1 { "1" } else { "0" };
    let script = format!(
        r#"python3 -c '
import json, re, subprocess
def run(cmd, t=8):
    try:
        return subprocess.check_output(cmd, text=True, stderr=subprocess.DEVNULL, timeout=t)
    except Exception:
        return ""
iface = None
for line in run(["nmcli", "-t", "-f", "DEVICE,TYPE", "device"]).splitlines():
    p = line.split(":")
    if len(p) >= 2 and p[1] == "wifi":
        iface = p[0]
        break
if not iface:
    print("[]")
    raise SystemExit
if "{rescan_flag}" == "1":
    run(["sudo", "nmcli", "device", "wifi", "rescan", "ifname", iface], 10)
    import time; time.sleep(2.5)
saved_set = set()
for line in run(["nmcli", "-t", "-f", "NAME,TYPE", "connection", "show"]).splitlines():
    p = line.split(":")
    if len(p) >= 2 and "wireless" in p[-1]:
        saved_set.add(":".join(p[:-1]).strip())
def parse_rate(r):
    m = re.search(r"(\d+(?:[.,]\d+)?)", r or "")
    if not m: return 0.0
    val = float(m.group(1).replace(",", "."))
    rl = (r or "").lower()
    if "gbit" in rl or "gb/s" in rl: return val * 1000.0
    if "kbit" in rl or "kb/s" in rl: return val / 1000.0
    return val
out = run(["nmcli", "-t", "-f", "IN-USE,SSID,BSSID,CHAN,FREQ,RATE,SIGNAL,SECURITY", "device", "wifi", "list", "ifname", iface])
seen = {{}}
for line in out.splitlines():
    parts = re.split(r"(?<!\\):", line)
    if len(parts) < 8: continue
    in_use = parts[0].strip() == "*"
    ssid = parts[1].replace(r"\:", ":").strip()
    if not ssid: continue
    bssid = parts[2].replace(r"\:", ":").strip()
    chan = parts[3].strip()
    freq = parts[4].strip()
    rate = parts[5].strip()
    try: signal = int(parts[6].strip())
    except ValueError: signal = 0
    sec = parts[7].strip() or "Aberta"
    band = "5 GHz" if (freq.startswith("5") or (chan.isdigit() and int(chan) > 14)) else "2.4 GHz"
    key = (ssid, band)
    entry = {{"in_use": in_use, "ssid": ssid, "bssid": bssid, "chan": chan, "band": band, "rate": rate, "signal": signal, "security": sec, "saved": ssid in saved_set}}
    if key not in seen or in_use or (not seen[key]["in_use"] and (signal, parse_rate(rate)) > (seen[key]["signal"], parse_rate(seen[key]["rate"]))):
        seen[key] = entry
print(json.dumps(sorted(seen.values(), key=lambda x: (-x["signal"], -parse_rate(x["rate"]), not x["in_use"], x["ssid"].lower()))))
'"#
    );

    if let Ok(out) = ssh_vm(&script, 14).await
        && let Ok(list) = serde_json::from_str::<Vec<WifiNetwork>>(&out)
    {
        return Json(list);
    }
    Json(Vec::new())
}

async fn api_vm_start() -> impl IntoResponse {
    if is_vm_running().await {
        // Make sure USB is attached too
        let attach = vm_bundle_dir().join("attach-t3u.sh");
        let _ = run_cmd("bash", &[&attach.to_string_lossy()], 5).await;
        return (
            StatusCode::OK,
            Json(ActionResult {
                ok: true,
                message: "VM já estava rodando (USB verificado).".to_string(),
            }),
        );
    }

    let script = vm_bundle_dir().join("run-qemu.sh");
    let spawn_res = Command::new("bash")
        .arg(&script)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    if let Err(e) = spawn_res {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ActionResult {
                ok: false,
                message: format!("Falha ao iniciar QEMU: {e}"),
            }),
        );
    }

    // Wait up to 18s for SSH to respond, then hot-plug USB automatically
    for _ in 0..18 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if ssh_vm("true", 2).await.is_ok() {
            let attach = vm_bundle_dir().join("attach-t3u.sh");
            let _ = run_cmd("bash", &[&attach.to_string_lossy()], 6).await;
            tokio::time::sleep(Duration::from_secs(2)).await;
            return (
                StatusCode::OK,
                Json(ActionResult {
                    ok: true,
                    message: "VM iniciada e Archer T3U Plus anexado!".to_string(),
                }),
            );
        }
    }

    (
        StatusCode::OK,
        Json(ActionResult {
            ok: true,
            message: "VM iniciada; aguardando serviços terminarem o boot.".to_string(),
        }),
    )
}

async fn detach_t3u_from_qemu() {
    let sock = vm_bundle_dir().join("Data/monitor.sock");
    if !sock.exists() {
        return;
    }
    let sock_str = sock.to_string_lossy().to_string();
    let py = r#"
import socket, sys, time
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.settimeout(1.5)
s.connect(sys.argv[1])
try: s.recv(4096)
except Exception: pass
s.sendall(b"device_del t3u\n")
time.sleep(1.2)
try: s.recv(4096)
except Exception: pass
s.close()
"#;
    let _ = run_cmd("python3", &["-c", py, &sock_str], 5).await;
}

async fn api_vm_stop() -> impl IntoResponse {
    if !is_vm_running().await {
        return (
            StatusCode::OK,
            Json(ActionResult {
                ok: true,
                message: "VM já está parada. Seguro para desplugar o USB.".to_string(),
            }),
        );
    }
    detach_t3u_from_qemu().await;
    let _ = ssh_vm("sudo poweroff", 4).await;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if !is_vm_running().await {
            break;
        }
    }
    if is_vm_running().await {
        let _ = run_cmd("pkill", &["-f", "qemu-system-aarch64.*WiFi-T3U"], 3).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    (
        StatusCode::OK,
        Json(ActionResult {
            ok: true,
            message: "VM parada com segurança. Pode desplugar o USB.".to_string(),
        }),
    )
}

async fn api_usb_detach() -> impl IntoResponse {
    if !is_vm_running().await {
        return (
            StatusCode::OK,
            Json(ActionResult {
                ok: true,
                message: "VM já está parada. Seguro para desplugar o USB.".to_string(),
            }),
        );
    }
    detach_t3u_from_qemu().await;
    (
        StatusCode::OK,
        Json(ActionResult {
            ok: true,
            message: "USB ejetado da VM. Seguro para desplugar o Archer T3U Plus!".to_string(),
        }),
    )
}

async fn api_usb_attach() -> impl IntoResponse {
    if !is_vm_running().await {
        return (
            StatusCode::BAD_REQUEST,
            Json(ActionResult {
                ok: false,
                message: "Inicie a VM antes de anexar o USB.".to_string(),
            }),
        );
    }
    let attach = vm_bundle_dir().join("attach-t3u.sh");
    match run_cmd("bash", &[&attach.to_string_lossy()], 6).await {
        Ok(_) => {
            if is_port_open(2222).await {
                // If rtw_8822bu probe failed (-114) after a USB -71 stall, reset USB and reload driver
                let recover = r#"python3 -c '
import fcntl, glob, os, subprocess, time
time.sleep(1.5)
if any(os.path.exists(d + "/wireless") for d in glob.glob("/sys/class/net/*")):
    raise SystemExit
for d in glob.glob("/sys/bus/usb/devices/*"):
    v, p = d + "/idVendor", d + "/idProduct"
    if os.path.exists(v) and open(v).read().strip() == "2357" and open(p).read().strip() == "0138":
        bus = int(open(d + "/busnum").read().strip())
        dev = int(open(d + "/devnum").read().strip())
        fd = os.open(f"/dev/bus/usb/{bus:03d}/{dev:03d}", os.O_WRONLY)
        fcntl.ioctl(fd, 21780, 0)
        os.close(fd)
        time.sleep(1.0)
        subprocess.run(["sudo", "modprobe", "-r", "rtw_8822bu"], capture_output=True)
        time.sleep(0.5)
        subprocess.run(["sudo", "modprobe", "rtw_8822bu"], capture_output=True)
        break
'"#;
                let _ = ssh_vm(&format!("sudo {recover}"), 12).await;
            }
            (
                StatusCode::OK,
                Json(ActionResult {
                    ok: true,
                    message: "Adaptador USB 2357:0138 anexado na VM!".to_string(),
                }),
            )
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ActionResult {
                ok: false,
                message: format!("Erro ao anexar USB: {e}"),
            }),
        ),
    }
}

async fn api_connect(Json(req): Json<ConnectReq>) -> impl IntoResponse {
    let ssid_json = serde_json::to_string(&req.ssid).unwrap_or_else(|_| "\"\"".to_string());
    let pass_json = serde_json::to_string(&req.password.unwrap_or_default())
        .unwrap_or_else(|_| "\"\"".to_string());
    let bssid_json = serde_json::to_string(&req.bssid.unwrap_or_default())
        .unwrap_or_else(|_| "\"\"".to_string());
    let band_json = serde_json::to_string(&req.band.unwrap_or_default())
        .unwrap_or_else(|_| "\"\"".to_string());
    let script = format!(
        r#"python3 -c '
import json, subprocess
ssid = {ssid_json}
password = {pass_json}
bssid = {bssid_json}.strip()
band = {band_json}.strip()
nm_band = "a" if band == "5 GHz" else ("bg" if band == "2.4 GHz" else "")
iface = None
out = subprocess.check_output(["nmcli", "-t", "-f", "DEVICE,TYPE", "device"], text=True)
for line in out.splitlines():
    p = line.split(":")
    if len(p) >= 2 and p[1] == "wifi":
        iface = p[0]
        break
if not iface:
    print(json.dumps({{"ok": False, "message": "Interface Wi-Fi nao encontrada"}}))
    raise SystemExit

# Check if a saved profile already exists for this SSID
has_saved = subprocess.run(["sudo", "nmcli", "connection", "show", ssid], capture_output=True).returncode == 0

if not password and has_saved:
    # 1-click reconnect using existing saved NetworkManager profile, locked to selected band/BSSID
    mod_cmd = ["sudo", "nmcli", "connection", "modify", ssid, "802-11-wireless.band", nm_band, "802-11-wireless.bssid", bssid]
    subprocess.run(mod_cmd, capture_output=True)
    p = subprocess.run(["sudo", "nmcli", "connection", "up", "id", ssid, "ifname", iface], capture_output=True, text=True, timeout=30)
else:
    if has_saved and password:
        # User supplied a new password — replace stale/incomplete profile cleanly
        subprocess.run(["sudo", "nmcli", "connection", "delete", "id", ssid], capture_output=True)
    cmd = ["sudo", "nmcli", "device", "wifi", "connect", ssid, "ifname", iface]
    if bssid:
        cmd += ["bssid", bssid]
    if password:
        cmd += ["password", password]
    p = subprocess.run(cmd, capture_output=True, text=True, timeout=30)
if p.returncode == 0:
    mod_cmd = ["sudo", "nmcli", "connection", "modify", ssid, "ipv4.route-metric", "100"]
    if nm_band:
        mod_cmd += ["802-11-wireless.band", nm_band]
    if bssid:
        mod_cmd += ["802-11-wireless.bssid", bssid]
    subprocess.run(mod_cmd, capture_output=True)
    subprocess.run(["sudo", "nmcli", "device", "reapply", iface], capture_output=True)
    print(json.dumps({{"ok": True, "message": p.stdout.strip() or f"Conectado em {{ssid}}"}}))
else:
    err_msg = p.stderr.strip() or p.stdout.strip() or "Falha ao conectar"
    if not has_saved or "Secrets were required" in err_msg:
        subprocess.run(["sudo", "nmcli", "connection", "delete", "id", ssid], capture_output=True)
    print(json.dumps({{"ok": False, "message": err_msg}}))
'"#
    );

    match ssh_vm(&script, 35).await {
        Ok(out) => {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&out) {
                let ok = v["ok"].as_bool().unwrap_or(false);
                let msg = v["message"].as_str().unwrap_or("Concluído").to_string();
                let code = if ok {
                    StatusCode::OK
                } else {
                    StatusCode::BAD_REQUEST
                };
                return (code, Json(ActionResult { ok, message: msg }));
            }
            (
                StatusCode::OK,
                Json(ActionResult {
                    ok: true,
                    message: out,
                }),
            )
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ActionResult {
                ok: false,
                message: format!("Falha ao conectar: {e}"),
            }),
        ),
    }
}

async fn api_disconnect() -> impl IntoResponse {
    let script = r#"python3 -c '
import subprocess
out = subprocess.check_output(["nmcli", "-t", "-f", "DEVICE,TYPE", "device"], text=True)
for line in out.splitlines():
    p = line.split(":")
    if len(p) >= 2 and p[1] == "wifi":
        subprocess.run(["sudo", "nmcli", "device", "disconnect", p[0]], check=False)
        break
'"#;
    match ssh_vm(script, 10).await {
        Ok(_) => (
            StatusCode::OK,
            Json(ActionResult {
                ok: true,
                message: "Wi-Fi desconectado.".to_string(),
            }),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ActionResult {
                ok: false,
                message: format!("Erro: {e}"),
            }),
        ),
    }
}

async fn api_speedtest() -> impl IntoResponse {
    if !is_port_open(1080).await {
        return Json(SpeedtestResult {
            ok: false,
            download_mbps: 0.0,
            upload_mbps: 0.0,
            ping_ms: 0.0,
            external_ip: String::new(),
            message: "Proxy SOCKS5 (127.0.0.1:1080) indisponível. Inicie a VM e conecte ao Wi-Fi."
                .to_string(),
        });
    }

    // 1. Real ICMP Ping (to 1.1.1.1 via Wi-Fi interface) + Fast.com Speedtest (via SOCKS5 proxy)
    let ping_script = r#"python3 -c '
import re, subprocess
iface = None
out = subprocess.check_output(["nmcli", "-t", "-f", "DEVICE,TYPE,STATE", "device"], text=True)
for line in out.splitlines():
    p = line.split(":")
    if len(p) >= 3 and p[1] == "wifi" and p[2] == "connected":
        iface = p[0]
        break
if not iface:
    print("0")
    raise SystemExit
p = subprocess.run(["ping", "-I", iface, "-c", "4", "-i", "0.2", "-W", "2", "1.1.1.1"], capture_output=True, text=True)
m = re.search(r"rtt min/avg/max/mdev = [\d.]+/([\d.]+)/", p.stdout)
print(m.group(1) if m else "0")
'"#;

    let fast_script = r#"
import concurrent.futures, json, os, re, subprocess, tempfile, time

PROXY = ["--socks5-hostname", "127.0.0.1:1080"]

def curl_get(url, max_time=10):
    p = subprocess.run(["curl", "-fsS", "-A", "Mozilla/5.0", "--max-time", str(max_time), *PROXY, url], capture_output=True)
    return p.stdout.decode("utf-8", "replace") if p.returncode == 0 else ""

def get_fast_data():
    tok = "YXNkZmFzZGxmbnNkYWZoYXNkZmhrYWxm"
    raw = curl_get(f"https://api.fast.com/netflix/speedtest/v2?https=true&token={tok}&urlCount=5", 10)
    if not raw:
        html = curl_get("https://fast.com", 10)
        m = re.search(r"app-[a-zA-Z0-9]+\.js", html)
        if m:
            js = curl_get("https://fast.com/" + m.group(0), 10)
            mt = re.search(r'token:"([^"]+)"', js)
            if mt:
                tok = mt.group(1)
                raw = curl_get(f"https://api.fast.com/netflix/speedtest/v2?https=true&token={tok}&urlCount=5", 10)
    try:
        return json.loads(raw) if raw else None
    except Exception:
        return None

data = get_fast_data()
if not data or not data.get("targets"):
    print(json.dumps({"ok": False}))
    raise SystemExit

ip = (data.get("client") or {}).get("ip", "")
targets = [t["url"] for t in data["targets"][:3] if t.get("url")]

def dl_worker(u):
    dl_url = u.replace("/speedtest?", "/speedtest/range/0-15728640?")
    p = subprocess.run(["curl", "-s", "-A", "Mozilla/5.0", "-o", "/dev/null", "--max-time", "10", *PROXY, "-w", "%{size_download}", dl_url], capture_output=True)
    try: return int(float(p.stdout.decode("utf-8", "replace").strip()))
    except Exception: return 0

t0 = time.monotonic()
with concurrent.futures.ThreadPoolExecutor(max_workers=len(targets)) as ex:
    dl_bytes = sum(ex.map(dl_worker, targets))
dl_elapsed = max(time.monotonic() - t0, 0.1)
dl_mbps = round((dl_bytes * 8.0 / dl_elapsed) / 1_000_000.0, 2)

fd, tmp = tempfile.mkstemp(prefix="fast_ul_")
try:
    with os.fdopen(fd, "wb") as f:
        f.write(b"\x00" * (5 * 1024 * 1024))
    def ul_worker(u):
        ul_url = u.replace("/speedtest?", "/speedtest/range/0-0?")
        p = subprocess.run(["curl", "-s", "-A", "Mozilla/5.0", "-o", "/dev/null", "--max-time", "10", *PROXY, "-X", "POST", "--data-binary", f"@{tmp}", "-w", "%{size_upload}", ul_url], capture_output=True)
        try: return int(float(p.stdout.decode("utf-8", "replace").strip()))
        except Exception: return 0
    t0 = time.monotonic()
    with concurrent.futures.ThreadPoolExecutor(max_workers=len(targets)) as ex:
        ul_bytes = sum(ex.map(ul_worker, targets))
    ul_elapsed = max(time.monotonic() - t0, 0.1)
    ul_mbps = round((ul_bytes * 8.0 / ul_elapsed) / 1_000_000.0, 2)
finally:
    try: os.unlink(tmp)
    except Exception: pass

print(json.dumps({"ok": True, "ip": ip, "dl": dl_mbps, "ul": ul_mbps}))
"#;

    let fast_args = ["-c", fast_script];
    let (ping_out, fast_res) = tokio::join!(
        ssh_vm(ping_script, 8),
        run_cmd("python3", &fast_args, 45)
    );

    let ping_ms: f64 = ping_out
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|v| (v * 10.0).round() / 10.0)
        .unwrap_or(0.0);

    let parsed = fast_res
        .ok()
        .and_then(|out| serde_json::from_str::<serde_json::Value>(out.trim()).ok());

    let Some(v) = parsed.filter(|v| v["ok"].as_bool().unwrap_or(false)) else {
        return Json(SpeedtestResult {
            ok: false,
            download_mbps: 0.0,
            upload_mbps: 0.0,
            ping_ms,
            external_ip: String::new(),
            message: "Sem acesso à internet pela antena USB (Fast.com indisponível). Conecte em uma rede Wi-Fi primeiro."
                .to_string(),
        });
    };

    let external_ip = v["ip"].as_str().unwrap_or("").to_string();
    let dl_mbps = v["dl"].as_f64().unwrap_or(0.0);
    let ul_mbps = v["ul"].as_f64().unwrap_or(0.0);

    Json(SpeedtestResult {
        ok: true,
        download_mbps: dl_mbps,
        upload_mbps: ul_mbps,
        ping_ms,
        external_ip,
        message: "Teste Fast.com concluído pelo Archer T3U Plus!".to_string(),
    })
}

fn is_same_router(ap: &ChannelAp, current: Option<&ChannelAp>) -> bool {
    if ap.in_use {
        return true;
    }
    let Some(cur) = current else {
        return false;
    };
    if !cur.ssid.is_empty() && cur.ssid != "(Oculta)" && ap.ssid == cur.ssid {
        return true;
    }
    // Same physical radio virtual BSSIDs (e.g. 88:C3:97:CA:FE:27 and 8E:C3:97:CA:FE:27,
    // or consecutive last-byte BSSIDs like ...:FE:27 and ...:FE:28)
    let a = ap.bssid.to_uppercase();
    let c = cur.bssid.to_uppercase();
    if a.len() == 17 && c.len() == 17 {
        if a[3..] == c[3..] || a[..14] == c[..14] {
            return true;
        }
    }
    false
}

async fn api_channels(Query(q): Query<NetworksQuery>) -> impl IntoResponse {
    let empty = ChannelAnalysis {
        aps_2g: vec![],
        aps_5g: vec![],
        scores_2g: vec![],
        scores_5g: vec![],
        best_2g: 1,
        best_5g: 36,
        best_2g_score: 0,
        best_5g_score: 0,
        current_ssid: String::new(),
        current_band: String::new(),
        current_chan: None,
        yours_2g_ssid: String::new(),
        yours_2g_chan: None,
        yours_5g_ssid: String::new(),
        yours_5g_chan: None,
    };
    if !is_vm_running().await || !is_port_open(2222).await {
        return Json(empty);
    }

    let rescan_flag = if q.rescan.unwrap_or(0) == 1 { "1" } else { "0" };
    let script = format!(
        r#"python3 -c '
import json, re, subprocess, time
def run(cmd, t=8):
    try:
        return subprocess.check_output(cmd, text=True, stderr=subprocess.DEVNULL, timeout=t)
    except Exception:
        return ""
iface = None
for line in run(["nmcli", "-t", "-f", "DEVICE,TYPE", "device"]).splitlines():
    p = line.split(":")
    if len(p) >= 2 and p[1] == "wifi":
        iface = p[0]
        break
if not iface:
    print("[]")
    raise SystemExit
if "{rescan_flag}" == "1":
    run(["sudo", "nmcli", "device", "wifi", "rescan", "ifname", iface], 10)
    time.sleep(2.5)
saved_set = set()
for line in run(["nmcli", "-t", "-f", "NAME,TYPE", "connection", "show"]).splitlines():
    p = line.split(":")
    if len(p) >= 2 and "wireless" in p[-1]:
        saved_set.add(":".join(p[:-1]).strip())
out = run(["nmcli", "-t", "-f", "IN-USE,SSID,BSSID,CHAN,FREQ,SIGNAL", "device", "wifi", "list", "ifname", iface])
aps = []
for line in out.splitlines():
    parts = re.split(r"(?<!\\):", line)
    if len(parts) < 6: continue
    in_use = parts[0].strip() == "*"
    ssid = parts[1].replace(r"\:", ":").strip() or "(Oculta)"
    bssid = parts[2].replace(r"\:", ":").strip()
    ch_s = parts[3].strip()
    freq = parts[4].strip()
    if not ch_s.isdigit(): continue
    chan = int(ch_s)
    try: sig = int(parts[5].strip())
    except ValueError: sig = 0
    band = "5 GHz" if (freq.startswith("5") or chan > 14) else "2.4 GHz"
    is_yours = in_use or (ssid in saved_set)
    aps.append({{"ssid": ssid, "bssid": bssid, "chan": chan, "band": band, "signal": sig, "in_use": in_use, "is_yours": is_yours}})
print(json.dumps(aps))
'"#
    );

    let mut all_aps: Vec<ChannelAp> = match ssh_vm(&script, 14).await {
        Ok(out) => serde_json::from_str(&out).unwrap_or_default(),
        Err(_) => vec![],
    };

    // Also mark virtual/hidden BSSIDs sharing the same physical radio MAC as any of your own APs
    let owned_seeds: Vec<ChannelAp> = all_aps.iter().filter(|a| a.is_yours).cloned().collect();
    for ap in &mut all_aps {
        if !ap.is_yours && owned_seeds.iter().any(|own| is_same_router(ap, Some(own))) {
            ap.is_yours = true;
        }
    }

    let aps_2g: Vec<ChannelAp> = all_aps
        .iter()
        .filter(|a| a.band == "2.4 GHz" && a.chan >= 1 && a.chan <= 13)
        .cloned()
        .collect();
    let aps_5g: Vec<ChannelAp> = all_aps
        .iter()
        .filter(|a| a.band == "5 GHz")
        .cloned()
        .collect();

    let current_ap = all_aps.iter().find(|a| a.in_use);
    let current_ssid = current_ap.map(|a| a.ssid.clone()).unwrap_or_default();
    let current_band = current_ap.map(|a| a.band.clone()).unwrap_or_default();
    let current_chan = current_ap.map(|a| a.chan);

    // Find your primary AP on 2.4 GHz and on 5 GHz (prefer in_use, then strongest named saved AP)
    let yours_2g = aps_2g
        .iter()
        .filter(|a| a.is_yours && a.ssid != "(Oculta)")
        .max_by_key(|a| (a.in_use, a.signal));
    let yours_2g_ssid = yours_2g.map(|a| a.ssid.clone()).unwrap_or_default();
    let yours_2g_chan = yours_2g.map(|a| a.chan);

    let yours_5g = aps_5g
        .iter()
        .filter(|a| a.is_yours && a.ssid != "(Oculta)")
        .max_by_key(|a| (a.in_use, a.signal));
    let yours_5g_ssid = yours_5g.map(|a| a.ssid.clone()).unwrap_or_default();
    let yours_5g_chan = yours_5g.map(|a| a.chan);

    // Score 2.4 GHz channels 1..=13 using NEIGHBOR APs only (excluding your own routers & their virtual BSSIDs)
    let mut scores_2g = Vec::new();
    for ch in 1u32..=13 {
        let mut load: f64 = 0.0;
        let mut ap_count = 0usize;
        let mut peak = 0u8;
        for ap in &aps_2g {
            if ap.is_yours {
                continue;
            }
            let dist = (ap.chan as i32 - ch as i32).abs();
            if dist == 0 {
                ap_count += 1;
                peak = peak.max(ap.signal);
            }
            if dist < 5 {
                let weight = 1.0 - (dist as f64) / 5.0;
                load += (ap.signal as f64) * weight;
            }
        }
        let interference = load.round() as u32;
        let status = if interference == 0 {
            "free"
        } else if interference < 90 {
            "good"
        } else if interference < 190 {
            "moderate"
        } else {
            "congested"
        };
        scores_2g.push(ChannelScore {
            chan: ch,
            ap_count,
            interference,
            peak_signal: peak,
            status: status.to_string(),
        });
    }

    // Recommend best non-overlapping 2.4 GHz channel among 1, 6, 11 (prefer your current 2.4G channel on tie)
    let (best_2g, best_2g_score) = [1u32, 6, 11]
        .iter()
        .map(|&ch| {
            let sc = scores_2g
                .iter()
                .find(|s| s.chan == ch)
                .map(|s| s.interference)
                .unwrap_or(0);
            let not_current = if yours_2g_chan == Some(ch) { 0u8 } else { 1u8 };
            (ch, sc, not_current)
        })
        .min_by_key(|&(_, sc, nc)| (sc, nc))
        .map(|(ch, sc, _)| (ch, sc))
        .unwrap_or((1, 0));

    // Score standard non-DFS 5 GHz channels (UNII-1 + UNII-3) using NEIGHBOR APs only
    let chans_5g: [u32; 9] = [36, 40, 44, 48, 149, 153, 157, 161, 165];
    let mut scores_5g = Vec::new();
    for &ch in &chans_5g {
        let mut load: f64 = 0.0;
        let mut ap_count = 0usize;
        let mut peak = 0u8;
        for ap in &aps_5g {
            if ap.is_yours {
                continue;
            }
            if ap.chan == ch {
                ap_count += 1;
                peak = peak.max(ap.signal);
                load += ap.signal as f64;
            } else {
                // 80 MHz block adjacency (36-48 share one 80MHz block; 149-161 share one 80MHz block)
                let same_80_low = (36..=48).contains(&ch) && (36..=48).contains(&ap.chan);
                let same_80_high = (149..=161).contains(&ch) && (149..=161).contains(&ap.chan);
                if same_80_low || same_80_high {
                    load += (ap.signal as f64) * 0.35;
                }
            }
        }
        let interference = load.round() as u32;
        let status = if interference == 0 {
            "free"
        } else if interference < 70 {
            "good"
        } else if interference < 150 {
            "moderate"
        } else {
            "congested"
        };
        scores_5g.push(ChannelScore {
            chan: ch,
            ap_count,
            interference,
            peak_signal: peak,
            status: status.to_string(),
        });
    }

    // Prefer your current 5G channel on tie (no unnecessary channel change!)
    let (best_5g, best_5g_score) = scores_5g
        .iter()
        .min_by_key(|s| {
            let not_current = if yours_5g_chan == Some(s.chan) { 0u8 } else { 1u8 };
            (s.interference, s.ap_count, not_current)
        })
        .map(|s| (s.chan, s.interference))
        .unwrap_or((36, 0));

    Json(ChannelAnalysis {
        aps_2g,
        aps_5g,
        scores_2g,
        scores_5g,
        best_2g,
        best_5g,
        best_2g_score,
        best_5g_score,
        current_ssid,
        current_band,
        current_chan,
        yours_2g_ssid,
        yours_2g_chan,
        yours_5g_ssid,
        yours_5g_chan,
    })
}

fn escape_wifi_qr(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace(':', "\\:")
        .replace('"', "\\\"")
}

async fn api_wifi_qr(Query(q): Query<QrQuery>) -> impl IntoResponse {
    if !is_vm_running().await || !is_port_open(2222).await {
        return Json(QrResponse {
            ok: false,
            ssid: q.ssid,
            password: String::new(),
            svg: String::new(),
            message: "VM offline.".to_string(),
        });
    }
    let ssid_json = serde_json::to_string(&q.ssid).unwrap_or_else(|_| "\"\"".to_string());
    let script = format!(
        r#"python3 -c '
import json, subprocess
ssid = {ssid_json}
p = subprocess.run(["sudo", "nmcli", "-s", "-g", "802-11-wireless-security.psk", "connection", "show", ssid], capture_output=True, text=True, timeout=6)
if p.returncode != 0:
    print(json.dumps({{"ok": False, "psk": ""}}))
else:
    print(json.dumps({{"ok": True, "psk": p.stdout.strip()}}))
'"#
    );

    let (ok, password) = match ssh_vm(&script, 8).await {
        Ok(out) => {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&out) {
                (
                    v["ok"].as_bool().unwrap_or(false),
                    v["psk"].as_str().unwrap_or("").to_string(),
                )
            } else {
                (false, String::new())
            }
        }
        Err(_) => (false, String::new()),
    };

    if !ok {
        return Json(QrResponse {
            ok: false,
            ssid: q.ssid,
            password: String::new(),
            svg: String::new(),
            message: "Perfil Wi-Fi não encontrado na VM.".to_string(),
        });
    }

    let payload = if password.is_empty() {
        format!("WIFI:T:nopass;S:{};;", escape_wifi_qr(&q.ssid))
    } else {
        format!(
            "WIFI:T:WPA;S:{};P:{};;",
            escape_wifi_qr(&q.ssid),
            escape_wifi_qr(&password)
        )
    };

    let svg = match qrcode::QrCode::new(payload.as_bytes()) {
        Ok(code) => code
            .render::<qrcode::render::svg::Color>()
            .min_dimensions(180, 180)
            .dark_color(qrcode::render::svg::Color("#181D31"))
            .light_color(qrcode::render::svg::Color("#FFFFFF"))
            .quiet_zone(true)
            .build(),
        Err(e) => {
            return Json(QrResponse {
                ok: false,
                ssid: q.ssid,
                password,
                svg: String::new(),
                message: format!("Erro QR: {e}"),
            });
        }
    };

    Json(QrResponse {
        ok: true,
        ssid: q.ssid,
        password,
        svg,
        message: "OK".to_string(),
    })
}

fn load_history_from_disk() -> Vec<HistoryEntry> {
    let path = history_file_path();
    if let Ok(raw) = std::fs::read_to_string(&path)
        && let Ok(list) = serde_json::from_str::<Vec<HistoryEntry>>(&raw)
    {
        return list;
    }
    Vec::new()
}

fn save_history_to_disk(list: &[HistoryEntry]) {
    let dir = app_data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(raw) = serde_json::to_string_pretty(list) {
        let _ = std::fs::write(history_file_path(), raw);
    }
}

async fn api_history_get() -> impl IntoResponse {
    Json(load_history_from_disk())
}

async fn api_history_add(Json(entry): Json<HistoryEntry>) -> impl IntoResponse {
    let mut list = load_history_from_disk();
    list.insert(0, entry);
    if list.len() > 100 {
        list.truncate(100);
    }
    save_history_to_disk(&list);
    Json(list)
}

async fn api_history_clear() -> impl IntoResponse {
    save_history_to_disk(&[]);
    Json(ActionResult {
        ok: true,
        message: "Histórico limpo.".to_string(),
    })
}

#[tokio::main]
async fn main() {
    let base_path = std::env::var("PATH").unwrap_or_default();
    let full_path = format!("/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:{base_path}");
    unsafe {
        std::env::set_var("PATH", full_path);
    }

    let app = Router::new()
        .route("/", get(index))
        .route("/popover", get(popover_page))
        .route("/api/state", get(api_state))
        .route("/api/networks", get(api_networks))
        .route("/api/channels", get(api_channels))
        .route("/api/wifi/qr", get(api_wifi_qr))
        .route("/api/history", get(api_history_get).post(api_history_add).delete(api_history_clear))
        .route("/api/vm/start", post(api_vm_start))
        .route("/api/vm/stop", post(api_vm_stop))
        .route("/api/usb/attach", post(api_usb_attach))
        .route("/api/usb/detach", post(api_usb_detach))
        .route("/api/connect", post(api_connect))
        .route("/api/disconnect", post(api_disconnect))
        .route("/api/speedtest", post(api_speedtest));

    let addr = "127.0.0.1:7338";
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    println!("READY:{addr}");
    axum::serve(listener, app).await.unwrap();
}
