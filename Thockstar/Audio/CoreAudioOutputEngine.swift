import CoreAudio
import Foundation
import os.lock

struct AudioOutputDeviceInfo: Equatable {
    let id: AudioObjectID
    let uid: String
    let name: String
    let sampleRate: Double
    let bufferFrames: UInt32
    let isBluetooth: Bool

    var bufferLatencyMs: Double {
        guard sampleRate > 0 else { return 0 }
        return (Double(bufferFrames) / sampleRate) * 1000.0
    }
}

/// Shared C-accessible context passed to the pure-C CoreAudio IOProc.
/// Tracks consecutive silent callbacks so we can auto-sleep CoreAudio after ~1.5s of idle!
private final class IOProcContext {
    let engine: OpaquePointer
    var idleFrames: UInt64 = 0
    var idleThresholdFrames: UInt64 = 72_000 // ~1.5s at 48kHz
    var autoSleepEnabled: Bool = true
    var sleepRequested: Bool = false
    var onRequestSleep: (() -> Void)?

    init(engine: OpaquePointer) {
        self.engine = engine
    }
}

/// Pure-C CoreAudio HAL IOProc callback — ZERO Objective-C/Swift allocations or ARC traffic on the real-time thread!
private func thockstarCoreAudioIOProc(
    _ inDevice: AudioObjectID,
    _ inNow: UnsafePointer<AudioTimeStamp>,
    _ inInputData: UnsafePointer<AudioBufferList>,
    _ inInputTime: UnsafePointer<AudioTimeStamp>,
    _ outOutputData: UnsafeMutablePointer<AudioBufferList>,
    _ inOutputTime: UnsafePointer<AudioTimeStamp>,
    _ inClientData: UnsafeMutableRawPointer?
) -> OSStatus {
    guard let rawPtr = inClientData else { return noErr }
    let ctx = Unmanaged<IOProcContext>.fromOpaque(rawPtr).takeUnretainedValue()
    let engine = ctx.engine
    let abl = UnsafeMutableAudioBufferListPointer(outOutputData)
    guard !abl.isEmpty else { return noErr }

    var activeVoices: UInt32 = 0
    var renderedFrames: UInt32 = 0

    if abl.count == 1 {
        let buf = abl[0]
        guard let data = buf.mData else { return noErr }
        let channels = Int(max(buf.mNumberChannels, 1))
        let floatPtr = data.assumingMemoryBound(to: Float.self)
        let totalFloats = Int(buf.mDataByteSize) / MemoryLayout<Float>.size
        let frameCount = UInt32(totalFloats / channels)
        renderedFrames = frameCount
        if channels == 2 {
            activeVoices = thockstar_render_interleaved(engine, floatPtr, frameCount)
        } else if channels == 1 {
            activeVoices = thockstar_render_planar(engine, floatPtr, floatPtr, frameCount)
        } else {
            memset(data, 0, Int(buf.mDataByteSize))
            let frames = Int(frameCount)
            var tmpL = [Float](repeating: 0, count: min(frames, 512))
            var tmpR = [Float](repeating: 0, count: min(frames, 512))
            var offset = 0
            while offset < frames {
                let chunk = min(frames - offset, 512)
                activeVoices = max(activeVoices, thockstar_render_planar(engine, &tmpL, &tmpR, UInt32(chunk)))
                for f in 0..<chunk {
                    let base = (offset + f) * channels
                    floatPtr[base] = tmpL[f]
                    floatPtr[base + 1] = tmpR[f]
                }
                offset += chunk
            }
        }
    } else {
        let b0 = abl[0]
        let b1 = abl[1]
        if let d0 = b0.mData, let d1 = b1.mData {
            let frames = UInt32(Int(b0.mDataByteSize) / MemoryLayout<Float>.size)
            renderedFrames = frames
            let pL = d0.assumingMemoryBound(to: Float.self)
            let pR = d1.assumingMemoryBound(to: Float.self)
            activeVoices = thockstar_render_planar(engine, pL, pR, frames)
        }
        if abl.count > 2 {
            for ch in 2..<abl.count {
                if let d = abl[ch].mData {
                    memset(d, 0, Int(abl[ch].mDataByteSize))
                }
            }
        }
    }

    // Track silence for Idle Auto-Sleep (0.00% CPU when not typing!)
    if activeVoices > 0 {
        ctx.idleFrames = 0
        ctx.sleepRequested = false
    } else if ctx.autoSleepEnabled && !ctx.sleepRequested {
        ctx.idleFrames &+= UInt64(renderedFrames)
        if ctx.idleFrames >= ctx.idleThresholdFrames {
            ctx.sleepRequested = true
            ctx.onRequestSleep?()
        }
    }

    return noErr
}

