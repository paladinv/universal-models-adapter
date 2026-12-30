import CryptoKit
import Foundation

struct BundleFailure: LocalizedError {
  let message: String
  init(_ message: String) { self.message = message }
  var errorDescription: String? { message }
}

struct HubFile: Decodable, Identifiable {
  struct LFS: Decodable {
    let size: Int64?
    let sha256: String?
  }
  let rfilename: String
  let size: Int64?
  let lfs: LFS?
  var id: String { rfilename }
  var bytes: Int64? { lfs?.size ?? size }
}

struct HubSnapshot: Decodable {
  struct Card: Decodable { let license: String? }
  let sha: String
  let siblings: [HubFile]
  let tags: [String]?
  let cardData: Card?
  enum CodingKeys: String, CodingKey { case sha, siblings, tags, cardData }
  init(from decoder: Decoder) throws {
    let values = try decoder.container(keyedBy: CodingKeys.self)
    sha = try values.decode(String.self, forKey: .sha)
    siblings = try values.decode([HubFile].self, forKey: .siblings)
    tags = try? values.decode([String].self, forKey: .tags)
    cardData = try? values.decode(Card.self, forKey: .cardData)
  }
  var license: String {
    cardData?.license ?? tags?.first { $0.hasPrefix("license:") }.map { String($0.dropFirst(8)) }
      ?? "Unspecified"
  }
}

enum ModelBundles {
  static func safePath(_ name: String) -> Bool {
    name.split(separator: "/", omittingEmptySubsequences: false).allSatisfy { part in
      !part.isEmpty && !part.hasPrefix(".") && part.utf8.count <= 255
        && !part.contains("\\") && !part.contains(":")
        && !part.unicodeScalars.contains { CharacterSet.controlCharacters.contains($0) }
    }
  }

  static func eligible(_ path: String) -> Bool {
    let url = URL(fileURLWithPath: path)
    return [
      "gguf", "safetensors", "ckpt", "pt", "pth", "bin", "onnx", "yaml", "yml", "index", "json", "model", "txt", "jinja", "tiktoken", "vocab", "md", "bpe",
    ]
    .contains(url.pathExtension.lowercased())
      || url.lastPathComponent.uppercased().hasPrefix("LICENSE")
  }

  static func weight(_ path: String) -> Bool {
    let path = path.lowercased()
    return ["gguf", "safetensors", "ckpt", "pt", "pth", "bin", "onnx"].contains((path as NSString).pathExtension)
  }

