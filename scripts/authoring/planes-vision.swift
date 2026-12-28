#!/usr/bin/env swift
// A local voxlet.planes/1 provider. Requires macOS 14+ and the Swift toolchain.
// The CLI owns the temporary directory. Never overwrite its source or masks.
import Foundation
import ImageIO
import UniformTypeIdentifiers
import Vision

let protocolID = "voxlet.planes/1"
typealias Pixel = SIMD4<UInt8>

struct Failure: Error, CustomStringConvertible {
    let description: String
    init(_ message: String) { description = message }
}

func log(_ text: String) {
    FileHandle.standardError.write(Data(("planes-vision: " + text + "\n").utf8))
}

struct Options: Decodable {
    let threshold: Float?
    let min_confidence: Float?
    let labels: [String]?
    let tile_size: UInt16?
}

struct Part: Codable {
    let id: String
    let role: String
    let mask: String
    let pivot: [Double]?
    var tile_size: UInt16?
    var channel: String?
}

struct Request: Decodable {
    let `protocol`: String
    let stage: String
    let source: String
    let size: [Int]
    let options: Options
    let parts: [Part]?
}

struct Masks: Encodable {
    let `protocol` = protocolID
    let parts: [Part]
}

struct Fills: Encodable {
    let `protocol` = protocolID
    let fills: [String: String]
}

struct Canvas {
    let directory: URL
    let width: Int
    let height: Int
    var count: Int { width * height }
    var rgba: CGBitmapInfo {
        CGBitmapInfo.byteOrder32Big.union(CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue))
    }

    func read(_ name: String) throws -> CGImage {
        let file = directory.appendingPathComponent(name).resolvingSymlinksInPath()
        guard file.deletingLastPathComponent().path == directory.path,
              let src = CGImageSourceCreateWithURL(file as CFURL, nil),
              let image = CGImageSourceCreateImageAtIndex(src, 0, nil),
              image.width == width, image.height == height else {
            throw Failure("expected an aligned workspace image for \(name)")
        }
        return image
    }

    func pixels(_ image: CGImage) throws -> [Pixel] {
        var result = [Pixel](repeating: .zero, count: count)
        try result.withUnsafeMutableBytes { bytes in
            guard let context = CGContext(data: bytes.baseAddress, width: width, height: height,
                bitsPerComponent: 8, bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: rgba.rawValue) else { throw Failure("cannot create RGBA canvas") }
            context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        }
        return result
    }

    func write(_ bytes: Data, to name: String, gray: Bool = false) throws {
        let channels = gray ? 1 : 4
        let space = gray ? CGColorSpaceCreateDeviceGray() : CGColorSpace(name: CGColorSpace.sRGB)!
        let encoded = NSMutableData()
        guard let provider = CGDataProvider(data: bytes as CFData),
              let image = CGImage(width: width, height: height, bitsPerComponent: 8,
                bitsPerPixel: channels * 8, bytesPerRow: width * channels, space: space,
                bitmapInfo: gray ? [] : rgba, provider: provider, decode: nil,
                shouldInterpolate: false, intent: .defaultIntent),
              let dst = CGImageDestinationCreateWithData(encoded, UTType.png.identifier as CFString, 1, nil)
        else { throw Failure("cannot create \(name) in the workspace") }
        CGImageDestinationAddImage(dst, image, nil)
        guard CGImageDestinationFinalize(dst) else { throw Failure("cannot save \(name)") }
        try (encoded as Data).write(to: directory.appendingPathComponent(name), options: .withoutOverwriting)
    }
}

struct Region {
    var pixels = 0
    var x = 0
    var y = 0
    var pivot: [Double] {
        [Double(x) / Double(pixels) + 0.5, Double(y) / Double(pixels) + 0.5]
    }
}

