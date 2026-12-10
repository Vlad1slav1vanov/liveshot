import AVFoundation
import CoreVideo
import Foundation

struct VerificationError: Error, CustomStringConvertible {
    let description: String
}

func require(_ condition: Bool, _ message: String) throws {
    if !condition { throw VerificationError(description: message) }
}

func verify(_ path: String, hasAudio: Bool) async throws {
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
        try require(CVPixelBufferGetWidth(image) == 128 && CVPixelBufferGetHeight(image) == 96, "Unexpected dimensions")
        try require(CVPixelBufferLockBaseAddress(image, .readOnly) == kCVReturnSuccess, "Cannot read pixels")
        defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
        let bgra = CVPixelBufferGetBaseAddress(image)!.assumingMemoryBound(to: UInt8.self)
        let red = bgra[2] > 200 && bgra[0] < 30
        let blue = bgra[0] > 200 && bgra[2] < 30
        try require(frames < 15 ? red : blue, "Wrong decoded frame color")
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

do {
    try require(CommandLine.arguments.count == 3, "Expected the silent and sound control clips")
    try await verify(CommandLine.arguments[1], hasAudio: false)
    try await verify(CommandLine.arguments[2], hasAudio: true)
} catch {
    FileHandle.standardError.write(Data("\(error)\n".utf8))
    exit(1)
}