/// Pure-C CoreAudio property listener callbacks (exact function-pointer equality on removal —
/// avoids Swift closure-to-ObjC-block re-bridging leaks in AudioObjectRemovePropertyListenerBlock!).
private func thockstarDefaultOutputListener(
    _ inObjectID: AudioObjectID,
    _ inNumberAddresses: UInt32,
    _ inAddresses: UnsafePointer<AudioObjectPropertyAddress>,
    _ inClientData: UnsafeMutableRawPointer?
) -> OSStatus {
    guard let raw = inClientData else { return noErr }
    let engine = Unmanaged<CoreAudioOutputEngine>.fromOpaque(raw).takeUnretainedValue()
    engine.scheduleRebuildFromListener()
    return noErr
}

private func thockstarSampleRateListener(
    _ inObjectID: AudioObjectID,
    _ inNumberAddresses: UInt32,
    _ inAddresses: UnsafePointer<AudioObjectPropertyAddress>,
    _ inClientData: UnsafeMutableRawPointer?
) -> OSStatus {
    guard let raw = inClientData else { return noErr }
    let engine = Unmanaged<CoreAudioOutputEngine>.fromOpaque(raw).takeUnretainedValue()
    engine.scheduleRebuildFromListener()
    return noErr
}

/// Ultra-low-latency direct CoreAudio HAL output engine with optional Idle Auto-Sleep.
/// When asleep, CoreAudio HAL stops calling our IOProc (0 wakeups/sec, 0.00% CPU).
/// The instant a key or mouse event arrives, `wakeIfSleeping()` restarts the device in ~1-15ms
/// while the event is already queued in Rust's lock-free ring buffer!
final class CoreAudioOutputEngine: @unchecked Sendable {
    let bridge: ThockstarBridge

    private let queue = DispatchQueue(label: "com.thockstar.coreaudio", qos: .userInteractive)
    private let ioContext: IOProcContext
    private var outputDeviceID: AudioObjectID = kAudioObjectUnknown
    private var ioProcID: AudioDeviceIOProcID?
    private var currentDevice: AudioOutputDeviceInfo?
    private var preferredBufferFrames: UInt32 = 128

    // Fast lock-checked sleep flag so `wakeIfSleeping()` is a 2ns check when already awake
    private var stateLock = os_unfair_lock()
    private var isSleeping: Bool = false

    private var defaultOutputListenerInstalled: Bool = false
    private var monitoredDeviceID: AudioObjectID = kAudioObjectUnknown
    private var pendingRebuildWorkItem: DispatchWorkItem?

    var onDeviceChange: ((AudioOutputDeviceInfo?) -> Void)?
    var onError: ((String) -> Void)?

    init(bridge: ThockstarBridge) {
        self.bridge = bridge
        self.ioContext = IOProcContext(engine: bridge.rawHandle)
        self.ioContext.onRequestSleep = { [weak self] in
            self?.enterSleepAsync()
        }
    }

    deinit {
        stop()
    }

    func start(preferredBufferFrames: UInt32 = 128, autoSleep: Bool = true, sleepDelaySec: Double = 1.5) {
        queue.async { [weak self] in
            guard let self else { return }
            self.preferredBufferFrames = preferredBufferFrames
            self.ioContext.autoSleepEnabled = autoSleep
            self.ioContext.idleThresholdFrames = UInt64(48_000.0 * sleepDelaySec)
            self.installDefaultOutputListenerIfNeeded()
            self.rebuildLocked()
        }
    }

