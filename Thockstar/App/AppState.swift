import AppKit
import Combine
import Foundation
import ServiceManagement

/// Isolated observable for live 3D keyboard/mouse highlighting so keystrokes NEVER invalidate
/// the rest of AppState, MenuBarExtra, or Soundpack lists!
@MainActor
final class LiveInputVisualState: ObservableObject {
    @Published var pressedKeys: Set<UInt16> = []
    @Published var pressedMouseButtons: Set<UInt8> = []
}

/// Isolated observable for Rust telemetry so polling NEVER invalidates StudioWindowView or MenuBarExtra!
@MainActor
final class LiveTelemetryState: ObservableObject {
    @Published var telemetry = ThockstarTelemetry()
}

@MainActor
final class AppState: ObservableObject {
    let bridge: ThockstarBridge
    let audioEngine: CoreAudioOutputEngine
    let inputTap: GlobalInputTap
    let liveInput = LiveInputVisualState()
    let liveTelemetry = LiveTelemetryState()
    private var studioWindowController: StudioWindowController?

    // Audio & Input Status
    @Published var outputDevice: AudioOutputDeviceInfo?
    @Published var audioError: String?
    @Published var hasAccessibilityPermission: Bool = false
    @Published var inputTapActive: Bool = false

    // Master & Layer Controls
    @Published var enabled: Bool {
        didSet {
            bridge.setEnabled(enabled)
            UserDefaults.standard.set(enabled, forKey: "thockstar.enabled")
        }
    }
    @Published var keyboardEnabled: Bool {
        didSet {
            bridge.setKeyboardEnabled(keyboardEnabled)
            UserDefaults.standard.set(keyboardEnabled, forKey: "thockstar.keyboardEnabled")
        }
    }
    @Published var mouseEnabled: Bool {
        didSet {
            bridge.setMouseEnabled(mouseEnabled)
            UserDefaults.standard.set(mouseEnabled, forKey: "thockstar.mouseEnabled")
        }
    }
    @Published var keyUpEnabled: Bool {
        didSet {
            bridge.setKeyUpEnabled(keyUpEnabled)
            UserDefaults.standard.set(keyUpEnabled, forKey: "thockstar.keyUpEnabled")
        }
    }
    @Published var mouseUpEnabled: Bool {
        didSet {
            bridge.setMouseUpEnabled(mouseUpEnabled)
            UserDefaults.standard.set(mouseUpEnabled, forKey: "thockstar.mouseUpEnabled")
        }
    }
    @Published var keyboardGain: Double {
        didSet {
            bridge.setKeyboardGain(Float(keyboardGain))
            UserDefaults.standard.set(keyboardGain, forKey: "thockstar.keyboardGain")
        }
    }
    @Published var mouseGain: Double {
        didSet {
            bridge.setMouseGain(Float(mouseGain))
            UserDefaults.standard.set(mouseGain, forKey: "thockstar.mouseGain")
        }
    }
    @Published var masterGain: Double {
        didSet {
            bridge.setMasterGain(Float(masterGain))
            UserDefaults.standard.set(masterGain, forKey: "thockstar.masterGain")
        }
    }

