// The `audio` feed's `"source": "output"` (#199): what the Mac plays,
// heard through a Core Audio process tap (macOS 14.2 and later) rather
// than the microphone. A global stereo tap of every process's output, in
// a private aggregate device clocked by the default output device; an IO
// block on the aggregate hands each buffer to the feed's SampleQueue, as
// the microphone's sink node does. Both the tap and the aggregate are
// made private (the headers' keys; meant to be seen by this process only)
// and are destroyed when the feed stops; nothing is installed.
//
// The permission is System Audio Recording (System Settings > Privacy &
// Security > Screen & System Audio Recording > System Audio Recording
// Only), held by the responsible app: the terminal that started the bare
// binary, or psanim-menubar.app opened with `open` (#677). Without it the
// tap runs and gives exact zeros, with no error and no prompt from the
// bare binary (#466, the owner's run); there is no public call to ask or
// to check first. AudioFeed reports a tap that is exactly silent since it
// started (SilenceWatch). hosts/macos/README.md, "System output: what the
// spike found".
import CoreAudio
import Foundation
import PsanimHostCore

@available(macOS 14.2, *)
final class SystemOutputTap {
    /// Leave this process's own output out of the tap, so a widget that
    /// plays sounds does not hear them as onsets (#476).
    private let excludeSelf: Bool

    init(excludeSelf: Bool = false) {
        self.excludeSelf = excludeSelf
    }

    private var tap = AudioObjectID(kAudioObjectUnknown)
    private var device = AudioObjectID(kAudioObjectUnknown)
    private var proc: AudioDeviceIOProcID?
    /// The listeners added (the object each is on, its address, its block).
    private var listeners: [(AudioObjectID, AudioObjectPropertyAddress, AudioObjectPropertyListenerBlock)] = []
    /// Cleared by `stop`: a listener whose removal did not match (a Swift
    /// closure bridged to a new block) does nothing once its tap stopped.
    private var live = false
    /// What the stream was built for: the default output's UID, the rate
    /// analyzed and the tap's. A notification that changes none of them
    /// (one sent as a device settles) does not restart it.
    private var builtFor: (output: String?, rate: Double, tapRate: Double)?

    private static var defaultOutputAddress = AudioObjectPropertyAddress(
        mSelector: kAudioHardwarePropertyDefaultOutputDevice,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain)

