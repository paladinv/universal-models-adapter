import CryptoKit
import Security
import SwiftUI
import UniformTypeIdentifiers

@main
struct UniversalModelsAdapterApp: App {
  var body: some Scene { WindowGroup { MainView() } }
}

struct LocalModel: Identifiable {
  let url: URL
  let bytes: Int64
  var id: URL { url }
  var name: String { url.lastPathComponent }
  var format: String { url.lastPathComponent == "uma-setup.json" ? "Complete media setup" : url.pathExtension.uppercased() }
}

@MainActor
final class Library: ObservableObject {
  @Published var folder: URL?
  @Published var models: [LocalModel] = []
  @Published var status = "Select a folder in Files to begin."
  @Published var busy = false
  private var transfer: Task<String, Error>?
  @Published var transferring = false
  private let bookmarkKey = "uma.library.bookmark"

  init() {
    if let data = UserDefaults.standard.data(forKey: bookmarkKey) {
      var stale = false
      if let url = try? URL(
        resolvingBookmarkData: data, options: [.withoutUI], relativeTo: nil,
        bookmarkDataIsStale: &stale), !stale
      {
        folder = url
        refresh()
      } else {
        status = "Choose your library folder again to restore access."
      }
    }
  }
  func choose(_ url: URL) {
    let accessed = url.startAccessingSecurityScopedResource()
    defer { if accessed { url.stopAccessingSecurityScopedResource() } }
    do {
      let data = try url.bookmarkData(
        options: .minimalBookmark, includingResourceValuesForKeys: nil, relativeTo: nil)
      UserDefaults.standard.set(data, forKey: bookmarkKey)
      folder = url
      refresh()
    } catch { status = error.localizedDescription }
  }
  func refresh(completion: String? = nil) {
    guard let folder, !busy else { return }
    busy = true
    Task {
      let result = await Task.detached { () -> Result<[LocalModel], Error> in
        let accessing = folder.startAccessingSecurityScopedResource()
        defer { if accessing { folder.stopAccessingSecurityScopedResource() } }
        do {
          let keys: [URLResourceKey] = [.isRegularFileKey, .fileSizeKey]
          guard
            let files = FileManager.default.enumerator(
              at: folder, includingPropertiesForKeys: keys, options: [.skipsHiddenFiles])
          else { throw CocoaError(.fileReadNoPermission) }
          var list: [LocalModel] = []
          for case let url as URL in files
          where ModelBundles.weight(url.lastPathComponent) || url.lastPathComponent == "uma-setup.json" {
            let values = try url.resourceValues(forKeys: Set(keys))
            if values.isRegularFile == true {
              list.append(LocalModel(url: url, bytes: Int64(values.fileSize ?? 0)))
            }
          }
          return .success(
            list.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending })
        } catch { return .failure(error) }
      }.value
      switch result {
      case .success(let found):
        models = found
        status = completion ?? "\(found.count) model weight files"
      case .failure(let error):
        status = error.localizedDescription
        models = []
      }
      busy = false
    }
  }
  func cancelTransfer() {
    transfer?.cancel()
  }

  func importFile(_ source: URL) {
    performTransfer { library, report in
      report("Verifying selected model…")
      let name = source.lastPathComponent
      guard name.lowercased().hasSuffix(".gguf"), ModelBundles.safePath(name),
        ModelBundles.split(name) == nil
      else { throw BundleFailure("Use Import bundle folder for SafeTensors, MLX, or split GGUF.") }
      let access = source.startAccessingSecurityScopedResource()
      defer { if access { source.stopAccessingSecurityScopedResource() } }
      let stage = library.appendingPathComponent(".uma-\(UUID().uuidString)")
      defer { try? FileManager.default.removeItem(at: stage) }
      try FileManager.default.copyItem(at: source, to: stage)
      try ModelBundles.validate([name]) { _ in stage }
      guard try ModelBundles.sha256(source) == ModelBundles.sha256(stage) else {
        throw BundleFailure("Copy verification failed.")
      }
      try Task.checkCancellation()
      try FileManager.default.moveItem(at: stage, to: library.appendingPathComponent(name))
      return "Imported \(name)"
    }
  }

  func importBundle(_ source: URL) {
    performTransfer { library, report in
      let access = source.startAccessingSecurityScopedResource()
      defer { if access { source.stopAccessingSecurityScopedResource() } }
      let sourcePath = source.resolvingSymlinksInPath().path
      let libraryPath = library.resolvingSymlinksInPath().path
      guard sourcePath != libraryPath, !libraryPath.hasPrefix(sourcePath + "/") else {
        throw BundleFailure("Choose a source folder that does not contain the library.")
      }
      let paths = try ModelBundles.importedFiles(source)
      try ModelBundles.validate(paths) { source.appendingPathComponent($0) }
      try await ModelBundles.withStage(library: library, name: source.lastPathComponent) { stage in
        for (index, path) in paths.enumerated() {
          try Task.checkCancellation()
          report("Copying \(index + 1)/\(paths.count): \(path)")
          let input = source.appendingPathComponent(path)
          let output = stage.appendingPathComponent(path)
          try FileManager.default.createDirectory(
            at: output.deletingLastPathComponent(), withIntermediateDirectories: true)
          try FileManager.default.copyItem(at: input, to: output)
          guard try ModelBundles.sha256(input) == ModelBundles.sha256(output) else {
            throw BundleFailure("Copy verification failed: \(path)")
          }
        }
        try ModelBundles.validate(paths) { stage.appendingPathComponent($0) }
      }
      return "Imported bundle \(source.lastPathComponent)"
    }
  }

  func download(client: HubClient, snapshot: HubSnapshot, files: [HubFile], name: String) {
    performTransfer { library, report in
      try await ModelBundles.withStage(library: library, name: name, resume: true) { stage in
        for (index, file) in files.enumerated() {
          try Task.checkCancellation()
          report("Downloading \(index + 1)/\(files.count): \(file.id)")
          try await client.download(
            file, revision: snapshot.sha, destination: stage.appendingPathComponent(file.id))
        }
        let paths = files.map(\.id)
        guard Set(try ModelBundles.importedFiles(stage)) == Set(paths) else {
          throw BundleFailure("Unexpected files in the download staging folder.")
        }
        try ModelBundles.validate(paths) { stage.appendingPathComponent($0) }
      }
      return "Downloaded bundle \(name)"
    }
  }

  private func performTransfer(
    _ work: @escaping @Sendable (URL, @escaping @Sendable (String) -> Void) async throws -> String
  ) {
    guard let folder, !busy else { return }
    busy = true
    transferring = true
    status = "Preparing transfer…"
    let report: @Sendable (String) -> Void = { [weak self] message in
      Task { @MainActor in
        if self?.transferring == true { self?.status = message }
      }
    }
    let operation = Task.detached {
      let access = folder.startAccessingSecurityScopedResource()
      defer { if access { folder.stopAccessingSecurityScopedResource() } }
      return try await work(folder, report)
    }
    transfer = operation
    Task {
      let result = await operation.result
      transfer = nil
      transferring = false
      busy = false
      switch result {
      case .success(let message): refresh(completion: message)
      case .failure(let error):
        status =
          error is CancellationError || (error as? URLError)?.code == .cancelled
          ? "Transfer canceled." : error.localizedDescription
      }
    }
  }
}