  static func split(_ name: String) -> (String, Int, Int)? {
    guard let range = name.range(of: #"-[0-9]{5}-of-[0-9]{5}\.gguf$"#, options: .regularExpression)
    else { return nil }
    let suffix = name[range].dropFirst().dropLast(5).components(separatedBy: "-of-")
    guard suffix.count == 2, let index = Int(suffix[0]), let total = Int(suffix[1])
    else { return nil }
    return (String(name[..<range.lowerBound]), index, total)
  }

  static func selection(_ snapshot: HubSnapshot, variant: String) throws -> [HubFile] {
    let supported = snapshot.siblings.filter { safePath($0.id) && eligible($0.id) }
    if variant.hasPrefix("media:") {
      guard let data = String(variant.dropFirst(6)).data(using: .utf8),
        let names = try JSONSerialization.jsonObject(with: data) as? [String],
        !names.isEmpty, Set(names).count == names.count,
        names.allSatisfy({ name in supported.contains(where: { $0.id == name }) })
      else { throw BundleFailure("Choose supported media files and dependencies.") }
      return names.compactMap { name in supported.first(where: { $0.id == name }) }
    }
    if variant.isEmpty {
      let files = supported.filter { !$0.id.lowercased().hasSuffix(".gguf") }
      guard files.contains(where: { $0.id.lowercased().hasSuffix(".safetensors") }) else {
        throw BundleFailure("This revision has no SafeTensors checkpoint.")
      }
      return files
    }
    guard let selected = supported.first(where: { $0.id == variant && $0.id.hasSuffix(".gguf") })
    else { throw BundleFailure("Select a GGUF weight file.") }
    var weights = [selected]
    if let (prefix, _, total) = split(variant) {
      weights = supported.filter {
        guard let other = split($0.id) else { return false }
        return other.0 == prefix && other.2 == total
      }
      guard total > 0, weights.count == total,
        Set(weights.compactMap { split($0.id)?.1 }) == Set(1...total)
      else { throw BundleFailure("The GGUF shard set is incomplete.") }
    }
    let parent = (variant as NSString).deletingLastPathComponent
    let metadata = supported.filter {
      ($0.id as NSString).deletingLastPathComponent == parent
        && (!weight($0.id)
          || ($0.id as NSString).lastPathComponent.lowercased().hasPrefix("mmproj"))
    }
    return weights + metadata
  }

  static func validate(_ paths: [String], open: (String) throws -> URL) throws {
    guard paths.count <= 10_000, paths.allSatisfy(safePath),
      Set(paths.map { $0.precomposedStringWithCanonicalMapping.lowercased() }).count == paths.count,
      paths.contains(where: weight)
    else { throw BundleFailure("The folder has no supported weights or has conflicting paths.") }
    let files = Set(paths)
    let weights = paths.filter(weight)
    for path in weights {
      try Task.checkCancellation()
      let url = try open(path)
      let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
      let file = try FileHandle(forReadingFrom: url)
      defer { try? file.close() }
      let header = try file.read(upToCount: 8) ?? Data()
      guard header.count == 8 else { throw BundleFailure("Truncated weights: \(path)") }
      if path.lowercased().hasSuffix(".gguf") {
        guard header.prefix(4) == Data("GGUF".utf8), [2, 3].contains(header[4]),
          header[5...7].allSatisfy({ $0 == 0 }), size > 24
        else { throw BundleFailure("Invalid GGUF header: \(path)") }
      } else if !path.lowercased().hasSuffix(".safetensors") {
        let valid = path.lowercased().hasSuffix(".onnx") ? header[0] == 8 :
          header.prefix(4) == Data([0x50, 0x4b, 3, 4]) ||
          (header[0] == 0x80 && (2...5).contains(header[1])) ||
          header == Data("SQLite f".utf8)
        guard valid, size > 16 else { throw BundleFailure("Unrecognized media checkpoint container: \(path)") }
      } else {
        let length = header.enumerated().reduce(UInt64(0)) {
          $0 | (UInt64($1.element) << ($1.offset * 8))
        }
        guard length > 1, length <= 16_777_216, size > 8, length <= UInt64(size - 8),
          let bytes = try file.read(upToCount: Int(length)), bytes.count == Int(length),
          let tensors = try JSONSerialization.jsonObject(with: bytes) as? [String: Any]
        else { throw BundleFailure("Invalid SafeTensors header: \(path)") }
        var lastByte: UInt64 = 0
        for (key, value) in tensors where key != "__metadata__" {
          guard let tensor = value as? [String: Any],
            let offsets = tensor["data_offsets"] as? [UInt64],
            offsets.count == 2, offsets[0] <= offsets[1]
          else { throw BundleFailure("Invalid tensor offsets: \(path)") }
          lastByte = max(lastByte, offsets[1])
        }
        guard lastByte == UInt64(size - 8) - length else {
          throw BundleFailure("Incomplete SafeTensors payload: \(path)")
        }
      }
    }
    for (prefix, members) in Dictionary(grouping: paths.compactMap(split), by: { $0.0 }) {
      let total = members[0].2
      guard total > 0, members.count == total, members.allSatisfy({ $0.2 == total }),
        Set(members.map { $0.1 }) == Set(1...total)
      else { throw BundleFailure("Missing GGUF shards for \(prefix).") }
    }
    for manifest in paths.filter({ $0.hasSuffix("uma-setup.json") || $0.hasSuffix("model_index.json") }) {
      let url = try open(manifest)
      guard (try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? Int.max) <= 16_777_216,
        let value = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any]
      else { throw BundleFailure("Invalid setup or pipeline manifest.") }
      let parent = (manifest as NSString).deletingLastPathComponent
      let prefix = parent.isEmpty ? "" : parent + "/"
      if manifest.hasSuffix("uma-setup.json") {
        guard value["schema_version"] as? Int == 1, let components = value["components"] as? [[String: Any]], !components.isEmpty else { throw BundleFailure("Unsupported setup manifest.") }
        for component in components where component["optional"] as? Bool != true {
          guard let members = component["files"] as? [String], !members.isEmpty,
            members.allSatisfy({ safePath($0) && files.contains(prefix + $0) })
          else { throw BundleFailure("A required setup component is missing.") }
        }
      } else {
        for (name, item) in value where !name.hasPrefix("_") {
          guard let pair = item as? [Any], pair.contains(where: { !($0 is NSNull) }) else { continue }
          guard safePath(name), paths.contains(where: { $0.hasPrefix(prefix + name + "/") }) else { throw BundleFailure("Missing pipeline component: \(name)") }
        }
      }
    }
    let indexPaths = paths.filter { $0.hasSuffix(".safetensors.index.json") }
    var indexed = Set<String>()
    for path in indexPaths {
      let url = try open(path)
      guard (try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? Int.max) <= 16_777_216,
        let object = try JSONSerialization.jsonObject(with: Data(contentsOf: url))
          as? [String: Any],
        let map = object["weight_map"] as? [String: String], !map.isEmpty
      else { throw BundleFailure("Invalid SafeTensors index: \(path)") }
      let parent = (path as NSString).deletingLastPathComponent
      for member in Set(map.values) {
        let target = parent.isEmpty ? member : parent + "/" + member
        guard safePath(member), member.hasSuffix(".safetensors"), files.contains(target) else {
          throw BundleFailure("Missing or unsafe shard referenced by \(path).")
        }
        indexed.insert(target)
      }
    }
    for path in weights where path.hasSuffix(".safetensors") {
      if path.range(of: #"-[0-9]{5}-of-[0-9]{5}\.safetensors$"#, options: .regularExpression)
        != nil,
        !indexed.contains(path)
      {
        throw BundleFailure("The numbered SafeTensors shard needs a matching index.")
      }
    }
  }

  static func importedFiles(_ source: URL) throws -> [String] {
    let keys: Set<URLResourceKey> = [.isDirectoryKey, .isRegularFileKey, .isSymbolicLinkKey]
    var traversalError: Error?
    guard
      let it = FileManager.default.enumerator(
        at: source, includingPropertiesForKeys: Array(keys), options: [.skipsHiddenFiles],
        errorHandler: { _, error in
          traversalError = error
          return false
        })
    else { throw BundleFailure("Cannot read the selected folder.") }
    var paths: [String] = []
    for case let item as URL in it {
      try Task.checkCancellation()
      let values = try item.resourceValues(forKeys: keys)
      guard !((values.isSymbolicLink ?? false)) else {
        throw BundleFailure(
          "Bundle contains a symbolic link. Select an exported copy of the checkpoint.")
      }
      let path = String(item.path.dropFirst(source.path.count + 1))
      if !safePath(path) { throw BundleFailure("Unsupported file path: \(path)") }
      if values.isRegularFile == true && eligible(path) { paths.append(path) }
      guard paths.count <= 10_000 else { throw BundleFailure("Too many model files.") }
    }
    if let traversalError { throw traversalError }
    return paths.sorted()
  }

  static func withStage(
    library: URL, name: String, resume: Bool = false, populate: (URL) async throws -> Void
  ) async throws {
    guard safePath(name), !name.contains("/") else { throw BundleFailure("Invalid bundle name.") }
    let fm = FileManager.default
    let target = library.appendingPathComponent(name)
    let key = SHA256.hash(data: Data(name.utf8)).map { String(format: "%02x", $0) }.joined()
    let stage = library.appendingPathComponent(
      resume ? ".uma-download-" + key : ".uma-\(UUID().uuidString)")
    guard !fm.fileExists(atPath: target.path) else {
      throw BundleFailure("A bundle with this name already exists.")
    }
    if resume, fm.fileExists(atPath: stage.path) {
      let type = try stage.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
      guard type.isDirectory == true, type.isSymbolicLink != true else {
        throw BundleFailure("The download staging path is invalid.")
      }
      _ = try importedFiles(stage)
    } else {
      try fm.createDirectory(at: stage, withIntermediateDirectories: false)
    }
    defer { if !resume { try? fm.removeItem(at: stage) } }
    try await populate(stage)
    try Task.checkCancellation()
    try fm.moveItem(at: stage, to: target)
  }

  static func sha256(_ url: URL) throws -> String {
    let file = try FileHandle(forReadingFrom: url)
    defer { try? file.close() }
    var hash = SHA256()
    while let data = try file.read(upToCount: 1_048_576), !data.isEmpty {
      try Task.checkCancellation()
      hash.update(data: data)
    }
    return hash.finalize().map { String(format: "%02x", $0) }.joined()
  }
}

final class HubRedirects: NSObject, URLSessionTaskDelegate, Sendable {
  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse,
    newRequest request: URLRequest, completionHandler: @escaping @Sendable (URLRequest?) -> Void
  ) {
    guard request.url?.scheme == "https", request.url?.user == nil, request.url?.password == nil
    else {
      completionHandler(nil)
      return
    }
    var sanitized = request
    if request.url?.host != "huggingface.co" {
      sanitized.setValue(nil, forHTTPHeaderField: "Authorization")
    }
    completionHandler(sanitized)
  }
}