    /// Make the tap and its aggregate device, call `prepare` with the
    /// tap's sample rate, then start the IO block writing into `sink`.
    /// Nil once it runs, else why not (everything made is destroyed).
    /// `onDeviceChange` runs on the main thread when the default output
    /// device changes (the aggregate is clocked by the old one) or the
    /// aggregate's rate or the tap's format does (the analysis is at the
    /// old one).
    func start(sink: SampleQueue, prepare: (Double) -> Void, onDeviceChange: @escaping () -> Void) -> String? {
        if let why = open(sink: sink, prepare: prepare) {
            stop()
            return why
        }
        live = true
        let block: AudioObjectPropertyListenerBlock = { [weak self] _, _ in
            guard let self, self.live, self.changed() else { return }
            onDeviceChange()
        }
        let rateAddress = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyNominalSampleRate, mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        let tapFormatAddress = AudioObjectPropertyAddress(
            mSelector: kAudioTapPropertyFormat, mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        let watched = [(AudioObjectID(kAudioObjectSystemObject), Self.defaultOutputAddress),
                       (device, rateAddress), (tap, tapFormatAddress)]
        for (object, address) in watched {
            var a = address
            if AudioObjectAddPropertyListenerBlock(object, &a, .main, block) == noErr {
                listeners.append((object, address, block))
            }
        }
        // A change between the snapshot in `open` and the listeners above.
        if changed() { DispatchQueue.main.async { [weak self] in if self?.live == true { onDeviceChange() } } }
        return nil
    }

    private func open(sink: SampleQueue, prepare: (Double) -> Void) -> String? {
        var excluded: [AudioObjectID] = []
        if excludeSelf {
            if let me = Self.ownProcessObject() {
                excluded = [me]
            } else {
                FileHandle.standardError.write(Data(
                    "psanim-menubar: system output: this process has no Core Audio process object; its own sounds are tapped too\n".utf8))
            }
        }
        let desc = CATapDescription(stereoGlobalTapButExcludeProcesses: excluded)
        desc.name = "psanim system output"
        desc.isPrivate = true
        desc.muteBehavior = .unmuted
        var st = AudioHardwareCreateProcessTap(desc, &tap)
        guard st == noErr else { tap = AudioObjectID(kAudioObjectUnknown); return "cannot tap the system output (error \(st))" }

        var format = AudioStreamBasicDescription()
        var size = UInt32(MemoryLayout<AudioStreamBasicDescription>.size)
        var addr = AudioObjectPropertyAddress(
            mSelector: kAudioTapPropertyFormat, mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        st = AudioObjectGetPropertyData(tap, &addr, 0, nil, &size, &format)
        guard st == noErr else { return "cannot read the system output tap's format (error \(st))" }
        // SampleQueue reads 32-bit floats, interleaved or not.
        guard format.mFormatID == kAudioFormatLinearPCM, format.mFormatFlags & kAudioFormatFlagIsFloat != 0,
              format.mBitsPerChannel == 32, format.mSampleRate > 0
        else { return "the system output tap is not 32-bit float audio" }

        var dict: [String: Any] = [
            kAudioAggregateDeviceNameKey: "psanim system output",
            kAudioAggregateDeviceUIDKey: "psanim.output.\(UUID().uuidString)",
            kAudioAggregateDeviceIsPrivateKey: true,
            kAudioAggregateDeviceTapAutoStartKey: true,
            kAudioAggregateDeviceTapListKey: [
                [kAudioSubTapUIDKey: desc.uuid.uuidString, kAudioSubTapDriftCompensationKey: true]
            ],
        ]
        // The default output clocks the aggregate (as the AudioCap sample
        // does), unless it has inputs of its own (a headset with a
        // microphone): their channels would come in the same buffers and
        // be heard as output. Then the aggregate holds the tap alone (both
        // run by the owner, #466: Bluetooth earbuds with a microphone and
        // the Mac mini's speakers).
        let output = Self.defaultOutput()
        if let out = output, !out.hasInput {
            dict[kAudioAggregateDeviceMainSubDeviceKey] = out.uid
            dict[kAudioAggregateDeviceSubDeviceListKey] = [[kAudioSubDeviceUIDKey: out.uid]]
        }
        st = AudioHardwareCreateAggregateDevice(dict as CFDictionary, &device)
        guard st == noErr else {
            device = AudioObjectID(kAudioObjectUnknown)
            return "cannot make the system output's aggregate device (error \(st))"
        }

        // The IO block runs at the aggregate's rate, so that is the rate
        // analyzed; a tap at another rate is said on stderr (not seen).
        var rate = format.mSampleRate
        var nominal = Float64(0)
        size = UInt32(MemoryLayout<Float64>.size)
        addr.mSelector = kAudioDevicePropertyNominalSampleRate
        if AudioObjectGetPropertyData(device, &addr, 0, nil, &size, &nominal) == noErr, nominal > 0 {
            if nominal != rate {
                FileHandle.standardError.write(Data(
                    "psanim-menubar: system output: the tap is at \(formatNumber(rate)) Hz, its device at \(formatNumber(nominal)) Hz; analyzing at \(formatNumber(nominal))\n".utf8))
            }
            rate = nominal
        }
        builtFor = (output?.uid, rate, format.mSampleRate)
        prepare(rate)
        st = AudioDeviceCreateIOProcIDWithBlock(&proc, device, nil) { _, input, inputTime, _, _ in
            let list = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input))
            guard let first = list.first, first.mNumberChannels > 0 else { return }
            let frames = Int(first.mDataByteSize) / (4 * Int(first.mNumberChannels))
            guard frames > 0 else { return }
            sink.write(list, frames: frames, time: seconds(inputTime))
        }
        guard st == noErr, proc != nil else { proc = nil; return "cannot read the system output (error \(st))" }
        st = AudioDeviceStart(device, proc)
        guard st == noErr else { return "the system output did not start (error \(st))" }
        return nil
    }

