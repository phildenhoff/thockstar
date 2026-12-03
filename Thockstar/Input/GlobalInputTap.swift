import ApplicationServices
import CoreGraphics
import Foundation

/// Ultra-low-latency global keyboard & mouse listener using a `.listenOnly` `CGEventTap`
/// on a dedicated high-priority thread.
/// Hot path: C callback -> direct `thockstar_trigger_key` / `thockstar_trigger_mouse` (~5 ns).
final class GlobalInputTap: @unchecked Sendable {
    private final class TapContext {
        let engine: OpaquePointer
        let audioEngine: CoreAudioOutputEngine
        var tap: CFMachPort?
        var prevFlags: CGEventFlags = []
        var onVisualKeyEvent: ((UInt16, Bool) -> Void)?
        var onVisualMouseEvent: ((UInt8, Bool) -> Void)?

        init(engine: OpaquePointer, audioEngine: CoreAudioOutputEngine) {
            self.engine = engine
            self.audioEngine = audioEngine
        }
    }

    private let context: TapContext
    private var thread: Thread?
    private var runLoop: CFRunLoop?
    private var isRunning = false

    var onVisualKeyEvent: ((UInt16, Bool) -> Void)? {
        didSet { context.onVisualKeyEvent = onVisualKeyEvent }
    }

    var onVisualMouseEvent: ((UInt8, Bool) -> Void)? {
        didSet { context.onVisualMouseEvent = onVisualMouseEvent }
    }

    init(bridge: ThockstarBridge, audioEngine: CoreAudioOutputEngine) {
        self.context = TapContext(engine: bridge.rawHandle, audioEngine: audioEngine)
    }

    deinit {
        stop()
    }

    static func hasAccessibilityPermission(prompt: Bool = false) -> Bool {
        let key = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
        let opts = [key: prompt] as CFDictionary
        return AXIsProcessTrustedWithOptions(opts)
    }

    func start() -> Bool {
        guard !isRunning else { return true }

        let eventMask: CGEventMask =
            (1 << CGEventType.keyDown.rawValue) |
            (1 << CGEventType.keyUp.rawValue) |
            (1 << CGEventType.flagsChanged.rawValue) |
            (1 << CGEventType.leftMouseDown.rawValue) |
            (1 << CGEventType.leftMouseUp.rawValue) |
            (1 << CGEventType.rightMouseDown.rawValue) |
            (1 << CGEventType.rightMouseUp.rawValue) |
            (1 << CGEventType.otherMouseDown.rawValue) |
            (1 << CGEventType.otherMouseUp.rawValue)

        let userInfo = Unmanaged.passUnretained(context).toOpaque()

        guard let tap = CGEvent.tapCreate(
            tap: .cgSessionEventTap,
            place: .headInsertEventTap,
            options: .listenOnly,
            eventsOfInterest: eventMask,
            callback: { _, type, event, refcon -> Unmanaged<CGEvent>? in
                guard let refcon else { return Unmanaged.passUnretained(event) }
                let ctx = Unmanaged<TapContext>.fromOpaque(refcon).takeUnretainedValue()

                if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
                    if let port = ctx.tap {
                        CGEvent.tapEnable(tap: port, enable: true)
                    }
                    return Unmanaged.passUnretained(event)
                }

                switch type {
                case .keyDown:
                    // Ignore OS key-repeat so holding a key doesn't machine-gun
                    if event.getIntegerValueField(.keyboardEventAutorepeat) == 0 {
                        let code = UInt16(event.getIntegerValueField(.keyboardEventKeycode) & 0xFFFF)
                        thockstar_trigger_key(ctx.engine, code, true)
                        ctx.audioEngine.wakeIfSleeping()
                        if let cb = ctx.onVisualKeyEvent { cb(code, true) }
                    }
                case .keyUp:
                    let code = UInt16(event.getIntegerValueField(.keyboardEventKeycode) & 0xFFFF)
                    thockstar_trigger_key(ctx.engine, code, false)
                    ctx.audioEngine.wakeIfSleeping()
                    if let cb = ctx.onVisualKeyEvent { cb(code, false) }
                case .flagsChanged:
                    let code = UInt16(event.getIntegerValueField(.keyboardEventKeycode) & 0xFFFF)
                    let flags = event.flags
                    let isDown = GlobalInputTap.isModifierKeyDown(code: code, flags: flags, prev: ctx.prevFlags)
                    ctx.prevFlags = flags
                    thockstar_trigger_key(ctx.engine, code, isDown)
                    ctx.audioEngine.wakeIfSleeping()
                    if let cb = ctx.onVisualKeyEvent { cb(code, isDown) }
                case .leftMouseDown:
                    thockstar_trigger_mouse(ctx.engine, 0, true)
                    ctx.audioEngine.wakeIfSleeping()
                    if let cb = ctx.onVisualMouseEvent { cb(0, true) }
                case .leftMouseUp:
                    thockstar_trigger_mouse(ctx.engine, 0, false)
                    ctx.audioEngine.wakeIfSleeping()
                    if let cb = ctx.onVisualMouseEvent { cb(0, false) }
                case .rightMouseDown:
                    thockstar_trigger_mouse(ctx.engine, 1, true)
                    ctx.audioEngine.wakeIfSleeping()
                    if let cb = ctx.onVisualMouseEvent { cb(1, true) }
                case .rightMouseUp:
                    thockstar_trigger_mouse(ctx.engine, 1, false)
                    ctx.audioEngine.wakeIfSleeping()
                    if let cb = ctx.onVisualMouseEvent { cb(1, false) }
                case .otherMouseDown:
                    let btn = UInt8(min(max(event.getIntegerValueField(.mouseEventButtonNumber), 2), 7))
                    thockstar_trigger_mouse(ctx.engine, btn, true)
                    ctx.audioEngine.wakeIfSleeping()
                    if let cb = ctx.onVisualMouseEvent { cb(btn, true) }
                case .otherMouseUp:
                    let btn = UInt8(min(max(event.getIntegerValueField(.mouseEventButtonNumber), 2), 7))
                    thockstar_trigger_mouse(ctx.engine, btn, false)
                    ctx.audioEngine.wakeIfSleeping()
                    if let cb = ctx.onVisualMouseEvent { cb(btn, false) }
                default:
                    break
                }

                return Unmanaged.passUnretained(event)
            },
            userInfo: userInfo
        ) else {
            return false
        }