struct HubClient {
  let repo: String
  let token: String
  private let session = URLSession(
    configuration: .ephemeral, delegate: HubRedirects(), delegateQueue: nil)

  func request(_ path: [String], blobs: Bool = false) throws -> URLRequest {
    let parts = repo.split(separator: "/", omittingEmptySubsequences: false)
    guard parts.count == 2,
      parts.allSatisfy({
        $0.range(of: #"^[A-Za-z0-9][A-Za-z0-9._-]*$"#, options: .regularExpression) != nil
      })
    else { throw BundleFailure("Enter a Hugging Face repository as owner/name.") }
    var url = URL(string: "https://huggingface.co")!
    for part in path { url.appendPathComponent(part) }
    if blobs { url.append(queryItems: [URLQueryItem(name: "blobs", value: "true")]) }
    var request = URLRequest(url: url, timeoutInterval: 90)
    if !token.isEmpty { request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
    return request
  }

  func snapshot(revision: String) async throws -> HubSnapshot {
    guard revision.range(of: #"^[A-Za-z0-9][A-Za-z0-9._-]*$"#, options: .regularExpression) != nil
    else { throw BundleFailure("Enter a branch, tag, or commit hash.") }
    let (data, response) = try await session.data(
      for: request(
        ["api", "models"] + repo.components(separatedBy: "/") + ["revision", revision], blobs: true)
    )
    try check(response)
    guard data.count <= 16_777_216 else { throw BundleFailure("Repository metadata is too large.") }
    let snapshot = try JSONDecoder().decode(HubSnapshot.self, from: data)
    guard snapshot.sha.range(of: #"^[a-fA-F0-9]{40,64}$"#, options: .regularExpression) != nil
    else { throw BundleFailure("The Hub did not return an immutable revision.") }
    return snapshot
  }

  func download(_ file: HubFile, revision: String, destination: URL) async throws {
    guard ModelBundles.safePath(file.id) else { throw BundleFailure("Unsafe download path.") }
    if let digest = file.lfs?.sha256 {
      guard digest.range(of: #"^[a-fA-F0-9]{64}$"#, options: .regularExpression) != nil
      else { throw BundleFailure("Invalid published SHA-256.") }
    }
    if FileManager.default.fileExists(atPath: destination.path) {
      let values = try destination.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey])
      guard values.isRegularFile == true, values.isSymbolicLink != true else {
        throw BundleFailure("Invalid staged file: \(file.id)")
      }
      if let expected = file.lfs?.sha256,
        try ModelBundles.sha256(destination) == expected.lowercased()
      {
        return
      }
      try FileManager.default.removeItem(at: destination)
    }
    let (temporary, response) = try await session.download(
      for: request(
        repo.components(separatedBy: "/") + ["resolve", revision]
          + file.id.components(separatedBy: "/")))
    defer { try? FileManager.default.removeItem(at: temporary) }
    try check(response)
    let bytes = try temporary.resourceValues(forKeys: [.fileSizeKey]).fileSize
    if let expected = file.bytes, Int64(bytes ?? -1) != expected {
      throw BundleFailure("Incomplete download: \(file.id)")
    }
    let hash = try ModelBundles.sha256(temporary)
    if let expected = file.lfs?.sha256, hash != expected.lowercased() {
      throw BundleFailure("SHA-256 mismatch: \(file.id)")
    }
    try FileManager.default.createDirectory(
      at: destination.deletingLastPathComponent(), withIntermediateDirectories: true)
    try FileManager.default.copyItem(at: temporary, to: destination)
    guard try ModelBundles.sha256(destination) == hash else {
      throw BundleFailure("The provider did not preserve the downloaded bytes.")
    }
  }

  private func check(_ response: URLResponse) throws {
    guard let status = (response as? HTTPURLResponse)?.statusCode, status == 200 else {
      throw BundleFailure(
        "Hugging Face returned HTTP \((response as? HTTPURLResponse)?.statusCode ?? 0).")
    }
  }
}