// Preserve isolated cutout edges. Only absorb unassigned pixels of a
// connected alpha island when one model instance already owns at least 90%
// and no second instance touches it. A shared opaque background is untouched.
func completeCutouts(_ owners: inout [Int], _ canvas: Canvas) {
    guard owners.contains(-1) else { return }
    var seen = [Bool](repeating: false, count: canvas.count)
    for seed in owners.indices where owners[seed] >= 0 && !seen[seed] {
        var queue = [seed], head = 0, owner = 0, unassigned = 0
        seen[seed] = true
        while head < queue.count {
            let i = queue[head]
            head += 1
            if owners[i] == 0 { unassigned += 1 }
            else if owner == 0 { owner = owners[i] }
            else if owners[i] != owner { owner = -1 }
            func visit(_ j: Int) {
                if !seen[j] && owners[j] >= 0 {
                    seen[j] = true
                    queue.append(j)
                }
            }
            if i % canvas.width > 0 { visit(i - 1) }
            if i % canvas.width + 1 < canvas.width { visit(i + 1) }
            if i >= canvas.width { visit(i - canvas.width) }
            if i + canvas.width < canvas.count { visit(i + canvas.width) }
        }
        if owner > 0 && unassigned * 10 <= queue.count {
            for i in queue { owners[i] = owner }
        }
    }
}

// Each visible source pixel has exactly one owner. Upscaled mattes can overlap
// along contours, so compare confidence before writing the binary masks.
func assign(_ buffer: CVPixelBuffer, to id: Int, canvas: Canvas, threshold: Float,
            owners: inout [Int], scores: inout [Float]) throws {
    guard CVPixelBufferGetWidth(buffer) == canvas.width,
          CVPixelBufferGetHeight(buffer) == canvas.height,
          CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_OneComponent32Float,
          CVPixelBufferLockBaseAddress(buffer, .readOnly) == kCVReturnSuccess
    else { throw Failure("Vision returned an unsupported instance mask") }
    defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
    guard let data = CVPixelBufferGetBaseAddress(buffer) else { throw Failure("mask has no data") }
    let stride = CVPixelBufferGetBytesPerRow(buffer)
    for y in 0..<canvas.height {
        let row = data.advanced(by: y * stride).assumingMemoryBound(to: Float.self)
        for x in 0..<canvas.width {
            let i = y * canvas.width + x
            if owners[i] >= 0 && row[x] >= threshold && row[x] > scores[i] {
                owners[i] = id
                scores[i] = row[x]
            }
        }
    }
}

