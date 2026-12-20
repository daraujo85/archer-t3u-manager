import Cocoa
import WebKit

class PopoverViewController: NSViewController, WKScriptMessageHandler {
    var webView: WKWebView?
    weak var appDelegate: AppDelegate?

    override func loadView() {
        let frame = NSRect(x: 0, y: 0, width: 300, height: 370)
        let fx = NSVisualEffectView(frame: frame)
        fx.material = .hudWindow
        fx.blendingMode = .behindWindow
        fx.state = .active

        let config = WKWebViewConfiguration()
        config.userContentController.add(self, name: "tray")
        let wv = WKWebView(frame: frame, configuration: config)
        wv.autoresizingMask = [.width, .height]
        wv.setValue(false, forKey: "drawsBackground")
        fx.addSubview(wv)

        self.webView = wv
        self.view = fx
    }

    func reload() {
        let _ = self.view // ensure loadView() has run
        if let url = URL(string: "http://127.0.0.1:7338/popover") {
            webView?.load(URLRequest(url: url))
        }
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let body = message.body as? [String: Any],
              let action = body["action"] as? String else { return }
        DispatchQueue.main.async {
            switch action {
            case "open":
                self.appDelegate?.popover.performClose(nil)
                self.appDelegate?.showWindow()
            case "copyProxy":
                self.appDelegate?.copyProxy()
            case "quit":
                self.appDelegate?.quitApp()
            default:
                break
            }
        }
    }
}

class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate, WKScriptMessageHandler {
    var window: NSWindow!
    var webView: WKWebView!
    var serverProcess: Process?
    var statusItem: NSStatusItem!
    var popover: NSPopover!
    var popoverVC: PopoverViewController!
    var pollTimer: Timer?
    var shouldQuit = false

    func startRustServer() {
        guard let execDir = Bundle.main.executableURL?.deletingLastPathComponent() else { return }
        let serverURL = execDir.appendingPathComponent("archer-t3u-server")
        let proc = Process()
        proc.executableURL = serverURL
        var env = ProcessInfo.processInfo.environment
        let curPath = env["PATH"] ?? ""
        env["PATH"] = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:\(curPath)"
        proc.environment = env
        proc.standardOutput = Pipe()
        proc.standardError = Pipe()
        try? proc.run()
        self.serverProcess = proc
    }

    // Native Apple SF Symbols style: exact macOS Wi-Fi symbol + crisp mini USB plug badge
    func makeMenuBarIcon(connected: Bool) -> NSImage {
        let size = NSSize(width: 24, height: 18)
        let img = NSImage(size: size, flipped: false) { _ in
            let wifiName = connected ? "wifi" : "wifi.slash"
            let cfg = NSImage.SymbolConfiguration(pointSize: 14.5, weight: .semibold)
            if let wifiSym = NSImage(systemSymbolName: wifiName, accessibilityDescription: "Wi-Fi USB")?.withSymbolConfiguration(cfg) {
                let wSize = wifiSym.size
                let y = (size.height - wSize.height) / 2.0 + 0.5
                wifiSym.draw(in: NSRect(x: 0.5, y: y, width: wSize.width, height: wSize.height))
            }

            // Crisp mini "U" pill badge in the bottom-right matching SF Symbols weight
            let badgeRect = NSRect(x: 15.0, y: 1.5, width: 8.2, height: 8.2)
            let badgePath = NSBezierPath(roundedRect: badgeRect, xRadius: 2.3, yRadius: 2.3)
            NSColor.labelColor.setFill()
            badgePath.fill()

            let attrs: [NSAttributedString.Key: Any] = [
                .font: NSFont.systemFont(ofSize: 6.2, weight: .black),
                .foregroundColor: NSColor.clear
            ]
            // Cut out "U" inside the solid template badge so it stays crisp in both Light & Dark Mode
            if let ctx = NSGraphicsContext.current?.cgContext {
                ctx.saveGState()
                ctx.setBlendMode(.clear)
                let str = NSAttributedString(string: "U", attributes: [
                    .font: NSFont.systemFont(ofSize: 6.4, weight: .black),
                    .foregroundColor: NSColor.black
                ])
                let sSize = str.size()
                let tx = badgeRect.midX - sSize.width / 2.0
                let ty = badgeRect.midY - sSize.height / 2.0 + 0.2
                str.draw(at: NSPoint(x: tx, y: ty))
                ctx.restoreGState()
            }
            _ = attrs
            return true
        }
        img.isTemplate = true
        return img
    }

    func setupMenuBar() {
        statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        if let btn = statusItem.button {
            btn.image = makeMenuBarIcon(connected: false)
            btn.toolTip = "Archer T3U Plus (Wi-Fi USB)"
            btn.action = #selector(togglePopover(_:))
            btn.target = self
        }

        popoverVC = PopoverViewController()
        popoverVC.appDelegate = self
        popover = NSPopover()
        popover.contentSize = NSSize(width: 295, height: 390)
        popover.behavior = .transient
        popover.animates = true
        popover.contentViewController = popoverVC
    }

