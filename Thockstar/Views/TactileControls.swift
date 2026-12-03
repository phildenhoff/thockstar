import SwiftUI

/// Palette & tactile 3D button/keycap primitives inspired by buttons.joshwcomeau.com.
enum TactileTheme {
    static let canvasBg = Color(red: 0.08, green: 0.085, blue: 0.105)
    static let surfaceBg = Color(red: 0.12, green: 0.128, blue: 0.155)
    static let cardBorder = Color.white.opacity(0.08)

    // Warm tactile accents
    static let coral = Color(red: 0.96, green: 0.34, blue: 0.42)
    static let coralEdge = Color(red: 0.64, green: 0.14, blue: 0.23)

    static let amber = Color(red: 0.98, green: 0.68, blue: 0.22)
    static let amberEdge = Color(red: 0.66, green: 0.40, blue: 0.08)

    static let mint = Color(red: 0.22, green: 0.84, blue: 0.66)
    static let mintEdge = Color(red: 0.09, green: 0.52, blue: 0.40)

    static let cobalt = Color(red: 0.36, green: 0.56, blue: 0.98)
    static let cobaltEdge = Color(red: 0.18, green: 0.31, blue: 0.68)

    // Sculpted PBT keycap colors
    static let keyFace = Color(red: 0.21, green: 0.225, blue: 0.27)
    static let keyEdge = Color(red: 0.11, green: 0.12, blue: 0.155)
    static let keyAccentFace = Color(red: 0.95, green: 0.36, blue: 0.43)
    static let keyAccentEdge = Color(red: 0.62, green: 0.15, blue: 0.23)
    static let keyModFace = Color(red: 0.16, green: 0.175, blue: 0.215)
    static let keyModEdge = Color(red: 0.085, green: 0.092, blue: 0.12)
}

/// Tactile 3D pushable button (Josh W. Comeau pushable style: shadow + edge + lifted front face).
struct TactilePushButton: View {
    let title: String
    var systemImage: String? = nil
    var faceColor: Color = TactileTheme.coral
    var edgeColor: Color = TactileTheme.coralEdge
    var compact: Bool = false
    let action: () -> Void

    @State private var isPressed = false

    var body: some View {
        let depth: CGFloat = compact ? 3.5 : 5.0
        let lift: CGFloat = isPressed ? 1.0 : depth

        ZStack(alignment: .bottom) {
            // Soft contact shadow
            RoundedRectangle(cornerRadius: compact ? 8 : 11, style: .continuous)
                .fill(Color.black.opacity(0.42))
                .offset(y: 2.5)
                .blur(radius: isPressed ? 1.5 : 3.5)

            // 3D Extruded skirt/edge
            RoundedRectangle(cornerRadius: compact ? 8 : 11, style: .continuous)
                .fill(
                    LinearGradient(
                        colors: [edgeColor.opacity(0.95), edgeColor],
                        startPoint: .leading,
                        endPoint: .trailing
                    )
                )

            // Lifted front face
            HStack(spacing: 6) {
                if let systemImage {
                    Image(systemName: systemImage)
                        .font(compact ? .caption.weight(.bold) : .callout.weight(.bold))
                }
                Text(title)
                    .font(compact ? .caption.weight(.bold) : .callout.weight(.bold))
            }
            .foregroundStyle(.white)
            .padding(.horizontal, compact ? 11 : 16)
            .padding(.vertical, compact ? 6 : 9)
            .frame(maxWidth: .infinity)
            .background(
                ZStack {
                    RoundedRectangle(cornerRadius: compact ? 8 : 11, style: .continuous)
                        .fill(faceColor)
                    RoundedRectangle(cornerRadius: compact ? 8 : 11, style: .continuous)
                        .strokeBorder(
                            LinearGradient(
                                colors: [Color.white.opacity(0.35), Color.white.opacity(0.05)],
                                startPoint: .top,
                                endPoint: .bottom
                            ),
                            lineWidth: 1
                        )
                }
            )
            .offset(y: -lift)
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.top, depth)
        .animation(.spring(response: 0.14, dampingFraction: 0.65), value: isPressed)
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { _ in
                    if !isPressed { isPressed = true }
                }
                .onEnded { _ in
                    isPressed = false
                    action()
                }
        )
    }
}

/// Sculpted 3D mechanical keycap that responds to BOTH real hardware typing AND mouse clicks!
struct TactileKeycapView: View {
    let label: String
    let cgKeyCode: UInt16
    var width: CGFloat = 42
    var height: CGFloat = 40
    var faceColor: Color = TactileTheme.keyFace
    var edgeColor: Color = TactileTheme.keyEdge
    var externalPressed: Bool = false
    let onPress: (UInt16) -> Void
    let onRelease: (UInt16) -> Void

    @State private var localPressed = false

    private var isDown: Bool { externalPressed || localPressed }

