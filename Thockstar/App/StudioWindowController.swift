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

        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 820, height: 655),
            styleMask: [.titled, .closable, .miniaturizable, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        win.title = "Thockstar Studio"
        win.titlebarAppearsTransparent = true
        win.titleVisibility = .hidden
        win.isReleasedWhenClosed = false
        win.backgroundColor = NSColor(red: 0.08, green: 0.085, blue: 0.105, alpha: 1.0)
        win.contentViewController = hosting
        win.delegate = self
        win.center()

        self.window = win
        NSApp.setActivationPolicy(.regular)
        win.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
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
