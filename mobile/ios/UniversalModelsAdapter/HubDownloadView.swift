import SwiftUI

@MainActor
private final class HubForm: ObservableObject {
  @Published var repo = ""
  @Published var revision = "main"
  @Published var token = ""
  @Published var variant = ""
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
              ForEach(
                snapshot.siblings.filter {
                  $0.id.hasSuffix(".gguf") && ModelBundles.safePath($0.id)
                }
              ) {
                Text($0.id).tag($0.id)
              }
            }
            let selection = Result { try ModelBundles.selection(snapshot, variant: form.variant) }
            switch selection {
            case .success(let files):
              let bytes = files.compactMap(\.bytes).reduce(0, +)
              Text(
                "\(files.count) files · \(ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file))\(files.contains { $0.bytes == nil } ? " known" : "")"
              )
              Button("Download into library") {
                let variant = (form.variant as NSString).lastPathComponent
                let key = variant.isEmpty ? "checkpoint" : String(variant.prefix(100))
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