    @objc func togglePopover(_ sender: AnyObject?) {
        guard let btn = statusItem.button else { return }
        if popover.isShown {
            popover.performClose(sender)
        } else {
            popover.show(relativeTo: btn.bounds, of: btn, preferredEdge: .minY)
            popoverVC.reload()
            NSApp.activate(ignoringOtherApps: true)
        }
    }

    func pollIcon() {
        guard let url = URL(string: "http://127.0.0.1:7338/api/state") else { return }
        URLSession.shared.dataTask(with: url) { [weak self] data, _, _ in
            guard let self = self, let data = data,
                  let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
            let ssid = json["connected_ssid"] as? String ?? ""
            DispatchQueue.main.async {
                self.statusItem.button?.image = self.makeMenuBarIcon(connected: !ssid.isEmpty)
            }
        }.resume()
    }

    @objc func showWindow() {
        window.deminiaturize(nil)
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    @objc func copyProxy() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString("127.0.0.1:1080", forType: .string)
    }

    @objc func quitApp() {
        shouldQuit = true
        NSApp.terminate(nil)
    }

    func buildMenu() {
        let mainMenu = NSMenu()
        let appItem = NSMenuItem()
        mainMenu.addItem(appItem)
        let appMenu = NSMenu()
        appMenu.addItem(withTitle: "Recarregar", action: #selector(reloadPage), keyEquivalent: "r")
        appMenu.addItem(NSMenuItem.separator())
        appMenu.addItem(withTitle: "Encerrar Archer T3U Manager", action: #selector(quitApp), keyEquivalent: "q")
        appItem.submenu = appMenu

        let editItem = NSMenuItem()
        mainMenu.addItem(editItem)
        let editMenu = NSMenu(title: "Editar")
        editMenu.addItem(withTitle: "Cortar", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        editMenu.addItem(withTitle: "Copiar", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        editMenu.addItem(withTitle: "Colar", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        editMenu.addItem(withTitle: "Selecionar Tudo", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        editItem.submenu = editMenu

        NSApp.mainMenu = mainMenu
    }

    @objc func reloadPage() {
        webView?.reload()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        buildMenu()
        setupMenuBar()
        startRustServer()

        let rect = NSRect(x: 0, y: 0, width: 980, height: 725)
        window = NSWindow(
            contentRect: rect,
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        window.title = "Archer T3U Plus"
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.minSize = NSSize(width: 900, height: 710)
        window.center()
        window.delegate = self

        let config = WKWebViewConfiguration()
        config.userContentController.add(self, name: "win")
        webView = WKWebView(frame: window.contentView!.bounds, configuration: config)
        webView.autoresizingMask = [.width, .height]
        window.contentView?.addSubview(webView)

        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        DispatchQueue.main.async { self.layoutTrafficLights() }

        DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) {
            if let url = URL(string: "http://127.0.0.1:7338") {
                self.webView.load(URLRequest(url: url))
            }
            self.pollIcon()
        }

        pollTimer = Timer.scheduledTimer(withTimeInterval: 5.0, repeats: true) { [weak self] _ in
            self?.pollIcon()
        }
    }

    // Centers the traffic lights inside our own 54px header (unified titlebar)
    func layoutTrafficLights() {
        guard let w = window else { return }
        let kinds: [NSWindow.ButtonType] = [.closeButton, .miniaturizeButton, .zoomButton]
        for (i, k) in kinds.enumerated() {
            guard let b = w.standardWindowButton(k), let sv = b.superview else { continue }
            let spacing: CGFloat = 20
            let y = sv.bounds.height - 27 - b.frame.height / 2
            b.setFrameOrigin(NSPoint(x: 20 + CGFloat(i) * spacing, y: y))
        }
    }

    func windowDidResize(_ notification: Notification) { layoutTrafficLights() }
    func windowDidBecomeKey(_ notification: Notification) { layoutTrafficLights() }
    func windowDidExitFullScreen(_ notification: Notification) { layoutTrafficLights() }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let action = message.body as? String else { return }
        DispatchQueue.main.async {
            switch action {
            case "drag":
                if let ev = NSApp.currentEvent { self.window.performDrag(with: ev) }
            case "zoom":
                self.window.zoom(nil)
            default:
                if action.hasPrefix("openUrl:") {
                    let raw = String(action.dropFirst("openUrl:".count))
                    if let u = URL(string: raw) {
                        NSWorkspace.shared.open(u)
                    }
                }
            }
        }
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        if shouldQuit { return true }
        window.orderOut(nil)
        return false
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        showWindow()
        return true
    }

    func applicationWillTerminate(_ notification: Notification) {
        pollTimer?.invalidate()
        serverProcess?.terminate()
    }
}

let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.run()