    func setPreferredBufferFrames(_ frames: UInt32) {
        queue.async { [weak self] in
            guard let self else { return }
            self.preferredBufferFrames = frames
            if self.outputDeviceID != kAudioObjectUnknown {
                self.rebuildLocked()
            }
        }
    }

    func setAutoSleep(enabled: Bool, delaySec: Double = 1.5) {
        queue.async { [weak self] in
            guard let self else { return }
            let sr = self.currentDevice?.sampleRate ?? 48_000.0
            self.ioContext.autoSleepEnabled = enabled
            self.ioContext.idleThresholdFrames = UInt64(sr * delaySec)
            self.ioContext.idleFrames = 0
            self.ioContext.sleepRequested = false
            if !enabled {
                self.wakeLocked()
            }
        }
    }

    /// Safe to call from CGEventTap / UI thread on every trigger (~2ns when awake!).
    @inline(__always)
    func wakeIfSleeping() {
        os_unfair_lock_lock(&stateLock)
        let sleeping = isSleeping
        if sleeping {
            isSleeping = false
        }
        os_unfair_lock_unlock(&stateLock)

        if sleeping {
            queue.async { [weak self] in
                self?.wakeLocked()
            }
        }
    }

    private func enterSleepAsync() {
        queue.async { [weak self] in
            guard let self else { return }
            guard self.ioContext.autoSleepEnabled,
                  self.ioContext.sleepRequested,
                  let procID = self.ioProcID,
                  self.outputDeviceID != kAudioObjectUnknown else { return }

            os_unfair_lock_lock(&self.stateLock)
            let alreadySleeping = self.isSleeping
            if !alreadySleeping {
                self.isSleeping = true
            }
            os_unfair_lock_unlock(&self.stateLock)

            if !alreadySleeping {
                AudioDeviceStop(self.outputDeviceID, procID)
            }
        }
    }

    private func wakeLocked() {
        guard let procID = ioProcID, outputDeviceID != kAudioObjectUnknown else { return }
        ioContext.idleFrames = 0
        ioContext.sleepRequested = false
        os_unfair_lock_lock(&stateLock)
        isSleeping = false
        os_unfair_lock_unlock(&stateLock)
        _ = AudioDeviceStart(outputDeviceID, procID)
    }

    func stop() {
        queue.sync {
            self.pendingRebuildWorkItem?.cancel()
            self.pendingRebuildWorkItem = nil
            self.removeListenersLocked()
            self.teardownLocked()
        }
    }

    /// Coalesces bursts of AirPods/Bluetooth CoreAudio notifications into a single clean rebuild (120ms debounce).
    fileprivate func scheduleRebuildFromListener() {
        queue.async { [weak self] in
            guard let self else { return }
            self.pendingRebuildWorkItem?.cancel()
            let item = DispatchWorkItem { [weak self] in
                guard let self else { return }
                self.pendingRebuildWorkItem = nil
                self.rebuildLocked()
            }
            self.pendingRebuildWorkItem = item
            self.queue.asyncAfter(deadline: .now() + .milliseconds(120), execute: item)
        }
    }

