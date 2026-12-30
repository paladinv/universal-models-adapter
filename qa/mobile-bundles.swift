import CryptoKit
import Foundation

@main
enum MobileBundleQA {
  static func check(_ success: Bool, _ message: String) throws {
    if !success { throw BundleFailure(message) }
  }

  static func rejects(_ work: () throws -> Void) throws {
    do { try work() } catch { return }
    throw BundleFailure("Rejected fixture unexpectedly passed")
  }

  static func main() async throws {
    let directory = URL(fileURLWithPath: CommandLine.arguments[1])
    let root = directory.appendingPathComponent(UUID().uuidString)
    let source = root.appendingPathComponent("checkpoints")
    let library = root.appendingPathComponent("library")
    let fm = FileManager.default
    try fm.createDirectory(at: source, withIntermediateDirectories: true)
    try fm.createDirectory(at: library, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: root) }
    func write(_ path: String, _ data: Data) throws {
      try data.write(to: source.appendingPathComponent(path))
    }

    let json = Data(#"{"w":{"dtype":"F32","shape":[1],"data_offsets":[0,4]}}"#.utf8)
    var count = UInt64(json.count).littleEndian
    var weights = withUnsafeBytes(of: &count) { Data($0) }
    weights.append(json)
    weights.append(contentsOf: [0, 0, 0, 0])
    let names = ["model-00001-of-00002.safetensors", "model-00002-of-00002.safetensors"]
    for name in names { try write(name, weights) }
    try write("config.json", Data("{}".utf8))
    let index = "model.safetensors.index.json"
    try write(
      index, JSONSerialization.data(withJSONObject: ["weight_map": ["a": names[0], "b": names[1]]]))
    try write("ignored.py", Data("ignored".utf8))
    let paths = try ModelBundles.importedFiles(source)
    try check(paths.count == 4, "Sidecar or shard was lost, or executable code was included")
    try write("vae.safetensors", weights)
    try ModelBundles.validate(["vae.safetensors"]) { source.appendingPathComponent($0) }
    try write("uma-setup.json", JSONSerialization.data(withJSONObject: ["schema_version": 1, "components": [["files": ["vae.safetensors"], "optional": false]]]))
    try ModelBundles.validate(["vae.safetensors", "uma-setup.json"]) { source.appendingPathComponent($0) }
    try write("uma-setup.json", JSONSerialization.data(withJSONObject: ["schema_version": 1, "components": [["files": ["missing.safetensors"], "optional": false]]]))
    try rejects { try ModelBundles.validate(["vae.safetensors", "uma-setup.json"]) { source.appendingPathComponent($0) } }
    try fm.removeItem(at: source.appendingPathComponent("vae.safetensors"))
    try fm.removeItem(at: source.appendingPathComponent("uma-setup.json"))
    try ModelBundles.validate(paths) { source.appendingPathComponent($0) }
    try rejects {
      try ModelBundles.validate(paths.filter { $0 != names[1] }) {
        source.appendingPathComponent($0)
      }
    }
    try rejects {
      try ModelBundles.validate(paths + [names[0].uppercased()]) {
        source.appendingPathComponent($0)
      }
    }
    try write(
      index, JSONSerialization.data(withJSONObject: ["weight_map": ["a": "../outside.safetensors"]])
    )
    try rejects { try ModelBundles.validate(paths) { source.appendingPathComponent($0) } }
    try write(
      index, JSONSerialization.data(withJSONObject: ["weight_map": ["a": names[0], "b": names[1]]]))

    do {
      try await ModelBundles.withStage(library: library, name: "checkpoint", resume: true) {
        stage in
        try fm.copyItem(
          at: source.appendingPathComponent(names[0]), to: stage.appendingPathComponent(names[0]))
        throw URLError(.networkConnectionLost)
      }
      throw BundleFailure("Interrupted transfer unexpectedly succeeded")
    } catch is URLError {}
    try check(
      !fm.fileExists(atPath: library.appendingPathComponent("checkpoint").path),
      "Partial bundle became visible")
    try await ModelBundles.withStage(library: library, name: "checkpoint", resume: true) { stage in
      try check(
        fm.fileExists(atPath: stage.appendingPathComponent(names[0]).path), "Checkpoint was lost")
      for path in paths where path != names[0] {
        try fm.copyItem(
          at: source.appendingPathComponent(path), to: stage.appendingPathComponent(path))
      }
      try ModelBundles.validate(paths) { stage.appendingPathComponent($0) }
    }
    let published = library.appendingPathComponent("checkpoint")
    try ModelBundles.validate(paths) { published.appendingPathComponent($0) }
    let original = try ModelBundles.sha256(published.appendingPathComponent(names[0]))
    try check(
      original == ModelBundles.sha256(source.appendingPathComponent(names[0])),
      "Published bytes changed")
    do {
      try await ModelBundles.withStage(library: library, name: "checkpoint") { _ in
        throw BundleFailure("Existing destination was passed to the writer")
      }
      throw BundleFailure("Existing checkpoint was overwritten")
    } catch let error as BundleFailure {
      try check(error.message.contains("already exists"), "The collision was not rejected")
    }
    print(
      "Passed staged publication, interrupted-transfer retry, collision, case, shard, and unsafe-index checks."
    )
  }
}