struct RemoteMedia: Decodable { let modality: String; let role: String; let family: String? }
struct RemoteModel: Decodable, Identifiable {
  let id: String
  let name: String
  let format: String
  let bytes: Int64
  let media: RemoteMedia?
}
struct RemoteJob: Decodable, Identifiable {
  let id: String
  let state: String
  let model: RemoteModel
}
struct RemoteSetup: Decodable, Identifiable { let id: String; let name: String; let modality: String; let family: String }
struct RemoteSetupCheck: Decodable { let ready: Bool; let issues: [String]; let unknown: [String] }
struct RemoteSetupEntry: Decodable { let setup: RemoteSetup; let check: RemoteSetupCheck }
struct RemoteGeneration: Decodable, Identifiable { let id: String; let setup: RemoteSetup; let runtime: String; let state: String }
struct RemoteMediaOverview: Decodable { let setups: [RemoteSetupEntry]; let jobs: [RemoteGeneration] }
struct RemoteCatalog: Decodable {
  let models: [RemoteModel]
  let jobs: [RemoteJob]
  let media: RemoteMediaOverview?
}
struct PairResponse: Decodable { let token: String }

final class CredentialVault {
  private let service = "com.universalmodels.adapter.desktop"
  func put(_ token: String, for endpoint: String) throws {
    let query: [String: Any] = [
      kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
      kSecAttrAccount as String: endpoint,
    ]
    SecItemDelete(query as CFDictionary)
    var item = query
    item[kSecValueData as String] = Data(token.utf8)
    item[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
    guard SecItemAdd(item as CFDictionary, nil) == errSecSuccess else {
      throw CocoaError(.fileWriteNoPermission)
    }
  }
  func token(for endpoint: String) -> String? {
    let query: [String: Any] = [
      kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
      kSecAttrAccount as String: endpoint, kSecReturnData as String: true,
      kSecMatchLimit as String: kSecMatchLimitOne,
    ]
    var result: CFTypeRef?
    guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
      let data = result as? Data
    else { return nil }
    return String(data: data, encoding: .utf8)
  }
  func remove(_ endpoint: String) {
    SecItemDelete(
      [
        kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
        kSecAttrAccount as String: endpoint,
      ] as CFDictionary)
  }
}

@MainActor
final class Companion: ObservableObject {
  @Published var endpoint = ""
  @Published var code = ""
  @Published var models: [RemoteModel] = []
  @Published var jobs: [RemoteJob] = []
  @Published var mediaSetups: [RemoteSetupEntry] = []
  @Published var mediaJobs: [RemoteGeneration] = []
  @Published var status = "Pair with the HTTPS address of your desktop on LAN or private VPN."
  @Published var busy = false
  private let vault = CredentialVault()
  func request(path: String, body: [String: String]? = nil, authenticated: Bool = true) async throws
    -> Data
  {
    guard let base = URL(string: endpoint), base.scheme == "https", base.host != nil,
      base.user == nil, base.password == nil
    else { throw URLError(.badURL) }
    let url = base.appendingPathComponent(path)
    var request = URLRequest(url: url, timeoutInterval: 20)
    if let body {
      request.httpMethod = "POST"
      request.httpBody = try JSONSerialization.data(withJSONObject: body)
      request.setValue("application/json", forHTTPHeaderField: "Content-Type")
    }
    if authenticated {
      guard let token = vault.token(for: endpoint) else {
        throw URLError(.userAuthenticationRequired)
      }
      request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
    }
    let (data, response) = try await URLSession.shared.data(for: request)
    guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
      throw URLError(.badServerResponse)
    }
    return data
  }
  func pair() {
    work {
      let data = try await self.request(
        path: "v1/pair", body: ["code": self.code], authenticated: false)
      let pair = try JSONDecoder().decode(PairResponse.self, from: data)
      try self.vault.put(pair.token, for: self.endpoint)
      self.code = ""
      self.status = "Desktop paired"
      try await self.load()
    }
  }
  func load() async throws {
    let data = try await request(path: "v1/catalog")
    let catalog = try JSONDecoder().decode(RemoteCatalog.self, from: data)
    models = catalog.models
    jobs = catalog.jobs
    mediaSetups = catalog.media?.setups ?? []
    mediaJobs = catalog.media?.jobs ?? []
    status = "Connected to desktop"
  }
  func refresh() { work { try await self.load() } }
  func action(_ job: RemoteJob, _ action: String) {
    work {
      _ = try await self.request(path: "v1/request", body: ["job": job.id, "action": action])
      self.status = "Request sent. Confirm it on the desktop."
    }
  }
  func unpair() {
    work {
      _ = try? await self.request(path: "v1/revoke", body: [:])
      self.vault.remove(self.endpoint)
      self.models = []
      self.jobs = []
      self.mediaSetups = []
      self.mediaJobs = []
      self.status = "Pairing removed"
    }
  }
  private func work(_ operation: @escaping () async throws -> Void) {
    busy = true
    Task {
      defer { busy = false }
      do { try await operation() } catch { status = error.localizedDescription }
    }
  }
}