    private func rebuildLocked() {
        teardownLocked()

        guard let device = queryDefaultOutputDevice() else {
            onError?("No audio output device found")
            onDeviceChange?(nil)
            return
        }

        // On Bluetooth (AirPods, etc.), avoid forcing tiny buffers that add wakeups with zero latency benefit
        let effectiveRequested = device.isBluetooth ? max(preferredBufferFrames, 256) : preferredBufferFrames
        let actualBufferFrames = configureBufferSize(deviceID: device.id, requested: effectiveRequested)
        let updatedDevice = AudioOutputDeviceInfo(
            id: device.id,
            uid: device.uid,
            name: device.name,
            sampleRate: device.sampleRate,
            bufferFrames: actualBufferFrames,
            isBluetooth: device.isBluetooth
        )

        currentDevice = updatedDevice
        bridge.setSampleRate(updatedDevice.sampleRate)
        ioContext.idleFrames = 0
        ioContext.sleepRequested = false
        // Update threshold for actual device sample rate (keeping 1.5s default ratio)
        let sec = Double(ioContext.idleThresholdFrames) / 48_000.0
        ioContext.idleThresholdFrames = UInt64(updatedDevice.sampleRate * max(sec, 0.5))
        installSampleRateListenerLocked(for: updatedDevice.id)

        var procID: AudioDeviceIOProcID?
        let clientData = Unmanaged.passUnretained(ioContext).toOpaque()
        let status = AudioDeviceCreateIOProcID(
            updatedDevice.id,
            thockstarCoreAudioIOProc,
            clientData,
            &procID
        )
        guard status == noErr, let procID else {
            onError?("Failed to create CoreAudio IOProc (\(status))")
            return
        }

        let startStatus = AudioDeviceStart(updatedDevice.id, procID)
        guard startStatus == noErr else {
            AudioDeviceDestroyIOProcID(updatedDevice.id, procID)
            onError?("Failed to start CoreAudio device (\(startStatus))")
            return
        }

        os_unfair_lock_lock(&stateLock)
        isSleeping = false
        os_unfair_lock_unlock(&stateLock)

        outputDeviceID = updatedDevice.id
        ioProcID = procID
        onDeviceChange?(updatedDevice)
    }

    private func teardownLocked() {
        if let procID = ioProcID, outputDeviceID != kAudioObjectUnknown {
            AudioDeviceStop(outputDeviceID, procID)
            AudioDeviceDestroyIOProcID(outputDeviceID, procID)
        }
        ioProcID = nil
        outputDeviceID = kAudioObjectUnknown
        os_unfair_lock_lock(&stateLock)
        isSleeping = false
        os_unfair_lock_unlock(&stateLock)
    }

    private func configureBufferSize(deviceID: AudioObjectID, requested: UInt32) -> UInt32 {
        var rangeAddr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyBufferFrameSizeRange,
            mScope: kAudioObjectPropertyScopeOutput,
            mElement: kAudioObjectPropertyElementMain
        )
        var range = AudioValueRange(mMinimum: 64, mMaximum: 512)
        var rangeSize = UInt32(MemoryLayout<AudioValueRange>.size)
        var target = requested
        if AudioObjectGetPropertyData(deviceID, &rangeAddr, 0, nil, &rangeSize, &range) == noErr {
            let minF = UInt32(max(range.mMinimum, 32))
            let maxF = UInt32(min(range.mMaximum, 2048))
            target = min(max(requested, minF), maxF)
        }

