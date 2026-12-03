import SwiftUI

struct MenuBarPopoverView: View {
    @EnvironmentObject var appState: AppState
    @State private var idleNs: UInt64 = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            // Header + Master Toggle
            HStack(alignment: .center) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Thockstar")
                        .font(.system(.headline, design: .rounded).weight(.bold))
                    HStack(spacing: 5) {
                        Circle()
                            .fill(statusColor)
                            .frame(width: 6.5, height: 6.5)
                        Text(statusSubtitle)
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .truncationMode(.tail)
                    }
                }
                Spacer(minLength: 8)
                Toggle("", isOn: $appState.enabled)
                    .toggleStyle(.switch)
                    .controlSize(.small)
                    .labelsHidden()
            }

            // Accessibility Permission Prompt if not yet granted
            if !appState.hasAccessibilityPermission {
                VStack(alignment: .leading, spacing: 6) {
                    Label("Accessibility needed for global typing", systemImage: "lock.shield")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.orange)
                    Button {
                        appState.openAccessibilitySettings()
                    } label: {
                        Text("Grant Permission in System Settings")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.white)
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(TactileTheme.coral)
                    .controlSize(.small)
                }
                .padding(9)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Color.orange.opacity(0.12), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            }

            // Keyboard Section
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Toggle(isOn: $appState.keyboardEnabled) {
                        Label("Keyboard", systemImage: "keyboard")
                            .font(.caption.weight(.semibold))
                    }
                    .toggleStyle(.checkbox)
                    Spacer()
                    Text("\(Int(appState.keyboardGain * 100))%")
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                }

                Picker("Keyboard Pack", selection: Binding(
                    get: { appState.selectedKeyboardPackID },
                    set: { appState.selectKeyboardPack($0) }
                )) {
                    ForEach(appState.keyboardPacks) { pack in
                        Text(pack.name).tag(pack.id)
                    }
                }
                .labelsHidden()
                .controlSize(.small)
                .disabled(!appState.keyboardEnabled)

                Slider(value: $appState.keyboardGain, in: 0.0...1.5)
                    .controlSize(.small)
                    .disabled(!appState.keyboardEnabled)
            }
            .padding(10)
            .background(Color.primary.opacity(0.045), in: RoundedRectangle(cornerRadius: 10, style: .continuous))

            // Mouse Section
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Toggle(isOn: $appState.mouseEnabled) {
                        Label("Mouse Clicks", systemImage: "computermouse")
                            .font(.caption.weight(.semibold))
                    }
                    .toggleStyle(.checkbox)
                    Spacer()
                    Text("\(Int(appState.mouseGain * 100))%")
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                }

                Picker("Mouse Pack", selection: Binding(
                    get: { appState.selectedMousePackID },
                    set: { appState.selectMousePack($0) }
                )) {
                    ForEach(appState.mousePacks) { pack in
                        Text(pack.name).tag(pack.id)
                    }
                }
                .labelsHidden()
                .controlSize(.small)
                .disabled(!appState.mouseEnabled)

                Slider(value: $appState.mouseGain, in: 0.0...1.5)
                    .controlSize(.small)
                    .disabled(!appState.mouseEnabled)
            }
            .padding(10)
            .background(Color.primary.opacity(0.045), in: RoundedRectangle(cornerRadius: 10, style: .continuous))

            // Randomization Mode Picker
            HStack {
                Text("Variation")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.secondary)
                Spacer()
                Picker("Random Mode", selection: $appState.randomMode) {
                    ForEach(RandomizationMode.allCases) { mode in
                        Text(mode.label).tag(mode)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .frame(width: 175)
                .controlSize(.small)
            }

            // Live Performance Strip
            HStack(spacing: 8) {
                let bufMs = appState.outputDevice?.bufferLatencyMs ?? 0
                Label(String(format: "%.1f ms buf", bufMs), systemImage: "bolt.fill")
                    .font(.caption2.monospacedDigit())
                    .foregroundStyle(.mint)
                Spacer()
                Text(idleNs > 0 ? "Idle \(idleNs) ns" : "Zero-CPU Idle")
                    .font(.caption2.monospacedDigit())
                    .foregroundStyle(.secondary)
                Text("·")
                    .foregroundStyle(.tertiary)
                Text(appState.mixerKernel.label)
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .background(Color.primary.opacity(0.035), in: RoundedRectangle(cornerRadius: 7, style: .continuous))

            Divider()

            HStack {
                Button {
                    appState.openStudioWindow()
                } label: {
                    Label("Open Studio", systemImage: "slider.horizontal.3")
                        .font(.caption.weight(.semibold))
                }
                .buttonStyle(.borderedProminent)
                .tint(TactileTheme.coral)
                .controlSize(.small)

                Spacer()

                Button("Quit") {
                    NSApp.terminate(nil)
                }
                .buttonStyle(.plain)
                .font(.caption)
                .foregroundStyle(.secondary)
            }
        }
        .padding(14)
        .frame(width: 295)
        .onAppear {
            idleNs = appState.bridge.telemetry().avg_idle_render_ns
        }
    }

    private var statusColor: Color {
        if !appState.enabled { return .secondary }
        if !appState.hasAccessibilityPermission { return .orange }
        if appState.audioError != nil { return .red }
        return .green
    }

    private var statusSubtitle: String {
        if !appState.enabled { return "Paused" }
        if !appState.hasAccessibilityPermission { return "Waiting for Accessibility…" }
        if let err = appState.audioError { return err }
        if let dev = appState.outputDevice {
            let btTag = dev.isBluetooth ? " · BT" : ""
            return "\(dev.name)\(btTag) · \(Int(dev.sampleRate / 1000))kHz"
        }
        return "Starting CoreAudio…"
    }
}