    // Humanizer & Acoustic Feel
    @Published var randomMode: RandomizationMode {
        didSet {
            bridge.setRandomMode(randomMode)
            UserDefaults.standard.set(randomMode.rawValue, forKey: "thockstar.randomMode")
        }
    }
    @Published var pitchHumanize: Double {
        didSet {
            bridge.setPitchHumanize(Float(pitchHumanize))
            UserDefaults.standard.set(pitchHumanize, forKey: "thockstar.pitchHumanize")
        }
    }
    @Published var gainHumanize: Double {
        didSet {
            bridge.setGainHumanize(Float(gainHumanize))
            UserDefaults.standard.set(gainHumanize, forKey: "thockstar.gainHumanize")
        }
    }
    @Published var spatialPan: Double {
        didSet {
            bridge.setSpatialPan(Float(spatialPan))
            UserDefaults.standard.set(spatialPan, forKey: "thockstar.spatialPan")
        }
    }
    @Published var boardAcoustics: Double {
        didSet {
            bridge.setBoardAcoustics(Float(boardAcoustics))
            UserDefaults.standard.set(boardAcoustics, forKey: "thockstar.boardAcoustics")
        }
    }
    @Published var trimLeadingSilence: Bool {
        didSet {
            UserDefaults.standard.set(trimLeadingSilence, forKey: "thockstar.trimSilence")
            reloadActivePacks()
        }
    }
    @Published var autoSplitReleases: Bool {
        didSet {
            UserDefaults.standard.set(autoSplitReleases, forKey: "thockstar.autoSplitReleases")
            reloadActivePacks()
        }
    }
    @Published var mixerKernel: MixerKernelOption {
        didSet {
            bridge.setMixerKernel(mixerKernel)
            UserDefaults.standard.set(mixerKernel.rawValue, forKey: "thockstar.mixerKernel")
        }
    }
    @Published var preferredBufferFrames: UInt32 {
        didSet {
            UserDefaults.standard.set(Int(preferredBufferFrames), forKey: "thockstar.bufferFrames")
            audioEngine.setPreferredBufferFrames(preferredBufferFrames)
        }
    }
    @Published var autoSleepEnabled: Bool {
        didSet {
            UserDefaults.standard.set(autoSleepEnabled, forKey: "thockstar.autoSleep")
            audioEngine.setAutoSleep(enabled: autoSleepEnabled, delaySec: 1.5)
        }
    }
    @Published var launchAtLogin: Bool = false {
        didSet { updateLaunchAtLogin(launchAtLogin) }
    }

    // Soundpacks
    @Published var keyboardPacks: [SoundpackDescriptor] = []
    @Published var mousePacks: [SoundpackDescriptor] = []
    @Published var selectedKeyboardPackID: String = "bundled-everglide-oreo"
    @Published var selectedMousePackID: String = "jc-rival-3"
    @Published var activeKeyboardPackInfo = ThockstarPackInfo()
    @Published var activeMousePackInfo = ThockstarPackInfo()
    @Published var importStatusMessage: String?
    @Published var isImportingURL: Bool = false

    @Published var benchResult: ThockstarBenchResult?
    @Published var isBenchmarkRunning: Bool = false

    private var telemetryTimer: Timer?
    private var permissionTimer: Timer?
    private var telemetrySubscribers = 0
    private var keyVisualActive = false
    private let packLoadQueue = DispatchQueue(label: "com.thockstar.packloader", qos: .userInitiated)

