import SwiftUI
import CryptoKit

@MainActor
private final class HubForm: ObservableObject {
  @Published var repo = ""
  @Published var revision = "main"
  @Published var token = ""
  @Published var variant = ""
  @Published var mediaFiles = Set<String>()
  @Published var snapshot: HubSnapshot?
  @Published var client: HubClient?
  @Published var busy = false
  @Published var error: String?

  func inspect() {
    let client = HubClient(repo: repo.trimmingCharacters(in: .whitespaces), token: token)
    let revision = revision.trimmingCharacters(in: .whitespaces)
    busy = true
    snapshot = nil
    error = nil
    Task {
      defer {
        busy = false
        token = ""
      }
      do {
        let data = try await client.snapshot(revision: revision)
        self.client = client
        self.variant =
          data.siblings.contains(where: { $0.id.hasSuffix(".safetensors") })
          ? ""
          : data.siblings.first(where: { $0.id.hasSuffix(".gguf") && ModelBundles.safePath($0.id) }
          )?.id ?? ""
        snapshot = data
      } catch { self.error = error.localizedDescription }
    }
  }
}

struct HubDownloadView: View {
  @Environment(\.dismiss) private var dismiss
  @StateObject private var form = HubForm()
  @ObservedObject var library: Library

  var body: some View {
    NavigationStack {
      Form {
        Section("Repository") {
          TextField("owner/model", text: $form.repo).textInputAutocapitalization(.never)
            .autocorrectionDisabled()
          TextField("Revision", text: $form.revision).textInputAutocapitalization(.never)
            .autocorrectionDisabled()
          SecureField("Access token (optional)", text: $form.token).textInputAutocapitalization(
            .never
          ).autocorrectionDisabled()
          Button("Inspect revision") { form.inspect() }.disabled(form.busy || form.repo.isEmpty)
          if form.busy { ProgressView() }
          if let error = form.error { Text(error).foregroundStyle(.red) }
        }
        if let snapshot = form.snapshot, let client = form.client {
          Section("Download selection") {
            Text("Commit \(snapshot.sha)").font(.caption).textSelection(.enabled)
            Text("License: \(snapshot.license)")
            Text(
              "Retry the same revision to reuse verified weight files. An interrupted file starts again."
            ).font(.caption)
            Picker("Model format or file", selection: $form.variant) {
              if snapshot.siblings.contains(where: { $0.id.hasSuffix(".safetensors") }) {
                Text("Complete SafeTensors / MLX bundle").tag("")
              }
              Text("Choose media components").tag("media")
              ForEach(
                snapshot.siblings.filter {
                  $0.id.hasSuffix(".gguf") && ModelBundles.safePath($0.id)
                }
              ) {
                Text($0.id).tag($0.id)
              }
            }
            if form.variant == "media" {
              Text("Select one precision and all required components, configuration, tokenizer files, and indexes.").font(.caption)
              ForEach(snapshot.siblings.filter { ModelBundles.safePath($0.id) && ModelBundles.eligible($0.id) }) { file in
                Toggle(file.id, isOn: Binding(get: { form.mediaFiles.contains(file.id) }, set: { selected in
                  if selected { form.mediaFiles.insert(file.id) } else { form.mediaFiles.remove(file.id) }
                }))
              }
            }
            let variant = form.variant == "media" ? "media:" + String(data: (try? JSONSerialization.data(withJSONObject: form.mediaFiles.sorted())) ?? Data("[]".utf8), encoding: .utf8)! : form.variant
            let selection = Result { try ModelBundles.selection(snapshot, variant: variant) }
            switch selection {
            case .success(let files):
              let bytes = files.compactMap(\.bytes).reduce(0, +)
              Text(
                "\(files.count) files · \(ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file))\(files.contains { $0.bytes == nil } ? " known" : "")"
              )
              Button("Download into library") {
                let key = variant.hasPrefix("media:") ? "media-" + SHA256.hash(data: Data(variant.utf8)).prefix(8).map { String(format: "%02x", $0) }.joined() : variant.isEmpty ? "checkpoint" : String((variant as NSString).lastPathComponent.prefix(100))
                let name =
                  client.repo.replacingOccurrences(of: "/", with: "--")
                  + "-" + snapshot.sha.prefix(12) + "-" + key
                library.download(
                  client: client, snapshot: snapshot, files: files, name: String(name))
                dismiss()
              }
            case .failure(let error):
              Text(error.localizedDescription).foregroundStyle(.secondary)
            }
          }
        }
      }.navigationTitle("Download model").toolbar {
        ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
      }
    }
  }
}
