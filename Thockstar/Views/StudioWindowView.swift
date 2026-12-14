import AppKit
import SwiftUI
import UniformTypeIdentifiers

enum StudioTab: String, CaseIterable, Identifiable {
    case playground = "Playground"
    case feel = "Feel & Acoustics"
    case engine = "Engine & Bench"

    var id: String { rawValue }

    var icon: String {
        switch self {
        case .playground: return "keyboard"
        case .feel: return "waveform.badge.magnifyingglass"
        case .engine: return "cpu"
        }
    }
}

struct StudioWindowView: View {
    @EnvironmentObject var appState: AppState
    @State private var selectedTab: StudioTab = .playground
    @State private var isDropTargeted = false
    @State private var showURLPopover = false
    @State private var urlInput: String = ""
    @State private var hoveredPackID: String?
    @State private var keyDownMonitor: Any?

    var body: some View {
        ZStack {
            TactileTheme.canvasBg.ignoresSafeArea()

            VStack(spacing: 0) {
                headerBar
                Divider().overlay(Color.white.opacity(0.07))

                ZStack(alignment: .topLeading) {
                    switch selectedTab {
                    case .playground:
                        playgroundTab
                    case .feel:
                        feelTab
                    case .engine:
                        engineTab
                    }
                }
                .padding(18)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
        }
        .frame(width: 820, height: 655)
        .preferredColorScheme(.dark)
        .onAppear {
            // Show Thockstar in the Dock while Studio is open
            NSApp.setActivationPolicy(.regular)
            NSApp.activate(ignoringOtherApps: true)
            appState.setKeyVisualizerActive(selectedTab == .playground)
            installBeepFreeKeyMonitor()
        }
        .onDisappear {
            removeBeepFreeKeyMonitor()
            appState.setKeyVisualizerActive(false)
            // Return cleanly to menu-bar-only when Studio closes
            DispatchQueue.main.async {
                let hasOtherVisibleWindows = NSApp.windows.contains {
                    $0.isVisible && $0.title == "Thockstar Studio"
                }
                if !hasOtherVisibleWindows {
                    NSApp.setActivationPolicy(.accessory)
                }
            }
        }
        .onChange(of: selectedTab) { _, newTab in
            appState.setKeyVisualizerActive(newTab == .playground)
        }
        .onDrop(of: [.fileURL], isTargeted: $isDropTargeted) { providers in
            for provider in providers {
                _ = provider.loadObject(ofClass: URL.self) { url, _ in
                    if let url {
                        Task { @MainActor in
                            appState.importSoundpack(url: url)
                        }
                    }
                }
            }
            return true
        }
        .overlay {
            if isDropTargeted {
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .strokeBorder(TactileTheme.mint, style: StrokeStyle(lineWidth: 2.5, dash: [8, 5]))
                    .background(TactileTheme.mint.opacity(0.08))
                    .overlay(
                        Label("Drop Mechvibes .zip or Soundpack Folder", systemImage: "square.and.arrow.down.fill")
                            .font(.headline)
                            .foregroundStyle(TactileTheme.mint)
                    )
                    .padding(12)
            }
        }
    }

    // MARK: - Suppress macOS NSBeep() when typing on Studio window

    private func installBeepFreeKeyMonitor() {
        guard keyDownMonitor == nil else { return }
        keyDownMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            // Allow Cmd shortcuts (Cmd+Q, Cmd+W, Cmd+V, etc.)
            if event.modifierFlags.contains(.command) {
                return event
            }
            // Allow normal typing when a TextField / NSTextView is focused (e.g. URL import box)
            if let responder = NSApp.keyWindow?.firstResponder, responder is NSTextView {
                return event
            }
            // Swallow keyDown so AppKit doesn't call NSBeep() while auditioning keys!
            return nil
        }
    }

    private func removeBeepFreeKeyMonitor() {
        if let monitor = keyDownMonitor {
            NSEvent.removeMonitor(monitor)
            keyDownMonitor = nil
        }
    }

    // MARK: - Pixel-Locked Header (zero reflow across tabs!)