    /// Stop and destroy whatever was made. Safe to call more than once.
    func stop() {
        live = false
        for (object, address, block) in listeners {
            var a = address
            AudioObjectRemovePropertyListenerBlock(object, &a, .main, block)
        }
        listeners = []
        if device != kAudioObjectUnknown {
            if let p = proc {
                AudioDeviceStop(device, p)
                AudioDeviceDestroyIOProcID(device, p)
            }
            AudioHardwareDestroyAggregateDevice(device)
        }
        proc = nil
        device = AudioObjectID(kAudioObjectUnknown)
        if tap != kAudioObjectUnknown { AudioHardwareDestroyProcessTap(tap) }
        tap = AudioObjectID(kAudioObjectUnknown)
    }

    /// Whether the default output, the aggregate's rate or the tap's rate
    /// differs from what the stream was built for.
    private func changed() -> Bool {
        guard let b = builtFor else { return true }
        if Self.defaultOutput()?.uid != b.output { return true }
        var addr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyNominalSampleRate, mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        var nominal = Float64(0)
        var size = UInt32(MemoryLayout<Float64>.size)
        if AudioObjectGetPropertyData(device, &addr, 0, nil, &size, &nominal) == noErr, nominal > 0, nominal != b.rate {
            return true
        }
        var format = AudioStreamBasicDescription()
        size = UInt32(MemoryLayout<AudioStreamBasicDescription>.size)
        addr.mSelector = kAudioTapPropertyFormat
        if AudioObjectGetPropertyData(tap, &addr, 0, nil, &size, &format) == noErr, format.mSampleRate != b.tapRate {
            return true
        }
        return false
    }

    /// This process's Core Audio process object, for the tap to leave out;
    /// nil when Core Audio does not know it.
    static func ownProcessObject() -> AudioObjectID? {
        var pid = getpid()
        var addr = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyTranslatePIDToProcessObject, mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        var id = AudioObjectID(kAudioObjectUnknown)
        var size = UInt32(MemoryLayout<AudioObjectID>.size)
        let st = AudioObjectGetPropertyData(
            AudioObjectID(kAudioObjectSystemObject), &addr, UInt32(MemoryLayout<pid_t>.size), &pid, &size, &id)
        return st == noErr && id != kAudioObjectUnknown ? id : nil
    }

    /// The default output device's UID, and whether it has input streams.
    private static func defaultOutput() -> (uid: String, hasInput: Bool)? {
        var id = AudioObjectID(kAudioObjectUnknown)
        var size = UInt32(MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(
            AudioObjectID(kAudioObjectSystemObject), &defaultOutputAddress, 0, nil, &size, &id) == noErr,
              id != kAudioObjectUnknown
        else { return nil }
        var uid: Unmanaged<CFString>?
        size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        var addr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyDeviceUID, mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        guard AudioObjectGetPropertyData(id, &addr, 0, nil, &size, &uid) == noErr, let u = uid else { return nil }
        let name = u.takeRetainedValue() as String
        // Unknown counts as having inputs: the tap alone is the safe side.
        addr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyStreams, mScope: kAudioObjectPropertyScopeInput,
            mElement: kAudioObjectPropertyElementMain)
        size = 0
        let hasInput = AudioObjectGetPropertyDataSize(id, &addr, 0, nil, &size) != noErr || size > 0
        return (name, hasInput)
    }
}