final class ViewState: ObservableObject {
  enum Picker { case library, weight, bundle }
  @Published var picker = Picker.library
  @Published var picking = false
  @Published var downloading = false
  func pick(_ purpose: Picker) {
    picker = purpose
    picking = true
  }
  @Published var query = ""
}

struct MainView: View {
  @StateObject private var library = Library()
  @StateObject private var companion = Companion()
  @StateObject private var viewState = ViewState()
  var body: some View {
    TabView {
      NavigationStack {
        List {
          Section {
            Label("Shared model library", systemImage: "externaldrive.connected.to.line.below")
              .font(.headline)
            Text(library.status).foregroundStyle(.secondary)
            Button("Choose library folder", systemImage: "folder") { viewState.pick(.library) }
              .disabled(library.busy)
            Button("Import GGUF file", systemImage: "doc.badge.plus") { viewState.pick(.weight) }
              .disabled(library.folder == nil || library.busy)
            Button("Import bundle folder", systemImage: "folder.badge.plus") {
              viewState.pick(.bundle)
            }
            .disabled(library.folder == nil || library.busy)
            Button("Download from Hugging Face", systemImage: "arrow.down.circle") {
              viewState.downloading = true
            }.disabled(library.folder == nil || library.busy)
            if library.transferring {
              Button("Cancel transfer", role: .cancel) { library.cancelTransfer() }
            }
            Button("Refresh", systemImage: "arrow.clockwise") { library.refresh() }.disabled(
              library.folder == nil || library.busy)
          }
          Section("Model files") {
            ForEach(
              library.models.filter {
                viewState.query.isEmpty || $0.name.localizedCaseInsensitiveContains(viewState.query)
              }
            ) { model in
              VStack(alignment: .leading, spacing: 6) {
                Text(model.name).font(.headline)
                Text(
                  "\(model.format) · \(ByteCountFormatter.string(fromByteCount:model.bytes,countStyle:.file))"
                ).font(.caption).foregroundStyle(.secondary)
                Text("Open from the selected folder using a compatible app's Files picker.").font(
                  .caption
                ).foregroundStyle(.secondary)
              }
            }
            if library.models.isEmpty {
              ContentUnavailableView(
                "No model files", systemImage: "cube.transparent",
                description: Text("Select a folder containing your models."))
            }
          }
        }.navigationTitle("Models").searchable(text: $viewState.query).overlay {
          if library.busy {
            ProgressView().padding().background(
              .regularMaterial, in: RoundedRectangle(cornerRadius: 12))
          }
        }
        .fileImporter(
          isPresented: $viewState.picking,
          allowedContentTypes: viewState.picker == .weight ? [.item] : [.folder]
        ) { result in
          switch result {
          case .success(let url):
            switch viewState.picker {
            case .library: library.choose(url)
            case .weight: library.importFile(url)
            case .bundle: library.importBundle(url)
            }
          case .failure(let error): library.status = error.localizedDescription
          }
        }
        .sheet(isPresented: $viewState.downloading) { HubDownloadView(library: library) }
      }.tabItem { Label("Models", systemImage: "cube.box") }
      NavigationStack {
        Form {
          Section("Desktop connection") {
            TextField("https://desktop:8443", text: $companion.endpoint).keyboardType(.URL)
              .textInputAutocapitalization(.never).autocorrectionDisabled()
            SecureField("Pairing code", text: $companion.code)
            Button("Pair desktop") { companion.pair() }.disabled(
              companion.busy || companion.code.isEmpty)
            Button("Refresh library") { companion.refresh() }.disabled(companion.busy)
            Button("Remove pairing", role: .destructive) { companion.unpair() }
            Text(companion.status).font(.caption).foregroundStyle(.secondary)
          }
          Section("Desktop media setups") {
            ForEach(companion.mediaSetups, id: \.setup.id) { entry in
              VStack(alignment: .leading) {
                Text(entry.setup.name)
                Text("\(entry.setup.modality) · \(entry.setup.family) · \(entry.check.ready ? "Ready for runtime validation" : "Needs attention")").font(.caption)
                ForEach(entry.check.issues + entry.check.unknown, id: \.self) { Text($0).font(.caption).foregroundStyle(.secondary) }
              }
            }
            ForEach(companion.mediaJobs) { job in
              Text("\(job.setup.name) · \(job.runtime) · \(job.state)").font(.caption)
            }
          }
          Section("Desktop models") {
            ForEach(companion.models) { model in
              VStack(alignment: .leading) {
                Text(model.name)
                if let media = model.media { Text("\(media.modality) · \(media.role) · \(media.family ?? "Unknown family")").font(.caption) }
                Text(ByteCountFormatter.string(fromByteCount: model.bytes, countStyle: .file)).font(
                  .caption
                ).foregroundStyle(.secondary)
              }
            }
          }
          Section("Migration jobs") {
            ForEach(companion.jobs) { job in
              VStack(alignment: .leading) {
                Text(job.model.name)
                Text(job.state.replacingOccurrences(of: "_", with: " ")).foregroundStyle(.secondary)
                if ["preview", "applying"].contains(job.state) {
                  Button("Request migration") { companion.action(job, "apply") }
                }
                if job.state == "awaiting_verification" {
                  Button("Request verified cleanup") { companion.action(job, "finalize") }
                }
                if ["preview", "applying", "awaiting_verification"].contains(job.state) {
                  Button("Request undo") { companion.action(job, "rollback") }
                }
              }
            }
          }
        }.navigationTitle("Desktop")
      }.tabItem { Label("Desktop", systemImage: "desktopcomputer") }
    }
  }
}
