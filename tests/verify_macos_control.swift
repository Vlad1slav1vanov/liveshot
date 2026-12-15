import AVFoundation
import CoreVideo
import Foundation

struct VerificationError: Error, CustomStringConvertible {
    let description: String
}

func require(_ condition: Bool, _ message: String) throws {
    if !condition { throw VerificationError(description: message) }
}

enum Fixture {
    case colors, effects, motion
}

func verify(_ path: String, _ fixture: Fixture, hasAudio: Bool, width: Int, height: Int) async throws {
    let asset = AVURLAsset(url: URL(fileURLWithPath: path))
    let videoTracks = try await asset.loadTracks(withMediaType: .video)
    let audioTracks = try await asset.loadTracks(withMediaType: .audio)
    try require(videoTracks.count == 1 && audioTracks.count == (hasAudio ? 1 : 0), "Unexpected track count")
    let video = videoTracks[0]
    let formats = try await video.load(.formatDescriptions)
    try require(formats.first.map(CMFormatDescriptionGetMediaSubType) == kCMVideoCodecType_H264, "Expected H.264")
    let duration = try await asset.load(.duration)
    try require(abs(duration.seconds - 1) < 0.002, "Unexpected movie duration")

    let reader = try AVAssetReader(asset: asset)
    let pixels = AVAssetReaderTrackOutput(track: video, outputSettings: [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA
    ])
    reader.add(pixels)
    try require(reader.startReading(), "Cannot start video decoder")
    var frames = 0
    while let sample = pixels.copyNextSampleBuffer() {
        let timestamp = CMSampleBufferGetPresentationTimeStamp(sample).seconds
        try require(abs(timestamp - Double(frames) / 30) < 0.002, "Unexpected frame timestamp")
        guard let image = CMSampleBufferGetImageBuffer(sample) else {
            throw VerificationError(description: "Missing decoded image")
        }
        try require(CVPixelBufferGetWidth(image) == width && CVPixelBufferGetHeight(image) == height, "Unexpected dimensions")
        try require(CVPixelBufferLockBaseAddress(image, .readOnly) == kCVReturnSuccess, "Cannot read pixels")
        defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
        let bgra = CVPixelBufferGetBaseAddress(image)!.assumingMemoryBound(to: UInt8.self)
        let stride = CVPixelBufferGetBytesPerRow(image)
        func red(_ x: Int, _ y: Int) -> UInt8 { bgra[y * stride + x * 4 + 2] }
        switch fixture {
        case .colors:
            let isRed = bgra[2] > 200 && bgra[0] < 30
            let isBlue = bgra[0] > 200 && bgra[2] < 30
            try require(frames < 15 ? isRed : isBlue, "Wrong decoded frame color")
        case .effects:
            // The final row and column duplicate the cropped 601 by 401 picture.
            for x in 600...601 {
                try require((red(x, 0) > 45) == (frames < 6 || frames >= 25), "Wrong top edge at \(frames)")
                for y in 400...401 {
                    try require((red(x, y) > 45) == (15..<20).contains(frames), "Wrong bottom edge at \(frames)")
                }
            }
            let ring = (205...230).contains { red($0, 0) > 30 }
            try require(ring == ((10..<20).contains(frames) || frames == 29), "Ring mismatch at \(frames)")
        case .motion:
            let x = 400 + frames * 1000 / 30 / 2
            try require(red(x + 2, 302) > 120, "Missing pointer marker at \(frames)")
        }
        frames += 1
    }
    try require(reader.status == .completed && frames == 30, "Incomplete video")
    guard let audio = audioTracks.first else { return }

    let audioFormats = try await audio.load(.formatDescriptions)
    try require(audioFormats.first.map(CMFormatDescriptionGetMediaSubType) == kAudioFormatMPEG4AAC, "Expected AAC")
    let audioReader = try AVAssetReader(asset: asset)
    let pcm = AVAssetReaderTrackOutput(track: audio, outputSettings: [
        AVFormatIDKey: kAudioFormatLinearPCM,
        AVLinearPCMBitDepthKey: 16,
        AVLinearPCMIsFloatKey: false,
        AVLinearPCMIsNonInterleaved: false
    ])
    audioReader.add(pcm)
    try require(audioReader.startReading(), "Cannot start audio decoder")
    var samples = 0
    var peak = 0
    while let sample = pcm.copyNextSampleBuffer() {
        let timestamp = CMSampleBufferGetPresentationTimeStamp(sample).seconds
        try require(abs(timestamp - Double(samples) / 48_000) < 0.002, "Unexpected audio timestamp")
        samples += CMSampleBufferGetNumSamples(sample)
        guard let block = CMSampleBufferGetDataBuffer(sample) else {
            throw VerificationError(description: "Missing decoded PCM")
        }
        let length = CMBlockBufferGetDataLength(block)
        var values = [Int16](repeating: 0, count: length / 2)
        let status = values.withUnsafeMutableBytes {
            CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: length, destination: $0.baseAddress!)
        }
        try require(status == noErr, "Cannot read decoded PCM")
        for value in values { peak = max(peak, abs(Int(value))) }
    }
    try require(audioReader.status == .completed && samples == 48_000 && peak > 8_000, "Missing control tone")
}

