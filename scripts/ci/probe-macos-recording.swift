// Camera-free AVFoundation feasibility probe. Run with swift on macOS.
// Keep this separate from production until audio sync and recovery are covered.
import AVFoundation
import Foundation

struct ProbeError: Error {
    let message: String
    init(_ message: String) { self.message = message }
}

func probe(_ codec: AVVideoCodecType, in directory: URL) async throws {
    let url = directory.appendingPathComponent("\(codec.rawValue).mp4")
    let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
    let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
        AVVideoCodecKey: codec, AVVideoWidthKey: 1280, AVVideoHeightKey: 720,
    ])
    input.expectsMediaDataInRealTime = true
    let pixels = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
        kCVPixelBufferWidthKey as String: 1280,
        kCVPixelBufferHeightKey as String: 720,
    ])
    guard writer.canAdd(input) else { throw ProbeError("Unsupported codec: \(codec.rawValue)") }
    writer.add(input)
    guard writer.startWriting() else { throw writer.error ?? ProbeError("Could not start writer") }
    writer.startSession(atSourceTime: .zero)
    guard let pool = pixels.pixelBufferPool else { throw ProbeError("Missing pixel buffer pool") }

    // Simulate a 200 ms camera gap. Preserve elapsed time rather than packing frames together.
    let ticks = (0..<30).filter { !(12..<18).contains($0) }
    for tick in ticks {
        let deadline = ProcessInfo.processInfo.systemUptime + 3
        while !input.isReadyForMoreMediaData {
            guard writer.status == .writing, ProcessInfo.processInfo.systemUptime < deadline else {
                throw writer.error ?? ProbeError("Writer stalled")
            }
            try await Task.sleep(nanoseconds: 2_000_000)
        }
        var buffer: CVPixelBuffer?
        guard CVPixelBufferPoolCreatePixelBuffer(nil, pool, &buffer) == kCVReturnSuccess,
              let frame = buffer else { throw ProbeError("Could not allocate frame") }
        CVPixelBufferLockBaseAddress(frame, [])
        memset(CVPixelBufferGetBaseAddress(frame), Int32(tick * 8), CVPixelBufferGetDataSize(frame))
        CVPixelBufferUnlockBaseAddress(frame, [])
        guard pixels.append(frame, withPresentationTime: CMTime(value: Int64(tick), timescale: 30)) else {
            throw writer.error ?? ProbeError("Could not append frame")
        }
    }
    input.markAsFinished()
    writer.endSession(atSourceTime: CMTime(value: 1, timescale: 1))
    await writer.finishWriting()
    guard writer.status == .completed else { throw writer.error ?? ProbeError("Could not finish movie") }

    let asset = AVURLAsset(url: url)
    guard let track = try await asset.loadTracks(withMediaType: .video).first else {
        throw ProbeError("No video track")
    }
    let duration = try await asset.load(.duration)
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
    ])
    reader.add(output)
    guard reader.startReading() else { throw reader.error ?? ProbeError("Could not decode movie") }
    var decoded: [Int] = []
    while let sample = output.copyNextSampleBuffer() {
        decoded.append(Int((CMSampleBufferGetPresentationTimeStamp(sample).seconds * 30).rounded()))
    }
    guard reader.status == .completed, decoded == ticks, abs(duration.seconds - 1) < 0.001 else {
        throw reader.error ?? ProbeError("Unexpected timestamps \(decoded), duration \(duration.seconds)")
    }
    print("\(codec.rawValue) decoded \(decoded.count) frames with the expected gap in \(duration.seconds) s")
}

let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
var failed = false
for codec in [AVVideoCodecType.h264, .hevc] {
    do {
        try await probe(codec, in: directory)
    } catch {
        print("\(codec.rawValue) failed: \(error)")
        failed = true
    }
}
try FileManager.default.removeItem(at: directory)
if failed { exit(1) }