@available(macOS 14, *)
func segment(_ image: CGImage, _ pixels: [Pixel], _ canvas: Canvas, _ options: Options) throws -> Masks {
    let threshold = options.threshold ?? 0.5
    let minimum = options.min_confidence ?? 0.1
    guard threshold > 0, threshold <= 1, (0...1).contains(minimum), options.tile_size != 0 else {
        throw Failure("expected threshold in (0,1], min_confidence in [0,1] and a positive tile_size")
    }
    let handler = VNImageRequestHandler(cgImage: image)
    let request = VNGenerateForegroundInstanceMaskRequest()
    try handler.perform([request])
    guard let observation = request.results?.first, !observation.allInstances.isEmpty else {
        throw Failure("Vision found no foreground. Supply reviewed masks with entity edit mode split.")
    }
    var owners = pixels.map { $0.w == 0 ? -1 : 0 }
    var scores = [Float](repeating: 0, count: canvas.count)
    for id in observation.allInstances {
        let mask = try observation.generateScaledMaskForImage(forInstances: IndexSet(integer: id), from: handler)
        try assign(mask, to: id, canvas: canvas, threshold: threshold, owners: &owners, scores: &scores)
    }
    completeCutouts(&owners, canvas)
    var regions = [Int: Region]()
    for (i, id) in owners.enumerated() where id >= 0 {
        regions[id, default: Region()].pixels += 1
        regions[id]!.x += i % canvas.width
        regions[id]!.y += i / canvas.width
    }
    let ids = regions.keys.filter { $0 != 0 }.sorted {
        let a = regions[$0]!.pivot, b = regions[$1]!.pivot
        return (a[0], a[1], $0) < (b[0], b[1], $1)
    }
    guard !ids.isEmpty else { throw Failure("no visible foreground survives the threshold") }

    var parts = [Part]()
    func add(_ id: Int, name: String, role: String, tile: UInt16? = nil) throws {
        let filename = "instance-\(id).png"
        let mask = owners.map { UInt8($0 == id ? 255 : 0) }
        try canvas.write(Data(mask), to: filename, gray: true)
        parts.append(Part(id: name, role: role, mask: filename, pivot: regions[id]!.pivot, tile_size: tile))
    }
    if regions[0] != nil {
        try add(0, name: "background", role: "background", tile: options.tile_size)
    }
    for (index, id) in ids.enumerated() {
        let crop = try observation.generateMaskedImage(ofInstances: IndexSet(integer: id),
            from: handler, croppedToInstancesExtent: true)
        let classifier = VNClassifyImageRequest()
        try VNImageRequestHandler(cvPixelBuffer: crop).perform([classifier])
        let labels = classifier.results ?? []
        // A depiction medium alone is not a useful name for a moving part.
        // An explicit vocabulary always takes precedence.
        let mediums = ["art", "illustrations", "painting", "drawing", "photography"]
        let match = labels.first {
            $0.confidence >= minimum &&
                (options.labels?.contains($0.identifier) ?? !mediums.contains($0.identifier))
        }
        let role = match?.identifier ?? "foreground"
        let label = role.lowercased().replacingOccurrences(of: "[^a-z0-9_]+", with: "_", options: .regularExpression)
        let name = "\(label)_\(index + 1)"
        let evidence = labels.prefix(5).map { "\($0.identifier) \(String(format: "%.3f", $0.confidence))" }
        log("\(name) has \(regions[id]!.pixels) visible pixels. Vision candidates: \(evidence.joined(separator: ", "))")
        try add(id, name: name, role: role)
    }
    return Masks(parts: parts)
}

// Reduce in premultiplied form, then reconstruct missing samples from the
// next coarser level. The w channel represents measured coverage, not color.
typealias Sample = SIMD4<Float>
func reconstruct(_ grid: inout [Sample], _ width: Int, _ height: Int) {
    if width == 1 && height == 1 {
        if grid[0].w > 0 { grid[0] /= grid[0].w }
        return
    }
    let w = (width + 1) / 2, h = (height + 1) / 2
    var coarse = [Sample](repeating: .zero, count: w * h)
    for i in grid.indices {
        let x = i % width, y = i / width
        // Replicate odd border pixels so opaque edge cells retain full weight.
        let factor: Float = (x == width - 1 && width % 2 != 0 ? 1 : 0.5)
                          * (y == height - 1 && height % 2 != 0 ? 1 : 0.5)
        coarse[y / 2 * w + x / 2] += grid[i] * factor
    }
    reconstruct(&coarse, w, h)
    for i in grid.indices where grid[i].w < 1 {
        let x = max(0, Float(i % width) / 2 - 0.25)
        let y = max(0, Float(i / width) / 2 - 0.25)
        let x0 = Int(x), x1 = min(w - 1, x0 + 1)
        let y0 = Int(y), y1 = min(h - 1, y0 + 1)
        let u = x - Float(x0), v = y - Float(y0)
        let top = coarse[y0 * w + x0] * (1 - u) + coarse[y0 * w + x1] * u
        let bottom = coarse[y1 * w + x0] * (1 - u) + coarse[y1 * w + x1] * u
        grid[i] += (top * (1 - v) + bottom * v) * (1 - grid[i].w)
    }
}