func decodeAudio(_ path: String, to output: String) async throws {
    let asset = AVURLAsset(url: URL(fileURLWithPath: path))
    let video = try await asset.loadTracks(withMediaType: .video)
    let tracks = try await asset.loadTracks(withMediaType: .audio)
    try require(video.count == 1 && tracks.count <= 1, "Unexpected track count")
    var data = Data()
    if let track = tracks.first {
        let formats = try await track.load(.formatDescriptions)
        try require(formats.first.map(CMFormatDescriptionGetMediaSubType) == kAudioFormatMPEG4AAC, "Expected AAC")
        let reader = try AVAssetReader(asset: asset)
        let pcm = AVAssetReaderTrackOutput(track: track, outputSettings: [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: 48000,
            AVNumberOfChannelsKey: 2,
            AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false,
            AVLinearPCMIsNonInterleaved: false,
            AVLinearPCMIsBigEndianKey: false
        ])
        reader.add(pcm)
        try require(reader.startReading(), "Cannot start audio decoder")
        while let sample = pcm.copyNextSampleBuffer() {
            guard let block = CMSampleBufferGetDataBuffer(sample) else {
                throw VerificationError(description: "Missing decoded PCM")
            }
            let length = CMBlockBufferGetDataLength(block)
            var bytes = Data(count: length)
            let status = bytes.withUnsafeMutableBytes { raw -> OSStatus in
                guard let destination = raw.baseAddress else { return -1 }
                return CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: length, destination: destination)
            }
            try require(status == noErr, "Cannot read decoded PCM")
            data.append(bytes)
        }
        try require(reader.status == .completed && !data.isEmpty, "Missing AAC frames")
    }
    try data.write(to: URL(fileURLWithPath: output))
}

func decodeFlashes(_ path: String, to output: String) async throws {
    let asset = AVURLAsset(url: URL(fileURLWithPath: path))
    let video = try await asset.loadTracks(withMediaType: .video)
    try require(video.count == 1, "Expected one video track")
    let reader = try AVAssetReader(asset: asset)
    let frames = AVAssetReaderTrackOutput(track: video[0], outputSettings: [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA
    ])
    reader.add(frames)
    try require(reader.startReading(), "Cannot start video decoder")
    var wasBright = false
    var times: [String] = []
    while let sample = frames.copyNextSampleBuffer() {
        guard let surface = CMSampleBufferGetImageBuffer(sample) else {
            throw VerificationError(description: "Missing video frame")
        }
        let status = CVPixelBufferLockBaseAddress(surface, .readOnly)
        try require(status == kCVReturnSuccess, "Cannot read pixels")
        let bright = CVPixelBufferGetBaseAddress(surface)?.load(as: UInt8.self) ?? 0
        CVPixelBufferUnlockBaseAddress(surface, .readOnly)
        if bright > 170 && !wasBright {
            let time = CMSampleBufferGetPresentationTimeStamp(sample).seconds
            times.append(String(Int64((time * 10_000_000).rounded())))
        }
        wasBright = bright > 170
    }
    try require(reader.status == .completed, "Incomplete video")
    try times.joined(separator: "\n").write(toFile: output, atomically: true, encoding: .utf8)
}

do {
    var clips = Array(CommandLine.arguments.dropFirst())
    switch clips.first {
    case "--decode-flashes":
        try require(clips.count == 3, "Expected the source clip and timestamp path")
        try await decodeFlashes(clips[1], to: clips[2])
    case "--decode-audio":
        try require(clips.count == 3, "Expected the source clip and PCM output path")
        try await decodeAudio(clips[1], to: clips[2])
    case "--effects":
        try require(clips.count == 2, "Expected the effects clip")
        try await verify(clips[1], .effects, hasAudio: false, width: 602, height: 402)
    case "--motion":
        try require(clips.count == 9, "Expected four motion clips per resolution")
        for (i, path) in clips.dropFirst().enumerated() {
            let scale = i < 4 ? 1 : 2
            try await verify(path, .motion, hasAudio: true, width: 1920 * scale, height: 1080 * scale)
        }
    default:
        if clips.first == "--controls" { clips.removeFirst() }
        try require(clips.count == 2, "Expected the silent and sound control clips")
        try await verify(clips[0], .colors, hasAudio: false, width: 128, height: 96)
        try await verify(clips[1], .colors, hasAudio: true, width: 128, height: 96)
    }
} catch {
    FileHandle.standardError.write(Data("\(error)\n".utf8))
    exit(1)
}