    var body: some View {
        let depth: CGFloat = 5.0
        let lift: CGFloat = isDown ? 1.0 : depth

        ZStack(alignment: .bottom) {
            // Housing socket shadow
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(Color.black.opacity(0.5))
                .frame(width: width, height: height)
                .offset(y: 1.5)

            // Keycap skirt
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(edgeColor)
                .frame(width: width, height: height)

            // Sculpted PBT top face
            ZStack {
                RoundedRectangle(cornerRadius: 7.5, style: .continuous)
                    .fill(
                        LinearGradient(
                            colors: [
                                isDown ? faceColor.opacity(0.92) : faceColor.opacity(1.0),
                                faceColor.opacity(0.84)
                            ],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    )

                // Subtle dish concavity highlight
                RoundedRectangle(cornerRadius: 5.5, style: .continuous)
                    .fill(
                        LinearGradient(
                            colors: [Color.black.opacity(0.14), Color.white.opacity(0.06)],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    )
                    .padding(4)

                RoundedRectangle(cornerRadius: 7.5, style: .continuous)
                    .strokeBorder(
                        LinearGradient(
                            colors: [
                                isDown ? TactileTheme.mint.opacity(0.75) : Color.white.opacity(0.22),
                                Color.white.opacity(0.03)
                            ],
                            startPoint: .top,
                            endPoint: .bottom
                        ),
                        lineWidth: isDown ? 1.4 : 1.0
                    )

                Text(label)
                    .font(.system(size: label.count > 2 ? 10 : 12.5, weight: .semibold, design: .rounded))
                    .foregroundStyle(isDown ? Color.white : Color.white.opacity(0.88))
            }
            .frame(width: width, height: height)
            .offset(y: -lift)
        }
        .frame(width: width, height: height + depth, alignment: .bottom)
        .animation(.spring(response: 0.11, dampingFraction: 0.62), value: isDown)
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { _ in
                    if !localPressed {
                        localPressed = true
                        onPress(cgKeyCode)
                    }
                }
                .onEnded { _ in
                    if localPressed {
                        localPressed = false
                        onRelease(cgKeyCode)
                    }
                }
        )
    }
}

/// Interactive tactile 3D mouse widget for auditioning & visualizing Left / Right / Middle clicks.
struct TactileMouseWidget: View {
    let pressedButtons: Set<UInt8>
    let onPress: (UInt8) -> Void
    let onRelease: (UInt8) -> Void

    @State private var localLeft = false
    @State private var localRight = false

    private var leftDown: Bool { localLeft || pressedButtons.contains(0) }
    private var rightDown: Bool { localRight || pressedButtons.contains(1) }

    var body: some View {
        VStack(spacing: 5) {
            HStack(spacing: 4) {
                // Left Mouse Button
                mouseHalf(label: "L", isDown: leftDown, accent: TactileTheme.cobalt)
                    .gesture(
                        DragGesture(minimumDistance: 0)
                            .onChanged { _ in
                                if !localLeft { localLeft = true; onPress(0) }
                            }
                            .onEnded { _ in
                                if localLeft { localLeft = false; onRelease(0) }
                            }
                    )

                // Right Mouse Button
                mouseHalf(label: "R", isDown: rightDown, accent: TactileTheme.amber)
                    .gesture(
                        DragGesture(minimumDistance: 0)
                            .onChanged { _ in
                                if !localRight { localRight = true; onPress(1) }
                            }
                            .onEnded { _ in
                                if localRight { localRight = false; onRelease(1) }
                            }
                    )
            }
            // Palm rest shell
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(
                    LinearGradient(
                        colors: [TactileTheme.keyFace, TactileTheme.keyModFace],
                        startPoint: .top,
                        endPoint: .bottom
                    )
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .strokeBorder(Color.white.opacity(0.1), lineWidth: 1)
                )
                .frame(width: 82, height: 52)
                .overlay(
                    Text("MOUSE")
                        .font(.system(size: 8.5, weight: .bold, design: .rounded))
                        .tracking(1.2)
                        .foregroundStyle(.white.opacity(0.35))
                )
        }
        .padding(10)
        .background(Color.black.opacity(0.28), in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 18, style: .continuous)
                .strokeBorder(Color.white.opacity(0.06), lineWidth: 1)
        )
    }

    private func mouseHalf(label: String, isDown: Bool, accent: Color) -> some View {
        ZStack(alignment: .bottom) {
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(TactileTheme.keyEdge)
                .frame(width: 39, height: 46)

            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(isDown ? accent : TactileTheme.keyFace)
                .overlay(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .strokeBorder(Color.white.opacity(isDown ? 0.35 : 0.16), lineWidth: 1)
                )
                .overlay(
                    Text(label)
                        .font(.system(size: 11, weight: .bold, design: .rounded))
                        .foregroundStyle(.white.opacity(isDown ? 1 : 0.75))
                )
                .frame(width: 39, height: 46)
                .offset(y: isDown ? -1 : -4.5)
        }
        .frame(width: 39, height: 51, alignment: .bottom)
        .animation(.spring(response: 0.10, dampingFraction: 0.62), value: isDown)
    }
}