    init() {
        let ud = UserDefaults.standard
        let initEnabled = ud.object(forKey: "thockstar.enabled") as? Bool ?? true
        let initKbEnabled = ud.object(forKey: "thockstar.keyboardEnabled") as? Bool ?? true
        let initMouseEnabled = ud.object(forKey: "thockstar.mouseEnabled") as? Bool ?? true
        let initKeyUp = ud.object(forKey: "thockstar.keyUpEnabled") as? Bool ?? true
        let initMouseUp = ud.object(forKey: "thockstar.mouseUpEnabled") as? Bool ?? true
        let initKbGain = ud.object(forKey: "thockstar.keyboardGain") as? Double ?? 0.85
        let initMouseGain = ud.object(forKey: "thockstar.mouseGain") as? Double ?? 0.75
        let initMasterGain = ud.object(forKey: "thockstar.masterGain") as? Double ?? 0.90
        let initRandom = RandomizationMode(rawValue: ud.integer(forKey: "thockstar.randomMode")) ?? .smart
        let initPitch = ud.object(forKey: "thockstar.pitchHumanize") as? Double ?? 0.022
        let initGainH = ud.object(forKey: "thockstar.gainHumanize") as? Double ?? 0.08
        let initPan = ud.object(forKey: "thockstar.spatialPan") as? Double ?? 0.28
        let initBoard = ud.object(forKey: "thockstar.boardAcoustics") as? Double ?? 0.70
        let initTrim = ud.object(forKey: "thockstar.trimSilence") as? Bool ?? true
        let initSplit = ud.object(forKey: "thockstar.autoSplitReleases") as? Bool ?? true
        let initKernel = MixerKernelOption(rawValue: ud.integer(forKey: "thockstar.mixerKernel")) ?? .asm
        let initBuf = UInt32(ud.object(forKey: "thockstar.bufferFrames") as? Int ?? 128)
        let initAutoSleep = ud.object(forKey: "thockstar.autoSleep") as? Bool ?? true

        self.bridge = ThockstarBridge(sampleRate: 48_000.0)
        self.audioEngine = CoreAudioOutputEngine(bridge: bridge)
        self.inputTap = GlobalInputTap(bridge: bridge, audioEngine: audioEngine)

        self.enabled = initEnabled
        self.keyboardEnabled = initKbEnabled
        self.mouseEnabled = initMouseEnabled
        self.keyUpEnabled = initKeyUp
        self.mouseUpEnabled = initMouseUp
        self.keyboardGain = initKbGain
        self.mouseGain = initMouseGain
        self.masterGain = initMasterGain
        self.randomMode = initRandom
        self.pitchHumanize = initPitch
        self.gainHumanize = initGainH
        self.spatialPan = initPan
        self.boardAcoustics = initBoard
        self.trimLeadingSilence = initTrim
        self.autoSplitReleases = initSplit
        self.mixerKernel = initKernel
        self.preferredBufferFrames = initBuf
        self.autoSleepEnabled = initAutoSleep

        // Push initial parameters to Rust
        bridge.setEnabled(initEnabled)
        bridge.setKeyboardEnabled(initKbEnabled)
        bridge.setMouseEnabled(initMouseEnabled)
        bridge.setKeyUpEnabled(initKeyUp)
        bridge.setMouseUpEnabled(initMouseUp)
        bridge.setKeyboardGain(Float(initKbGain))
        bridge.setMouseGain(Float(initMouseGain))
        bridge.setMasterGain(Float(initMasterGain))
        bridge.setRandomMode(initRandom)
        bridge.setPitchHumanize(Float(initPitch))
        bridge.setGainHumanize(Float(initGainH))
        bridge.setSpatialPan(Float(initPan))
        bridge.setBoardAcoustics(Float(initBoard))
        bridge.setMixerKernel(initKernel)

        if #available(macOS 13.0, *) {
            self.launchAtLogin = SMAppService.mainApp.status == .enabled
        }

        // Wire CoreAudio callbacks
        audioEngine.onDeviceChange = { [weak self] info in
            Task { @MainActor in
                guard let self else { return }
                let oldSR = self.outputDevice?.sampleRate
                self.outputDevice = info
                self.audioError = nil
                if let info, oldSR != nil, abs(info.sampleRate - (oldSR ?? 0)) > 1.0 {
                    self.reloadActivePacks()
                }
            }
        }
        audioEngine.onError = { [weak self] msg in
            Task { @MainActor in
                self?.audioError = msg
            }
        }

        // Discover & load packs
        refreshSoundpacks()
        if let savedKb = ud.string(forKey: "thockstar.selectedKbPack"),
           keyboardPacks.contains(where: { $0.id == savedKb }) {
            selectedKeyboardPackID = savedKb
        } else if let firstUser = keyboardPacks.first(where: { $0.source == .mechvibesUser || $0.source == .thockstar }) {
            selectedKeyboardPackID = firstUser.id
        } else if let firstBundled = keyboardPacks.first {
            selectedKeyboardPackID = firstBundled.id
        }

        if let savedMouse = ud.string(forKey: "thockstar.selectedMousePack"),
           mousePacks.contains(where: { $0.id == savedMouse }) {
            selectedMousePackID = savedMouse
        } else if let firstUser = mousePacks.first(where: { $0.source == .mechvibesUser || $0.source == .thockstar }) {
            selectedMousePackID = firstUser.id
        } else if let firstBundled = mousePacks.first {
            selectedMousePackID = firstBundled.id
        }