        context.tap = tap
        isRunning = true

        let source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap, 0)
        let t = Thread { [weak self] in
            guard let self else { return }
            let rl = CFRunLoopGetCurrent()
            self.runLoop = rl
            CFRunLoopAddSource(rl, source, .commonModes)
            CGEvent.tapEnable(tap: tap, enable: true)
            CFRunLoopRun()
        }
        t.name = "com.thockstar.inputtap"
        t.qualityOfService = .userInteractive
        self.thread = t
        t.start()
        return true
    }

    func stop() {
        guard isRunning else { return }
        isRunning = false
        if let port = context.tap {
            CGEvent.tapEnable(tap: port, enable: false)
            CFMachPortInvalidate(port)
            context.tap = nil
        }
        if let rl = runLoop {
            CFRunLoopStop(rl)
            runLoop = nil
        }
        thread = nil
    }

    @inline(__always)
    private static func isModifierKeyDown(code: UInt16, flags: CGEventFlags, prev: CGEventFlags) -> Bool {
        let raw = flags.rawValue
        // Exact macOS IOKit device-dependent left/right modifier bitmasks
        switch code {
        case 0x38: return (raw & 0x0002) != 0 || flags.contains(.maskShift)   // ShiftLeft
        case 0x3C: return (raw & 0x0004) != 0 || flags.contains(.maskShift)   // ShiftRight
        case 0x37: return (raw & 0x0008) != 0 || flags.contains(.maskCommand) // MetaLeft (Cmd)
        case 0x36: return (raw & 0x0010) != 0 || flags.contains(.maskCommand) // MetaRight (Cmd)
        case 0x3A: return (raw & 0x0020) != 0 || flags.contains(.maskAlternate) // AltLeft (Opt)
        case 0x3D: return (raw & 0x0040) != 0 || flags.contains(.maskAlternate) // AltRight (Opt)
        case 0x3B: return (raw & 0x0001) != 0 || flags.contains(.maskControl) // ControlLeft
        case 0x3E: return (raw & 0x2000) != 0 || flags.contains(.maskControl) // ControlRight
        case 0x39: return true                                                // CapsLock (always thock on toggle!)
        case 0x3F: return flags.contains(.maskSecondaryFn)                    // Fn / Globe
        default: return raw > prev.rawValue
        }
    }
}
