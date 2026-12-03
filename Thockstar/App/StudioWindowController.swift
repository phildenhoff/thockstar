import AppKit
import SwiftUI

/// On-demand AppKit window controller for Thockstar Studio.
/// Creates the `NSHostingController` + `NSWindow` only when opened, and destroys both
/// immediately on close so macOS reclaims all SwiftUI/Metal backing textures while idle!
@MainActor
final class StudioWindowController: NSObject, NSWindowDelegate {
    private var window: NSWindow?
    private weak var appState: AppState?

    init(appState: AppState) {
        self.appState = appState
        super.init()
    }

    func show() {
        if let existing = window {
            NSApp.setActivationPolicy(.regular)
            existing.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            return
        }

        guard let appState else { return }

        let rootView = StudioWindowView()
            .environmentObject(appState)
        let hosting = NSHostingController(rootView: rootView)
        hosting.sizingOptions = []

        let winSize = NSSize(width: 820, height: 655)
        let mouseLoc = NSEvent.mouseLocation
        let screen = NSScreen.screens.first(where: { $0.frame.contains(mouseLoc) }) ?? NSScreen.main ?? NSScreen.screens.first

        let initialRect: NSRect
        if let vf = screen?.visibleFrame {
            initialRect = NSRect(
                x: round(vf.midX - winSize.width * 0.5),
                y: round(vf.midY - winSize.height * 0.5),
                width: winSize.width,
                height: winSize.height
            )
        } else {
            initialRect = NSRect(origin: .zero, size: winSize)
        }

        let win = NSWindow(
            contentRect: initialRect,
            styleMask: [.titled, .closable, .miniaturizable, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        win.title = "Thockstar Studio"
        win.titlebarAppearsTransparent = true
        win.titleVisibility = .hidden
        win.isReleasedWhenClosed = false
        win.isRestorable = false
        win.backgroundColor = NSColor(red: 0.08, green: 0.085, blue: 0.105, alpha: 1.0)
        win.contentViewController = hosting
        win.delegate = self

        self.window = win
        NSApp.setActivationPolicy(.regular)
        win.setFrame(initialRect, display: true)
        win.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)

        // Re-assert exact screen center after AppKit's activation-policy transition completes
        DispatchQueue.main.async {
            let targetScreen = NSScreen.screens.first(where: { $0.frame.contains(mouseLoc) }) ?? NSScreen.main
            if let vf = targetScreen?.visibleFrame {
                let centered = NSRect(
                    x: round(vf.midX - win.frame.width * 0.5),
                    y: round(vf.midY - win.frame.height * 0.5),
                    width: win.frame.width,
                    height: win.frame.height
                )
                win.setFrame(centered, display: true)
            }
        }
    }

    func windowWillClose(_ notification: Notification) {
        guard let win = window else { return }
        appState?.setKeyVisualizerActive(false)
        appState?.endTelemetryPolling()

        // Release SwiftUI hosting controller & window backing store to free Metal/UI RAM!
        win.delegate = nil
        win.contentViewController = nil
        self.window = nil

        NSApp.setActivationPolicy(.accessory)
    }
}