    private var headerBar: some View {
        ZStack {
            // Left: Brand + Right: Master Toggle
            HStack {
                HStack(spacing: 10) {
                    ZStack {
                        RoundedRectangle(cornerRadius: 9, style: .continuous)
                            .fill(TactileTheme.coralEdge)
                            .frame(width: 30, height: 30)
                            .offset(y: 2)
                        RoundedRectangle(cornerRadius: 9, style: .continuous)
                            .fill(TactileTheme.coral)
                            .frame(width: 30, height: 30)
                            .overlay(
                                Image(systemName: "sparkle")
                                    .font(.system(size: 13, weight: .black))
                                    .foregroundStyle(.white)
                            )
                    }
                    VStack(alignment: .leading, spacing: 1) {
                        Text("THOCKSTAR")
                            .font(.system(size: 14, weight: .black, design: .rounded))
                            .tracking(1.1)
                        Text("Swift + Rust AArch64 Core")
                            .font(.system(size: 10, weight: .medium))
                            .foregroundStyle(.white.opacity(0.48))
                    }
                }
                .fixedSize()

                Spacer()

                Toggle("", isOn: $appState.enabled)
                    .toggleStyle(.switch)
                    .tint(TactileTheme.mint)
                    .labelsHidden()
                    .fixedSize()
            }

            // Center: Fixed-size single-line segmented tab switcher (full pill clickable!)
            HStack(spacing: 4) {
                ForEach(StudioTab.allCases) { tab in
                    Button {
                        selectedTab = tab
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: tab.icon)
                                .font(.system(size: 11, weight: .semibold))
                            Text(tab.rawValue)
                                .font(.system(size: 11.5, weight: .semibold, design: .rounded))
                                .lineLimit(1)
                                .fixedSize(horizontal: true, vertical: false)
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(
                            selectedTab == tab ? Color.white.opacity(0.14) : Color.clear,
                            in: RoundedRectangle(cornerRadius: 8, style: .continuous)
                        )
                        .foregroundStyle(selectedTab == tab ? Color.white : Color.white.opacity(0.72))
                        .contentShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(3)
            .background(Color.black.opacity(0.32), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            .fixedSize()
        }
        .padding(.horizontal, 20)
        .frame(height: 58)
    }

    // MARK: - Tab 1: Interactive Playground & Soundpacks

    private var playgroundTab: some View {
        VStack(spacing: 14) {
            if !appState.hasAccessibilityPermission {
                HStack {
                    Label("Grant Accessibility permission so Thockstar hears your global keystrokes & clicks.", systemImage: "exclamationmark.triangle.fill")
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.orange)
                    Spacer()
                    Button("Grant Access") {
                        appState.openAccessibilitySettings()
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(.orange)
                    .controlSize(.small)
                }
                .padding(10)
                .background(Color.orange.opacity(0.12), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            }

            // Interactive 4-Row 65% Tactile Keyboard + Mouse Deck (isolated observer!)
            InteractiveHardwareDeckView(
                liveInput: appState.liveInput,
                onKeyPress: { appState.auditionKey($0, isDown: true) },
                onKeyRelease: { appState.auditionKey($0, isDown: false) },
                onMousePress: { appState.auditionMouse($0, isDown: true) },
                onMouseRelease: { appState.auditionMouse($0, isDown: false) }
            )
            .padding(.horizontal, 16)
            .padding(.vertical, 14)
            .frame(maxWidth: .infinity)
            .background(TactileTheme.surfaceBg, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .strokeBorder(TactileTheme.cardBorder, lineWidth: 1)
            )

            // Soundpack Browsers (Keyboard + Mouse side by side)
            HStack(alignment: .top, spacing: 14) {
                soundpackColumn(
                    title: "Keyboard Soundpacks",
                    icon: "keyboard",
                    packs: appState.keyboardPacks,
                    selectedID: appState.selectedKeyboardPackID,
                    packInfo: appState.activeKeyboardPackInfo,
                    accent: TactileTheme.coral,
                    onSelect: { appState.selectKeyboardPack($0) }
                )

                soundpackColumn(
                    title: "Mouse Soundpacks",
                    icon: "computermouse",
                    packs: appState.mousePacks,
                    selectedID: appState.selectedMousePackID,
                    packInfo: appState.activeMousePackInfo,
                    accent: TactileTheme.cobalt,
                    onSelect: { appState.selectMousePack($0) }
                )
            }

            // Import Footer Bar: Status + Import URL Popover + Import .zip
            HStack(spacing: 8) {
                if let msg = appState.importStatusMessage {
                    Text(msg)
                        .font(.caption)
                        .foregroundStyle(msg.contains("failed") || msg.contains("Could not") ? .orange : TactileTheme.mint)
                        .lineLimit(1)
                } else {
                    Text("Drop any Mechvibes .zip or folder here, or right-click a pack to delete.")
                        .font(.caption)
                        .foregroundStyle(.white.opacity(0.45))
                }

                Spacer()

                Button {
                    showURLPopover = true
                } label: {
                    if appState.isImportingURL {
                        ProgressView().controlSize(.small)
                    } else {
                        Label("Import URL…", systemImage: "link.badge.plus")
                            .font(.caption.weight(.semibold))
                    }
                }
                .buttonStyle(.borderedProminent)
                .tint(TactileTheme.mint)
                .controlSize(.small)
                .disabled(appState.isImportingURL)
                .popover(isPresented: $showURLPopover, arrowEdge: .top) {
                    VStack(alignment: .leading, spacing: 10) {
                        Text("Import from Mechvibes URL")
                            .font(.caption.weight(.bold))
                        TextField("https://mechvibes.com/sound-packs/... or mv-id", text: $urlInput)
                            .textFieldStyle(.roundedBorder)
                            .frame(width: 320)
                            .onSubmit { triggerURLImport() }
                        HStack {
                            Text("Accepts mechvibes.com pack URLs, mv-IDs, or .zip links.")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                            Spacer()
                            Button("Download") {
                                triggerURLImport()
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(TactileTheme.mint)
                            .controlSize(.small)
                            .disabled(urlInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        }
                    }
                    .padding(14)
                }

                Button {
                    pickAndImportPack()
                } label: {
                    Label("Import .zip", systemImage: "plus.circle.fill")
                        .font(.caption.weight(.semibold))
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }
        }
    }

    private func triggerURLImport() {
        let trimmed = urlInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        showURLPopover = false
        appState.importSoundpackFromURL(trimmed)
        urlInput = ""
    }

    private func soundpackColumn(
        title: String,
        icon: String,
        packs: [SoundpackDescriptor],
        selectedID: String,
        packInfo: ThockstarPackInfo,
        accent: Color,
        onSelect: @escaping (String) -> Void
    ) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Label(title, systemImage: icon)
                    .font(.system(size: 12.5, weight: .bold, design: .rounded))
                    .foregroundStyle(accent)
                Spacer()
                Text("\(packInfo.unique_samples) var · \(packInfo.memory_bytes / 1024) KB RAM")
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundStyle(.white.opacity(0.45))
            }

            ScrollView {
                LazyVStack(spacing: 5) {
                    ForEach(packs) { pack in
                        let isSelected = pack.id == selectedID
                        let isHovered = hoveredPackID == pack.id
                        HStack(spacing: 10) {
                            Button {
                                onSelect(pack.id)
                            } label: {
                                HStack(spacing: 10) {
                                    Circle()
                                        .fill(isSelected ? accent : Color.white.opacity(0.15))
                                        .frame(width: 8, height: 8)
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(pack.name)
                                            .font(.system(size: 12, weight: isSelected ? .bold : .medium, design: .rounded))
                                            .foregroundStyle(.white)
                                            .lineLimit(1)
                                        Text("\(pack.author) · \(pack.source.rawValue)")
                                            .font(.system(size: 10))
                                            .foregroundStyle(.white.opacity(0.45))
                                            .lineLimit(1)
                                    }
                                    Spacer()
                                }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)

                            if pack.isDeletable && isHovered {
                                Button {
                                    appState.deleteSoundpack(pack)
                                } label: {
                                    Image(systemName: "trash")
                                        .font(.system(size: 11, weight: .semibold))
                                        .foregroundStyle(.white.opacity(0.6))
                                        .padding(4)
                                }
                                .buttonStyle(.plain)
                                .help("Move soundpack to Trash")
                            }
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 7)
                        .background(
                            isSelected ? accent.opacity(0.18) : Color.white.opacity(isHovered ? 0.06 : 0.03),
                            in: RoundedRectangle(cornerRadius: 9, style: .continuous)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 9, style: .continuous)
                                .strokeBorder(isSelected ? accent.opacity(0.6) : Color.clear, lineWidth: 1)
                        )
                        .onHover { hovering in
                            hoveredPackID = hovering ? pack.id : (hoveredPackID == pack.id ? nil : hoveredPackID)
                        }
                        .contextMenu {
                            if pack.isDeletable {
                                Button(role: .destructive) {
                                    appState.deleteSoundpack(pack)
                                } label: {
                                    Label("Move to Trash", systemImage: "trash")
                                }
                            }
                        }
                    }
                }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(TactileTheme.surfaceBg, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .strokeBorder(TactileTheme.cardBorder, lineWidth: 1)
        )
    }

    // MARK: - Tab 2: Feel & Acoustics

    private var feelTab: some View {
        HStack(alignment: .top, spacing: 16) {
            // Left: Randomization & Organic Humanizer
            VStack(alignment: .leading, spacing: 16) {
                Text("ORGANIC HUMANIZER")
                    .font(.system(size: 11, weight: .bold, design: .rounded))
                    .tracking(1.0)
                    .foregroundStyle(TactileTheme.amber)

                VStack(alignment: .leading, spacing: 6) {
                    Text("Sample Randomization")
                        .font(.subheadline.weight(.semibold))
                    Picker("Randomization", selection: $appState.randomMode) {
                        ForEach(RandomizationMode.allCases) { mode in
                            Text(mode.label).tag(mode)
                        }
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    Text(appState.randomMode.subtitle)
                        .font(.caption)
                        .foregroundStyle(.white.opacity(0.55))
                        .fixedSize(horizontal: false, vertical: true)
                }

                sliderRow(
                    title: "Micro-Pitch Variation",
                    valueText: String(format: "±%.1f%%", appState.pitchHumanize * 100),
                    subtitle: "Subtle pitch jitter prevents robotic repetition. Set to 0% for pure AArch64 ASM unit-stride fast path.",
                    value: $appState.pitchHumanize,
                    range: 0.0...0.08
                )

                sliderRow(
                    title: "Velocity / Gain Variation",
                    valueText: String(format: "±%.0f%%", appState.gainHumanize * 100),
                    subtitle: "Natural finger-force variation on every keypress.",
                    value: $appState.gainHumanize,
                    range: 0.0...0.25
                )

                sliderRow(
                    title: "Board Acoustics (Edge & Stabilizers)",
                    valueText: "\(Int(appState.boardAcoustics * 100))%",
                    subtitle: "Gives Space, Enter, Modifiers, edge keys & each letter its own repeatable physical board resonance.",
                    value: $appState.boardAcoustics,
                    range: 0.0...1.0
                )

                sliderRow(
                    title: "Spatial Stereo Key Width",
                    valueText: "\(Int(appState.spatialPan * 100))%",
                    subtitle: "Pans left-hand keys slightly left and right-hand keys slightly right.",
                    value: $appState.spatialPan,
                    range: 0.0...1.0
                )

                Spacer()
            }
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(TactileTheme.surfaceBg, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(TactileTheme.cardBorder))

            // Right: Levels, Release & Hardware Latency
            VStack(alignment: .leading, spacing: 16) {
                Text("LEVELS & HARDWARE")
                    .font(.system(size: 11, weight: .bold, design: .rounded))
                    .tracking(1.0)
                    .foregroundStyle(TactileTheme.mint)

                sliderRow(
                    title: "Master Volume",
                    valueText: "\(Int(appState.masterGain * 100))%",
                    subtitle: "Global output gain (soft-clipped via NEON Padé tanh).",
                    value: $appState.masterGain,
                    range: 0.0...1.5
                )

                Toggle("Play Key-Up (Release) Sounds", isOn: $appState.keyUpEnabled)
                Toggle("Play Mouse-Up (Release) Sounds", isOn: $appState.mouseUpEnabled)
                Toggle("Auto-Trim Leading & Trailing Silence", isOn: $appState.trimLeadingSilence)
                Toggle("Auto-Split Press / Release", isOn: $appState.autoSplitReleases)
                Text("Splits single-clip Mechvibes recordings at the quiet valley between bottom-out and top-out for real key-up sounds.")
                    .font(.caption2)
                    .foregroundStyle(.white.opacity(0.45))
                    .fixedSize(horizontal: false, vertical: true)

                Divider().overlay(Color.white.opacity(0.08))

                VStack(alignment: .leading, spacing: 6) {
                    Text("CoreAudio Buffer Size")
                        .font(.subheadline.weight(.semibold))
                    Picker("Buffer", selection: $appState.preferredBufferFrames) {
                        Text("64f (1.3 ms)").tag(UInt32(64))
                        Text("128f (2.7 ms)").tag(UInt32(128))
                        Text("256f (5.3 ms)").tag(UInt32(256))
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                }

                Toggle("Idle Auto-Sleep CoreAudio (1.5s)", isOn: $appState.autoSleepEnabled)
                Text("Stops CoreAudio HAL after 1.5s of silence (0.00% idle CPU) and wakes on next keypress.")
                    .font(.caption2)
                    .foregroundStyle(.white.opacity(0.45))
                    .fixedSize(horizontal: false, vertical: true)

                Toggle("Launch Thockstar at Login", isOn: $appState.launchAtLogin)

                Spacer()
            }
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(TactileTheme.surfaceBg, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(TactileTheme.cardBorder))
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func sliderRow(
        title: String,
        valueText: String,
        subtitle: String,
        value: Binding<Double>,
        range: ClosedRange<Double>
    ) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(title).font(.subheadline.weight(.semibold))
                Spacer()
                Text(valueText)
                    .font(.caption.monospacedDigit().weight(.bold))
                    .foregroundStyle(TactileTheme.mint)
            }
            Slider(value: value, in: range)
                .tint(TactileTheme.coral)
            Text(subtitle)
                .font(.caption2)
                .foregroundStyle(.white.opacity(0.48))
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    // MARK: - Tab 3: Engine Telemetry & SIMD/ASM Benchmarks

    private var engineTab: some View {
        VStack(spacing: 14) {
            EngineTelemetryCardsView(
                liveTelemetry: appState.liveTelemetry,
                outputDevice: appState.outputDevice
            )
            .onAppear { appState.beginTelemetryPolling() }
            .onDisappear { appState.endTelemetryPolling() }

            VStack(alignment: .leading, spacing: 14) {
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("RUST MIXER KERNEL & APPLE SILICON BENCHMARK")
                            .font(.system(size: 11, weight: .bold, design: .rounded))
                            .tracking(1.0)
                            .foregroundStyle(TactileTheme.coral)
                        Text("Live-switch the real-time mixing kernel or benchmark 12,000 iterations of 8 polyphonic voices.")
                            .font(.caption)
                            .foregroundStyle(.white.opacity(0.55))
                    }
                    Spacer()
                    TactilePushButton(
                        title: appState.isBenchmarkRunning ? "Benchmarking…" : "Run Benchmark",
                        systemImage: "speedometer",
                        faceColor: TactileTheme.mint,
                        edgeColor: TactileTheme.mintEdge,
                        compact: true
                    ) {
                        appState.runBenchmark()
                    }
                    .frame(width: 155)
                }

                Picker("Active Kernel", selection: $appState.mixerKernel) {
                    ForEach(MixerKernelOption.allCases) { k in
                        Text(k.label).tag(k)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()

                if let b = appState.benchResult {
                    let maxNs = max(b.scalar_ns_per_buf, b.autovec_ns_per_buf, b.neon_ns_per_buf, b.asm_ns_per_buf, 1.0)
                    let budgetNs = (Double(b.frames_per_buf) / (appState.outputDevice?.sampleRate ?? 48_000.0)) * 1_000_000_000.0

                    VStack(spacing: 9) {
                        benchBar("Scalar Rust", ns: b.scalar_ns_per_buf, maxNs: maxNs, color: .gray)
                        benchBar("Auto-Vec 8x", ns: b.autovec_ns_per_buf, maxNs: maxNs, color: TactileTheme.amber)
                        benchBar("NEON Intrinsics (16x)", ns: b.neon_ns_per_buf, maxNs: maxNs, color: TactileTheme.cobalt)
                        benchBar("AArch64 Inline ASM", ns: b.asm_ns_per_buf, maxNs: maxNs, color: TactileTheme.mint)

                        Divider().overlay(Color.white.opacity(0.08))

                        HStack {
                            Text(String(format: "Idle render: %.1f ns/buf (%.4f%% of audio budget)", b.idle_ns_per_buf, (b.idle_ns_per_buf / budgetNs) * 100.0))
                            Spacer()
                            Text(String(format: "Full 8-voice + tanh + st2: %.1f ns/buf (%.3f%% CPU)", b.full_render_ns_per_buf, (b.full_render_ns_per_buf / budgetNs) * 100.0))
                        }
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(.white.opacity(0.75))
                    }
                    .padding(.top, 4)
                } else {
                    Text("Click \"Run Benchmark\" to measure Scalar vs Auto-Vec vs NEON vs AArch64 Inline ASM directly on this CPU.")
                        .font(.caption)
                        .foregroundStyle(.white.opacity(0.45))
                        .frame(maxWidth: .infinity, minHeight: 110)
                }

                Spacer()

                HStack {
                    EngineTriggerCounterView(liveTelemetry: appState.liveTelemetry)
                    Spacer()
                    Button("Reset Counters") {
                        appState.resetTelemetry()
                    }
                    .controlSize(.small)
                }
            }
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(TactileTheme.surfaceBg, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(TactileTheme.cardBorder))
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func metricCard(label: String, value: String, sub: String, accent: Color) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label)
                .font(.system(size: 9.5, weight: .bold, design: .rounded))
                .tracking(0.8)
                .foregroundStyle(accent)
            Text(value)
                .font(.system(size: 18, weight: .black, design: .monospaced))
                .foregroundStyle(.white)
            Text(sub)
                .font(.system(size: 10))
                .foregroundStyle(.white.opacity(0.5))
                .lineLimit(1)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(TactileTheme.surfaceBg, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(TactileTheme.cardBorder))
    }

    private func benchBar(_ name: String, ns: Double, maxNs: Double, color: Color) -> some View {
        HStack(spacing: 10) {
            Text(name)
                .font(.system(size: 11.5, weight: .semibold))
                .frame(width: 155, alignment: .leading)
            GeometryReader { geo in
                let ratio = CGFloat(min(max(ns / maxNs, 0.04), 1.0))
                ZStack(alignment: .leading) {
                    RoundedRectangle(cornerRadius: 5, style: .continuous)
                        .fill(Color.white.opacity(0.06))
                    RoundedRectangle(cornerRadius: 5, style: .continuous)
                        .fill(color)
                        .frame(width: geo.size.width * ratio)
                }
            }
            .frame(height: 14)
            Text(String(format: "%.1f ns", ns))
                .font(.system(size: 11.5, weight: .bold, design: .monospaced))
                .frame(width: 78, alignment: .trailing)
        }
    }

    private func pickAndImportPack() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = true
        panel.allowedContentTypes = [.zip, .folder]
        panel.message = "Select Mechvibes .zip soundpack(s) or folder(s) to import"
        if panel.runModal() == .OK {
            for url in panel.urls {
                appState.importSoundpack(url: url)
            }
        }
    }
}

// MARK: - Isolated High-Frequency Observer Subviews (Zero Parent Invalidation!)

private struct InteractiveHardwareDeckView: View {
    @ObservedObject var liveInput: LiveInputVisualState
    let onKeyPress: (UInt16) -> Void
    let onKeyRelease: (UInt16) -> Void
    let onMousePress: (UInt8) -> Void
    let onMouseRelease: (UInt8) -> Void

    private let kW: CGFloat = 39
    private let kH: CGFloat = 32
    private let gap: CGFloat = 5

    var body: some View {
        HStack(alignment: .center, spacing: 18) {
            VStack(spacing: 5) {
                HStack(spacing: gap) {
                    let row1: [(String, UInt16)] = [
                        ("Q", 0x0C), ("W", 0x0D), ("E", 0x0E), ("R", 0x0F), ("T", 0x11),
                        ("Y", 0x10), ("U", 0x20), ("I", 0x22), ("O", 0x1F), ("P", 0x23)
                    ]
                    ForEach(row1, id: \.1) { label, code in
                        TactileKeycapView(
                            label: label, cgKeyCode: code, width: kW, height: kH,
                            externalPressed: liveInput.pressedKeys.contains(code),
                            onPress: onKeyPress, onRelease: onKeyRelease
                        )
                        .equatable()
                    }
                    TactileKeycapView(
                        label: "⌫", cgKeyCode: 0x33, width: 64, height: kH,
                        faceColor: TactileTheme.keyModFace, edgeColor: TactileTheme.keyModEdge,
                        externalPressed: liveInput.pressedKeys.contains(0x33),
                        onPress: onKeyPress, onRelease: onKeyRelease
                    )
                    .equatable()
                }

                HStack(spacing: gap) {
                    let row2: [(String, UInt16)] = [
                        ("A", 0x00), ("S", 0x01), ("D", 0x02), ("F", 0x03), ("G", 0x05),
                        ("H", 0x04), ("J", 0x26), ("K", 0x28), ("L", 0x25), (";", 0x29)
                    ]
                    ForEach(row2, id: \.1) { label, code in
                        TactileKeycapView(
                            label: label, cgKeyCode: code, width: kW, height: kH,
                            externalPressed: liveInput.pressedKeys.contains(code),
                            onPress: onKeyPress, onRelease: onKeyRelease
                        )
                        .equatable()
                    }
                    TactileKeycapView(
                        label: "RETURN", cgKeyCode: 0x24, width: 64, height: kH,
                        faceColor: TactileTheme.keyAccentFace, edgeColor: TactileTheme.keyAccentEdge,
                        externalPressed: liveInput.pressedKeys.contains(0x24),
                        onPress: onKeyPress, onRelease: onKeyRelease
                    )
                    .equatable()
                }

                HStack(spacing: gap) {
                    TactileKeycapView(
                        label: "⇧", cgKeyCode: 0x38, width: 52, height: kH,
                        faceColor: TactileTheme.keyModFace, edgeColor: TactileTheme.keyModEdge,
                        externalPressed: liveInput.pressedKeys.contains(0x38),
                        onPress: onKeyPress, onRelease: onKeyRelease
                    )
                    .equatable()
                    let row3: [(String, UInt16)] = [
                        ("Z", 0x06), ("X", 0x07), ("C", 0x08), ("V", 0x09), ("B", 0x0B),
                        ("N", 0x2D), ("M", 0x2E), (",", 0x2B), (".", 0x2F), ("/", 0x2C)
                    ]
                    ForEach(row3, id: \.1) { label, code in
                        TactileKeycapView(
                            label: label, cgKeyCode: code, width: kW, height: kH,
                            externalPressed: liveInput.pressedKeys.contains(code),
                            onPress: onKeyPress, onRelease: onKeyRelease
                        )
                        .equatable()
                    }
                    TactileKeycapView(
                        label: "↑", cgKeyCode: 0x7E, width: 46, height: kH,
                        faceColor: TactileTheme.keyModFace, edgeColor: TactileTheme.keyModEdge,
                        externalPressed: liveInput.pressedKeys.contains(0x7E),
                        onPress: onKeyPress, onRelease: onKeyRelease
                    )
                    .equatable()
                }

                HStack(spacing: gap) {
                    TactileKeycapView(
                        label: "⌃", cgKeyCode: 0x3B, width: 44, height: kH,
                        faceColor: TactileTheme.keyModFace, edgeColor: TactileTheme.keyModEdge,
                        externalPressed: liveInput.pressedKeys.contains(0x3B),
                        onPress: onKeyPress, onRelease: onKeyRelease
                    )
                    .equatable()
                    TactileKeycapView(
                        label: "⌥", cgKeyCode: 0x3A, width: 44, height: kH,
                        faceColor: TactileTheme.keyModFace, edgeColor: TactileTheme.keyModEdge,
                        externalPressed: liveInput.pressedKeys.contains(0x3A),
                        onPress: onKeyPress, onRelease: onKeyRelease
                    )
                    .equatable()
                    TactileKeycapView(
                        label: "⌘", cgKeyCode: 0x37, width: 52, height: kH,
                        faceColor: TactileTheme.keyModFace, edgeColor: TactileTheme.keyModEdge,
                        externalPressed: liveInput.pressedKeys.contains(0x37),
                        onPress: onKeyPress, onRelease: onKeyRelease
                    )
                    .equatable()
                    TactileKeycapView(
                        label: "SPACE", cgKeyCode: 0x31, width: 220, height: kH,
                        faceColor: TactileTheme.keyFace, edgeColor: TactileTheme.keyEdge,
                        externalPressed: liveInput.pressedKeys.contains(0x31),
                        onPress: onKeyPress, onRelease: onKeyRelease
                    )
                    .equatable()
                    TactileKeycapView(
                        label: "←", cgKeyCode: 0x7B, width: 42, height: kH,
                        faceColor: TactileTheme.keyModFace, edgeColor: TactileTheme.keyModEdge,
                        externalPressed: liveInput.pressedKeys.contains(0x7B),
                        onPress: onKeyPress, onRelease: onKeyRelease
                    )
                    .equatable()
                    TactileKeycapView(
                        label: "↓", cgKeyCode: 0x7D, width: 42, height: kH,
                        faceColor: TactileTheme.keyModFace, edgeColor: TactileTheme.keyModEdge,
                        externalPressed: liveInput.pressedKeys.contains(0x7D),
                        onPress: onKeyPress, onRelease: onKeyRelease
                    )
                    .equatable()
                    TactileKeycapView(
                        label: "→", cgKeyCode: 0x7C, width: 42, height: kH,
                        faceColor: TactileTheme.keyModFace, edgeColor: TactileTheme.keyModEdge,
                        externalPressed: liveInput.pressedKeys.contains(0x7C),
                        onPress: onKeyPress, onRelease: onKeyRelease
                    )
                    .equatable()
                }
            }

            TactileMouseWidget(
                pressedButtons: liveInput.pressedMouseButtons,
                onPress: onMousePress,
                onRelease: onMouseRelease
            )
        }
    }
}

private struct EngineTelemetryCardsView: View {
    @ObservedObject var liveTelemetry: LiveTelemetryState
    let outputDevice: AudioOutputDeviceInfo?

    var body: some View {
        let t = liveTelemetry.telemetry
        HStack(spacing: 10) {
            card(
                label: "HARDWARE BUF",
                value: String(format: "%.2f ms", outputDevice?.bufferLatencyMs ?? 0),
                sub: "\(outputDevice?.bufferFrames ?? 0) frames @ \(Int((outputDevice?.sampleRate ?? 48000) / 1000))kHz",
                accent: TactileTheme.mint
            )
            card(
                label: "TRIGGER → AUDIO",
                value: "\(t.avg_trigger_latency_us) µs",
                sub: "Last: \(t.last_trigger_latency_us) µs",
                accent: TactileTheme.cobalt
            )
            card(
                label: "ACTIVE RENDER",
                value: "\(t.avg_active_render_ns) ns",
                sub: "Max: \(t.max_active_render_ns) ns",
                accent: TactileTheme.coral
            )
            card(
                label: "IDLE RENDER",
                value: "\(t.avg_idle_render_ns) ns",
                sub: "Voices: \(t.active_voices) / peak \(t.peak_voices)",
                accent: TactileTheme.amber
            )
        }
    }

    private func card(label: String, value: String, sub: String, accent: Color) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label)
                .font(.system(size: 9.5, weight: .bold, design: .rounded))
                .tracking(0.8)
                .foregroundStyle(accent)
            Text(value)
                .font(.system(size: 18, weight: .black, design: .monospaced))
                .foregroundStyle(.white)
            Text(sub)
                .font(.system(size: 10))
                .foregroundStyle(.white.opacity(0.5))
                .lineLimit(1)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(TactileTheme.surfaceBg, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(TactileTheme.cardBorder))
    }
}

private struct EngineTriggerCounterView: View {
    @ObservedObject var liveTelemetry: LiveTelemetryState

    var body: some View {
        let t = liveTelemetry.telemetry
        Text("Triggers: \(t.total_key_triggers) keys · \(t.total_mouse_triggers) clicks")
            .font(.caption.monospacedDigit())
            .foregroundStyle(.white.opacity(0.5))
    }
}