func backing(_ pixels: [Pixel], _ canvas: Canvas, _ parts: [Part]) throws -> Fills {
    let empty = Fills(fills: [:])
    guard let rear = parts.first, rear.role == "background", parts.count > 1 else { return empty }
    guard pixels.allSatisfy({ $0.w == 255 }) else {
        log("Transparent input. Keeping the cutout without a guessed backing.")
        return empty
    }
    func selection(_ part: Part) throws -> [Bool] {
        let mask = try canvas.pixels(canvas.read(part.mask))
        return mask.map { p in
            guard p.w >= 128 else { return false }
            if part.channel == "alpha" { return true }
            // RGB is premultiplied by the decoder. Compare against half alpha.
            return 2126 * Int(p.x) + 7152 * Int(p.y) + 722 * Int(p.z) >= 5000 * Int(p.w)
        }
    }
    let background = try selection(rear)
    var hidden = [Bool](repeating: false, count: canvas.count)
    for part in parts.dropFirst() {
        let visible = try selection(part)
        for i in visible.indices where visible[i] && !background[i] { hidden[i] = true }
    }
    // Keep a narrow margin off the segmented contour to avoid stretching
    // antialiased foreground colors across the entire estimate.
    var grid = [Sample](repeating: .zero, count: canvas.count)
    var measured = 0
    candidates: for i in background.indices where background[i] {
        let x = i % canvas.width
        for delta in 1...2 {
            let dy = delta * canvas.width
            if x >= delta && hidden[i - delta] || x + delta < canvas.width && hidden[i + delta]
                || i >= dy && hidden[i - dy] || i + dy < canvas.count && hidden[i + dy] {
                continue candidates
            }
        }
        grid[i] = Sample(pixels[i])
        grid[i].w = 1
        measured += 1
    }
    guard measured > 0 else { return empty }
    reconstruct(&grid, canvas.width, canvas.height)
    var output = [Pixel](repeating: .zero, count: canvas.count)
    var filled = 0
    for i in hidden.indices where hidden[i] {
        let rgb = grid[i]
        output[i] = Pixel(UInt8(clamping: Int(rgb.x.rounded())), UInt8(clamping: Int(rgb.y.rounded())),
            UInt8(clamping: Int(rgb.z.rounded())), 255)
        filled += 1
    }
    guard filled > 0 else { return empty }
    let name = "inferred-background.png"
    try canvas.write(output.withUnsafeBytes { Data($0) }, to: name)
    log("Estimated \(filled) hidden background pixels by local multiscale interpolation")
    return Fills(fills: [rear.id: name])
}

func run() throws {
    guard #available(macOS 14, *) else { throw Failure("macOS 14 or later is required") }
    guard CommandLine.arguments.count == 3 else { throw Failure("expected request.json and reply.json paths") }
    let input = URL(fileURLWithPath: CommandLine.arguments[1]).resolvingSymlinksInPath()
    let output = URL(fileURLWithPath: CommandLine.arguments[2])
    let request = try JSONDecoder().decode(Request.self, from: Data(contentsOf: input))
    guard request.protocol == protocolID, request.size.count == 2,
          request.size.allSatisfy({ (1...65535).contains($0) }),
          request.size[0] * request.size[1] <= 8_388_608 else { throw Failure("invalid protocol or canvas") }
    let canvas = Canvas(directory: input.deletingLastPathComponent(), width: request.size[0], height: request.size[1])
    let image = try canvas.read(request.source)
    let pixels = try canvas.pixels(image)
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys]
    let reply: Data
    switch request.stage {
    case "segment":
        reply = try encoder.encode(segment(image, pixels, canvas, request.options))
    case "inpaint":
        guard let parts = request.parts else { throw Failure("missing parts") }
        reply = try encoder.encode(backing(pixels, canvas, parts))
    default: throw Failure("unknown stage")
    }
    try reply.write(to: output, options: .withoutOverwriting)
}

do {
    try run()
} catch {
    log(String(describing: error))
    exit(1)
}
