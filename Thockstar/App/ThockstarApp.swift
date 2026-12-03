import AppKit
import SwiftUI

@main
struct ThockstarApp: App {
    @StateObject private var appState = AppState()

    var body: some Scene {
        MenuBarExtra {
            MenuBarPopoverView()
                .environmentObject(appState)
        } label: {
            Image(nsImage: MenuBarKeycapIcon.makeIcon(active: appState.enabled))
        }
        .menuBarExtraStyle(.window)
    }
}

/// Simplified 18×18pt macOS template menu bar icon echoing the Thockstar App Icon:
/// sculpted 3D keycap outline with the signature 4-point star emblem centered on the face.
enum MenuBarKeycapIcon {
    private static let activeIcon: NSImage = render(active: true)
    private static let mutedIcon: NSImage = render(active: false)

    static func makeIcon(active: Bool) -> NSImage {
        active ? activeIcon : mutedIcon
    }

    private static func render(active: Bool) -> NSImage {
        let size = NSSize(width: 18, height: 18)
        let image = NSImage(size: size, flipped: false) { _ in
            let alpha: CGFloat = active ? 1.0 : 0.40
            let strokeColor = NSColor.black.withAlphaComponent(alpha)
            strokeColor.setStroke()
            strokeColor.setFill()

            // Outer sculpted keycap silhouette (matches anodized squircle + keycap base)
            let outer = NSBezierPath(roundedRect: NSRect(x: 1.6, y: 1.8, width: 14.8, height: 14.4), xRadius: 3.8, yRadius: 3.8)
            outer.lineWidth = 1.45
            outer.stroke()

            // Elevated top keycap face
            let face = NSBezierPath(roundedRect: NSRect(x: 3.6, y: 4.6, width: 10.8, height: 9.8), xRadius: 2.3, yRadius: 2.3)
            if active {
                NSColor.black.withAlphaComponent(0.95).setFill()
                face.fill()
            } else {
                face.lineWidth = 1.1
                face.stroke()
            }

            // Signature 4-point Thockstar sparkle punched out of the keycap face
            let cx: CGFloat = 9.0
            let cy: CGFloat = 9.5
            let rOuter: CGFloat = 3.6
            let rInner: CGFloat = 1.15
            let star = NSBezierPath()
            for i in 0..<8 {
                let angle = CGFloat(i) * (.pi / 4.0) - (.pi / 2.0)
                let r = (i % 2 == 0) ? rOuter : rInner
                let pt = NSPoint(x: cx + cos(angle) * r, y: cy + sin(angle) * r)
                if i == 0 { star.move(to: pt) } else { star.line(to: pt) }
            }
            star.close()

            if active {
                NSGraphicsContext.current?.compositingOperation = .destinationOut
                NSColor.black.setFill()
                star.fill()
            } else {
                strokeColor.setFill()
                star.fill()
            }

            return true
        }
        image.isTemplate = true
        return image
    }
}