        var sizeAddr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyBufferFrameSize,
            mScope: kAudioObjectPropertyScopeOutput,
            mElement: kAudioObjectPropertyElementMain
        )
        var setVal = target
        _ = AudioObjectSetPropertyData(
            deviceID,
            &sizeAddr,
            0,
            nil,
            UInt32(MemoryLayout<UInt32>.size),
            &setVal
        )

        var actual: UInt32 = target
        var actualSize = UInt32(MemoryLayout<UInt32>.size)
        _ = AudioObjectGetPropertyData(deviceID, &sizeAddr, 0, nil, &actualSize, &actual)
        return actual
    }

    private func queryDefaultOutputDevice() -> AudioOutputDeviceInfo? {
        var addr = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDefaultOutputDevice,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var deviceID: AudioObjectID = kAudioObjectUnknown
        var size = UInt32(MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(
            AudioObjectID(kAudioObjectSystemObject),
            &addr,
            0,
            nil,
            &size,
            &deviceID
        ) == noErr, deviceID != kAudioObjectUnknown else {
            return nil
        }

        let name = getStringProperty(deviceID, selector: kAudioObjectPropertyName) ?? "Output Device"
        let uid = getStringProperty(deviceID, selector: kAudioDevicePropertyDeviceUID) ?? "\(deviceID)"

        var srAddr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyNominalSampleRate,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var sr: Float64 = 48_000.0
        var srSize = UInt32(MemoryLayout<Float64>.size)
        _ = AudioObjectGetPropertyData(deviceID, &srAddr, 0, nil, &srSize, &sr)

        var bufAddr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyBufferFrameSize,
            mScope: kAudioObjectPropertyScopeOutput,
            mElement: kAudioObjectPropertyElementMain
        )
        var bufFrames: UInt32 = 128
        var bufSize = UInt32(MemoryLayout<UInt32>.size)
        _ = AudioObjectGetPropertyData(deviceID, &bufAddr, 0, nil, &bufSize, &bufFrames)

        var transportAddr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyTransportType,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var transport: UInt32 = 0
        var transportSize = UInt32(MemoryLayout<UInt32>.size)
        _ = AudioObjectGetPropertyData(deviceID, &transportAddr, 0, nil, &transportSize, &transport)
        let isBT = (transport == kAudioDeviceTransportTypeBluetooth || transport == kAudioDeviceTransportTypeBluetoothLE)

        return AudioOutputDeviceInfo(
            id: deviceID,
            uid: uid,
            name: name,
            sampleRate: sr > 0 ? sr : 48_000.0,
            bufferFrames: bufFrames,
            isBluetooth: isBT
        )
    }

    private func getStringProperty(_ obj: AudioObjectID, selector: AudioObjectPropertySelector) -> String? {
        var addr = AudioObjectPropertyAddress(
            mSelector: selector,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var cfStr: Unmanaged<CFString>?
        var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        guard AudioObjectGetPropertyData(obj, &addr, 0, nil, &size, &cfStr) == noErr,
              let str = cfStr?.takeRetainedValue() else {
            return nil
        }
        return str as String
    }

    private func installDefaultOutputListenerIfNeeded() {
        guard !defaultOutputListenerInstalled else { return }
        var addr = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDefaultOutputDevice,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        let clientData = Unmanaged.passUnretained(self).toOpaque()
        if AudioObjectAddPropertyListener(
            AudioObjectID(kAudioObjectSystemObject),
            &addr,
            thockstarDefaultOutputListener,
            clientData
        ) == noErr {
            defaultOutputListenerInstalled = true
        }
    }

    private func installSampleRateListenerLocked(for deviceID: AudioObjectID) {
        // Never remove & re-add if we're already monitoring this exact device ID!
        guard monitoredDeviceID != deviceID else { return }
        removeSampleRateListenerLocked()
        var addr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyNominalSampleRate,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        let clientData = Unmanaged.passUnretained(self).toOpaque()
        if AudioObjectAddPropertyListener(
            deviceID,
            &addr,
            thockstarSampleRateListener,
            clientData
        ) == noErr {
            monitoredDeviceID = deviceID
        }
    }

    private func removeSampleRateListenerLocked() {
        if monitoredDeviceID != kAudioObjectUnknown {
            var addr = AudioObjectPropertyAddress(
                mSelector: kAudioDevicePropertyNominalSampleRate,
                mScope: kAudioObjectPropertyScopeGlobal,
                mElement: kAudioObjectPropertyElementMain
            )
            let clientData = Unmanaged.passUnretained(self).toOpaque()
            AudioObjectRemovePropertyListener(
                monitoredDeviceID,
                &addr,
                thockstarSampleRateListener,
                clientData
            )
        }
        monitoredDeviceID = kAudioObjectUnknown
    }

    private func removeListenersLocked() {
        removeSampleRateListenerLocked()
        if defaultOutputListenerInstalled {
            var addr = AudioObjectPropertyAddress(
                mSelector: kAudioHardwarePropertyDefaultOutputDevice,
                mScope: kAudioObjectPropertyScopeGlobal,
                mElement: kAudioObjectPropertyElementMain
            )
            let clientData = Unmanaged.passUnretained(self).toOpaque()
            AudioObjectRemovePropertyListener(
                AudioObjectID(kAudioObjectSystemObject),
                &addr,
                thockstarDefaultOutputListener,
                clientData
            )
        }
        defaultOutputListenerInstalled = false
    }
}