        audioEngine.start(preferredBufferFrames: preferredBufferFrames, autoSleep: initAutoSleep, sleepDelaySec: 1.5)
        reloadActivePacks()
        checkAndStartInputTap(prompt: false)
    }

    func openStudioWindow() {
        if studioWindowController == nil {
            studioWindowController = StudioWindowController(appState: self)
        }
        studioWindowController?.show()
    }

    func refreshSoundpacks() {
        let discovered = SoundpackManager.shared.discoverAll()
        self.keyboardPacks = discovered.keyboard
        self.mousePacks = discovered.mouse
    }

    func selectKeyboardPack(_ id: String) {
        selectedKeyboardPackID = id
        UserDefaults.standard.set(id, forKey: "thockstar.selectedKbPack")
        guard let pack = keyboardPacks.first(where: { $0.id == id }) else { return }
        let trim = trimLeadingSilence
        let split = autoSplitReleases
        let bridge = self.bridge
        packLoadQueue.async { [weak self] in
            let info: ThockstarPackInfo
            var failedName: String? = nil
            if let path = pack.directoryPath {
                if let loaded = bridge.loadKeyboardPack(directory: URL(fileURLWithPath: path), trimSilence: trim, autoSplitRelease: split) {
                    info = loaded
                } else {
                    failedName = pack.name
                    info = bridge.loadBuiltinKeyboardPack()
                }
            } else {
                info = bridge.loadBuiltinKeyboardPack()
            }
            Task { @MainActor in
                self?.activeKeyboardPackInfo = info
                if let failedName {
                    self?.importStatusMessage = "Could not decode \"\(failedName)\" — using Built-in fallback"
                }
            }
        }
    }

    func selectMousePack(_ id: String) {
        selectedMousePackID = id
        UserDefaults.standard.set(id, forKey: "thockstar.selectedMousePack")
        guard let pack = mousePacks.first(where: { $0.id == id }) else { return }
        let trim = trimLeadingSilence
        let bridge = self.bridge
        packLoadQueue.async { [weak self] in
            let info: ThockstarPackInfo
            if let path = pack.directoryPath {
                info = bridge.loadMousePack(directory: URL(fileURLWithPath: path), trimSilence: trim)
                    ?? bridge.loadBuiltinMousePack()
            } else {
                info = bridge.loadBuiltinMousePack()
            }
            Task { @MainActor in
                self?.activeMousePackInfo = info
            }
        }
    }

    func reloadActivePacks() {
        selectKeyboardPack(selectedKeyboardPackID)
        selectMousePack(selectedMousePackID)
    }

    func deleteSoundpack(_ pack: SoundpackDescriptor) {
        do {
            try SoundpackManager.shared.deletePack(pack)
            refreshSoundpacks()
            if pack.kind == .keyboard && selectedKeyboardPackID == pack.id {
                let fallback = keyboardPacks.first?.id ?? "builtin-thockstar-tactile"
                selectKeyboardPack(fallback)
            } else if pack.kind == .mouse && selectedMousePackID == pack.id {
                let fallback = mousePacks.first?.id ?? "builtin-thockstar-microswitch"
                selectMousePack(fallback)
            }
            importStatusMessage = "Moved \"\(pack.name)\" to Trash"
        } catch {
            importStatusMessage = "Delete failed: \(error.localizedDescription)"
        }
    }

    func importSoundpack(url: URL) {
        packLoadQueue.async { [weak self] in
            do {
                let desc = try SoundpackManager.shared.importPack(from: url)
                Task { @MainActor in
                    guard let self else { return }
                    self.refreshSoundpacks()
                    if desc.kind == .keyboard {
                        self.selectKeyboardPack(desc.id)
                    } else {
                        self.selectMousePack(desc.id)
                    }
                    self.importStatusMessage = "Imported \"\(desc.name)\""
                }
            } catch {
                Task { @MainActor in
                    self?.importStatusMessage = "Import failed: \(error.localizedDescription)"
                }
            }
        }
    }

    func importSoundpackFromURL(_ urlString: String) {
        guard !isImportingURL else { return }
        isImportingURL = true
        importStatusMessage = "Downloading soundpack…"
        Task {
            do {
                let desc = try await SoundpackManager.shared.importPackFromURLString(urlString)
                self.refreshSoundpacks()
                if desc.kind == .keyboard {
                    self.selectKeyboardPack(desc.id)
                } else {
                    self.selectMousePack(desc.id)
                }
                self.importStatusMessage = "Imported \"\(desc.name)\""
                self.isImportingURL = false
            } catch {
                self.importStatusMessage = "URL import failed: \(error.localizedDescription)"
                self.isImportingURL = false
            }
        }
    }

    func checkAndStartInputTap(prompt: Bool) {
        let trusted = GlobalInputTap.hasAccessibilityPermission(prompt: prompt)
        hasAccessibilityPermission = trusted
        if trusted {
            permissionTimer?.invalidate()
            permissionTimer = nil
            inputTapActive = inputTap.start()
        } else {
            // Poll gently every 2s until the user grants Accessibility in System Settings
            if permissionTimer == nil {
                permissionTimer = Timer.scheduledTimer(withTimeInterval: 2.0, repeats: true) { [weak self] _ in
                    Task { @MainActor in
                        self?.checkAndStartInputTap(prompt: false)
                    }
                }
            }
        }
    }

    func openAccessibilitySettings() {
        checkAndStartInputTap(prompt: true)
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(url)
        }
    }

    func beginTelemetryPolling() {
        telemetrySubscribers += 1
        guard telemetrySubscribers == 1 else { return }
        bridge.setTelemetryActive(true)
        liveTelemetry.telemetry = bridge.telemetry()
        telemetryTimer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
            Task { @MainActor in
                guard let self else { return }
                self.liveTelemetry.telemetry = self.bridge.telemetry()
            }
        }
    }

    func endTelemetryPolling() {
        telemetrySubscribers = max(0, telemetrySubscribers - 1)
        guard telemetrySubscribers == 0 else { return }
        bridge.setTelemetryActive(false)
        telemetryTimer?.invalidate()
        telemetryTimer = nil
    }

    func setKeyVisualizerActive(_ active: Bool) {
        guard keyVisualActive != active else { return }
        keyVisualActive = active
        if active {
            let inputState = self.liveInput
            inputTap.onVisualKeyEvent = { code, isDown in
                DispatchQueue.main.async {
                    if isDown {
                        inputState.pressedKeys.insert(code)
                    } else {
                        inputState.pressedKeys.remove(code)
                    }
                }
            }
            inputTap.onVisualMouseEvent = { btn, isDown in
                DispatchQueue.main.async {
                    if isDown {
                        inputState.pressedMouseButtons.insert(btn)
                    } else {
                        inputState.pressedMouseButtons.remove(btn)
                    }
                }
            }
        } else {
            inputTap.onVisualKeyEvent = nil
            inputTap.onVisualMouseEvent = nil
            liveInput.pressedKeys.removeAll()
            liveInput.pressedMouseButtons.removeAll()
        }
    }

    func auditionKey(_ code: UInt16, isDown: Bool) {
        bridge.triggerKey(code, isDown: isDown)
        audioEngine.wakeIfSleeping()
    }

    func auditionMouse(_ button: UInt8, isDown: Bool) {
        bridge.triggerMouse(button, isDown: isDown)
        audioEngine.wakeIfSleeping()
    }

    func runBenchmark() {
        guard !isBenchmarkRunning else { return }
        isBenchmarkRunning = true
        let bufFrames = outputDevice?.bufferFrames ?? 128
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let res = ThockstarBridge.runBenchmark(framesPerBuf: bufFrames, voices: 8, iterations: 12_000)
            Task { @MainActor in
                self?.benchResult = res
                self?.isBenchmarkRunning = false
            }
        }
    }

    func resetTelemetry() {
        bridge.resetTelemetry()
        liveTelemetry.telemetry = bridge.telemetry()
    }

    private func updateLaunchAtLogin(_ enabled: Bool) {
        if #available(macOS 13.0, *) {
            do {
                if enabled {
                    try SMAppService.mainApp.register()
                } else {
                    try SMAppService.mainApp.unregister()
                }
            } catch {
                // Ignore if unsigned dev build
            }
        }
    }
}
