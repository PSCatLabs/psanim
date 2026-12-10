// The `audio` feed's `"source": "output"` (#199): what the Mac plays,
// heard through a Core Audio process tap (macOS 14.2 and later) rather
// than the microphone. A global stereo tap of every process's output, in
// a private aggregate device clocked by the default output device; an IO
// block on the aggregate hands each buffer to the feed's SampleQueue, as
// the microphone's sink node does. Both the tap and the aggregate are
// private (no other app sees them, Audio MIDI Setup lists neither) and
// are destroyed when the feed stops; nothing is installed.
//
// The first start (AudioDeviceStart) is where macOS asks for "system audio
// recording" permission, with Info.plist's NSAudioCaptureUsageDescription.
// There is no public call to ask or to check first, and a refusal is
// expected to give silence, not an error (hosts/macos/README.md, "The
// audio feed"; not run).
import CoreAudio
import Foundation

@available(macOS 14.2, *)
final class SystemOutputTap {
    private var tap = AudioObjectID(kAudioObjectUnknown)
    private var device = AudioObjectID(kAudioObjectUnknown)
    private var proc: AudioDeviceIOProcID?
    private var listener: AudioObjectPropertyListenerBlock?

    private static var defaultOutputAddress = AudioObjectPropertyAddress(
        mSelector: kAudioHardwarePropertyDefaultOutputDevice,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain)

    /// Make the tap and its aggregate device, call `prepare` with the
    /// tap's sample rate, then start the IO block writing into `sink`.
    /// Nil once it runs, else why not (everything made is destroyed).
    /// `onDeviceChange` runs on the main thread when the default output
    /// device changes, since the aggregate is clocked by the old one.
    func start(sink: SampleQueue, prepare: (Double) -> Void, onDeviceChange: @escaping () -> Void) -> String? {
        if let why = open(sink: sink, prepare: prepare) {
            stop()
            return why
        }
        let block: AudioObjectPropertyListenerBlock = { _, _ in onDeviceChange() }
        if AudioObjectAddPropertyListenerBlock(
            AudioObjectID(kAudioObjectSystemObject), &Self.defaultOutputAddress, .main, block) == noErr
        {
            listener = block
        }
        return nil
    }

    private func open(sink: SampleQueue, prepare: (Double) -> Void) -> String? {
        let desc = CATapDescription(stereoGlobalTapButExcludeProcesses: [])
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
        if let out = Self.defaultOutputUID() {
            dict[kAudioAggregateDeviceMainSubDeviceKey] = out
            dict[kAudioAggregateDeviceSubDeviceListKey] = [[kAudioSubDeviceUIDKey: out]]
        }
        st = AudioHardwareCreateAggregateDevice(dict as CFDictionary, &device)
        guard st == noErr else {
            device = AudioObjectID(kAudioObjectUnknown)
            return "cannot make the system output's aggregate device (error \(st))"
        }

        prepare(format.mSampleRate)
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
        if let block = listener {
            AudioObjectRemovePropertyListenerBlock(
                AudioObjectID(kAudioObjectSystemObject), &Self.defaultOutputAddress, .main, block)
            listener = nil
        }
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

    /// The default output device's UID, which clocks the aggregate.
    private static func defaultOutputUID() -> String? {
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
        return u.takeRetainedValue() as String
    }
}
