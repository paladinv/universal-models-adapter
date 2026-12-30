package com.universalmodels.adapter

import android.content.ContentResolver
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import org.json.JSONObject
import java.io.InputStream
import java.io.OutputStream
import java.net.URL
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest
import java.text.Normalizer
import java.util.UUID
import javax.net.ssl.HttpsURLConnection

internal data class HubFile(val path: String, val bytes: Long?, val sha256: String?)
internal data class HubSnapshot(val revision: String, val license: String, val files: List<HubFile>)

internal object ModelBundles {
    private val extensions = setOf("gguf", "safetensors", "ckpt", "pt", "pth", "bin", "onnx", "yaml", "yml", "index", "json", "model", "txt", "jinja", "tiktoken", "vocab", "md", "bpe")
    private val splitName = Regex("(.*)-([0-9]{5})-of-([0-9]{5})\\.gguf")
    private val numberedSafe = Regex(".*-[0-9]{5}-of-[0-9]{5}\\.safetensors")
    private data class Part(val prefix: String, val index: Int, val total: Int)

    fun safePath(path: String) = path.split('/').all {
        it.isNotEmpty() && !it.startsWith('.') && it.toByteArray().size <= 255 &&
            '\\' !in it && ':' !in it && it.none(Char::isISOControl)
    }

    fun eligible(path: String): Boolean {
        val name = path.substringAfterLast('/')
        return name.substringAfterLast('.', "").lowercase() in extensions || name.uppercase().startsWith("LICENSE")
    }

    fun weight(path: String) = path.substringAfterLast('.').lowercase() in setOf("gguf", "safetensors", "ckpt", "pt", "pth", "bin", "onnx")
    fun isSplit(path: String) = splitName.matches(path)
    private fun split(path: String) = splitName.matchEntire(path)?.destructured?.let { (prefix, index, total) ->
        Part(prefix, index.toInt(), total.toInt())
    }

    fun selection(snapshot: HubSnapshot, variant: String): List<HubFile> {
        val supported = snapshot.files.filter { safePath(it.path) && eligible(it.path) }
        if (variant.startsWith("media:")) {
            val selected = org.json.JSONArray(variant.removePrefix("media:"))
            val names = (0 until selected.length()).map { selected.getString(it) }
            require(names.isNotEmpty() && names.distinct().size == names.size) { "Choose media files and required dependencies." }
            return names.map { name -> supported.firstOrNull { it.path == name } ?: error("Unsupported media file.") }
        }
        if (variant.isEmpty()) {
            return supported.filterNot { it.path.endsWith(".gguf", true) }.also { files ->
                require(files.any { it.path.endsWith(".safetensors", true) }) { "This revision has no SafeTensors checkpoint." }
            }
        }
        val selected = supported.firstOrNull { it.path == variant && it.path.endsWith(".gguf") }
            ?: error("Select a GGUF weight file.")
        val part = split(variant)
        val weights = if (part == null) listOf(selected) else supported.filter {
            val member = split(it.path)
            member != null && member.prefix == part.prefix && member.total == part.total
        }.also { files ->
            require(part.total > 0 && files.size == part.total &&
                files.mapNotNull { split(it.path)?.index }.toSet() == (1..part.total).toSet()
            ) { "The GGUF shard set is incomplete." }
        }
        val parent = variant.substringBeforeLast('/', "")
        return weights + supported.filter {
            it.path.substringBeforeLast('/', "") == parent &&
                (!weight(it.path) || it.path.substringAfterLast('/').startsWith("mmproj", true))
        }
    }

    fun validate(paths: Collection<String>, open: (String) -> InputStream, size: (String) -> Long?) {
        val canonical = paths.map { Normalizer.normalize(it, Normalizer.Form.NFC).lowercase() }
        require(paths.size <= 10_000 && paths.all(::safePath) && canonical.toSet().size == paths.size &&
            paths.any(::weight)) { "The folder has no supported weights or has conflicting paths." }
        val names = paths.toSet()
        val weights = paths.filter(::weight)
        for (path in weights) {
            checkCanceled()
            open(path).use { input ->
                val header = input.readN(8)
                require(header.size == 8) { "Truncated weights: $path" }
                if (path.endsWith(".gguf", true)) {
                    val version = ByteBuffer.wrap(header, 4, 4).order(ByteOrder.LITTLE_ENDIAN).int
                    require(String(header, 0, 4, Charsets.US_ASCII) == "GGUF" && version in 2..3 &&
                        input.readN(17).size == 17) { "Invalid GGUF header: $path" }
                } else if (!path.endsWith(".safetensors", true)) {
                    val valid = if (path.endsWith(".onnx", true)) header[0] == 8.toByte() else
                        header.take(4) == listOf(0x50.toByte(), 0x4b.toByte(), 3.toByte(), 4.toByte()) ||
                        (header[0] == 0x80.toByte() && header[1].toInt() in 2..5) ||
                        String(header, Charsets.US_ASCII) == "SQLite f"
                    require(valid && size(path)?.let { it > 16 } != false) { "Unrecognized media checkpoint container: $path" }
                } else {
                    val bytes = ByteBuffer.wrap(header).order(ByteOrder.LITTLE_ENDIAN).long
                    require(bytes in 2..16_777_216 && size(path)?.let { it - 8 >= bytes } != false) {
                        "Invalid SafeTensors header: $path"
                    }
                    val headerBytes = input.readN(bytes.toInt())
                    require(headerBytes.size.toLong() == bytes) { "Truncated SafeTensors header: $path" }
                    val tensors = JSONObject(headerBytes.toString(Charsets.UTF_8))
                    var lastByte = 0L
                    for (key in tensors.keys()) {
                        if (key == "__metadata__") continue
                        val offsets = tensors.getJSONObject(key).getJSONArray("data_offsets")
                        require(offsets.length() == 2 && offsets.getLong(0) in 0..offsets.getLong(1)) {
                            "Invalid tensor offsets: $path"
                        }
                        lastByte = maxOf(lastByte, offsets.getLong(1))
                    }
                    require(size(path)?.let { it - 8 - bytes == lastByte } != false) {
                        "Incomplete SafeTensors payload: $path"
                    }
                }
            }
        }
        for ((prefix, members) in paths.mapNotNull(::split).groupBy { it.prefix }) {
            val total = members.first().total
            require(total > 0 && members.size == total && members.all { it.total == total } &&
                members.map { it.index }.toSet() == (1..total).toSet()) { "Missing GGUF shards for $prefix." }
        }
        for (manifest in paths.filter { it.endsWith("uma-setup.json") || it.endsWith("model_index.json") }) {
            val value = open(manifest).use { JSONObject(it.readBounded(16_777_216)) }
            val parent = manifest.substringBeforeLast('/', "")
            val prefix = if (parent.isEmpty()) "" else "$parent/"
            if (manifest.endsWith("uma-setup.json")) {
                require(value.getInt("schema_version") == 1) { "Unsupported setup manifest." }
                val components = value.getJSONArray("components")
                require(components.length() > 0) { "Empty setup." }
                for (i in 0 until components.length()) {
                    val component = components.getJSONObject(i)
                    if (component.optBoolean("optional", false)) continue
                    val members = component.getJSONArray("files")
                    require(members.length() > 0) { "Empty required component." }
                    for (j in 0 until members.length()) {
                        val member = members.getString(j)
                        require(safePath(member) && prefix + member in names) { "A required setup component is missing." }
                    }
                }
            } else {
                for (name in value.keys()) {
                    if (name.startsWith('_')) continue
                    val pair = value.optJSONArray(name) ?: continue
                    if ((0 until pair.length()).all { pair.isNull(it) }) continue
                    require(safePath(name) && paths.any { it.startsWith(prefix + name + "/") }) { "Missing pipeline component: $name" }
                }
            }
        }
        val indexed = mutableSetOf<String>()
        for (index in paths.filter { it.endsWith(".safetensors.index.json") }) {
            val map = open(index).use { JSONObject(it.readBounded(16_777_216)).getJSONObject("weight_map") }
            require(map.length() > 0) { "Empty SafeTensors index: $index" }
            val parent = index.substringBeforeLast('/', "")
            for (key in map.keys()) {
                val member = map.getString(key)
                val target = if (parent.isEmpty()) member else "$parent/$member"
                require(safePath(member) && member.endsWith(".safetensors") && target in names) {
                    "Missing or unsafe shard referenced by $index."
                }
                indexed.add(target)
            }
        }
        for (path in weights.filter { it.endsWith(".safetensors", true) }) {
            require(!numberedSafe.matches(path) || path in indexed) {
                "The numbered SafeTensors shard needs a matching index."
            }
        }
    }
}

internal fun checkCanceled() {
    if (Thread.currentThread().isInterrupted) throw InterruptedException("Transfer canceled.")
}

private fun InputStream.readN(count: Int): ByteArray {
    val bytes = ByteArray(count)
    var position = 0
    while (position < count) {
        val read = read(bytes, position, count - position)
        if (read < 0) break
        position += read
    }
    return bytes.copyOf(position)
}

private fun InputStream.readBounded(limit: Int): String {
    val bytes = readN(limit + 1)
    require(bytes.size <= limit) { "Metadata is too large." }
    return bytes.toString(Charsets.UTF_8)
}

internal data class Integrity(val bytes: Long, val hash: String)

internal fun copyAndHash(input: InputStream, output: OutputStream? = null, expectedBytes: Long? = null): Integrity {
    val hash = MessageDigest.getInstance("SHA-256")
    val buffer = ByteArray(1024 * 1024)
    var total = 0L
    while (true) {
        checkCanceled()
        val count = input.read(buffer)
        if (count < 0) break
        total += count
        require(expectedBytes == null || total <= expectedBytes) { "Transfer exceeded the published length." }
        output?.write(buffer, 0, count)
        hash.update(buffer, 0, count)
    }
    require(expectedBytes == null || total == expectedBytes) { "Incomplete transfer." }
    return Integrity(total, hash.digest().joinToString("") { "%02x".format(it.toInt() and 255) })
}

internal class HubClient(val repo: String, private val token: String) {
    private val parts = repo.split('/').also {
        require(it.size == 2 && it.all { part -> Regex("[A-Za-z0-9][A-Za-z0-9._-]*").matches(part) }) {
            "Enter a Hugging Face repository as owner/name."
        }
    }

    private fun endpoint(path: List<String>, blobs: Boolean = false): URL {
        val url = Uri.Builder().scheme("https").authority("huggingface.co")
        path.forEach { url.appendPath(it) }
        if (blobs) url.appendQueryParameter("blobs", "true")
        return URL(url.build().toString())
    }

    private fun <T> get(initial: URL, read: (InputStream) -> T): T {
        var url = initial
        repeat(6) {
            checkCanceled()
            require(url.protocol == "https" && url.host.isNotBlank() && url.userInfo == null) { "Unsafe download redirect." }
            val connection = url.openConnection() as HttpsURLConnection
            try {
                connection.instanceFollowRedirects = false
                connection.connectTimeout = 20_000
                connection.readTimeout = 30_000
                if (url.host == "huggingface.co" && token.isNotBlank()) {
                    connection.setRequestProperty("Authorization", "Bearer $token")
                }
                val status = connection.responseCode
                if (status in setOf(301, 302, 303, 307, 308)) {
                    url = URL(url, connection.getHeaderField("Location") ?: error("Redirect has no location."))
                } else {
                    require(status == 200) { "Hugging Face returned HTTP $status." }
                    return connection.inputStream.use(read)
                }
            } finally {
                connection.disconnect()
            }
        }
        error("Too many download redirects.")
    }

    fun inspect(revision: String): HubSnapshot {
        require(Regex("[A-Za-z0-9][A-Za-z0-9._-]*").matches(revision)) { "Enter a branch, tag, or commit hash." }
        val body = get(endpoint(listOf("api", "models") + parts + listOf("revision", revision), true)) {
            JSONObject(it.readBounded(16_777_216))
        }
        val commit = body.getString("sha")
        require(Regex("[a-fA-F0-9]{40,64}").matches(commit)) { "The Hub did not return an immutable revision." }
        val tags = body.optJSONArray("tags")
        val licenseTag = tags?.let { (0 until it.length()).map(it::optString).firstOrNull { tag -> tag.startsWith("license:") } }
        val license = body.optJSONObject("cardData")?.opt("license") as? String ?: licenseTag?.removePrefix("license:") ?: "Unspecified"
        val siblings = body.getJSONArray("siblings")
        val files = (0 until siblings.length()).map { index ->
            val file = siblings.getJSONObject(index)
            val lfs = file.optJSONObject("lfs")
            val size = (lfs?.opt("size") as? Number ?: file.opt("size") as? Number)?.toLong()
            HubFile(file.getString("rfilename"), size, lfs?.opt("sha256") as? String)
        }
        return HubSnapshot(commit, license, files)
    }

    fun download(file: HubFile, revision: String, output: OutputStream): Integrity {
        require(ModelBundles.safePath(file.path)) { "Unsafe download path." }
        val url = endpoint(parts + listOf("resolve", revision) + file.path.split('/'))
        val integrity = get(url) { copyAndHash(it, output, file.bytes) }
        require(file.sha256 == null || integrity.hash.equals(file.sha256, true)) { "SHA-256 mismatch: ${file.path}" }
        return integrity
    }
}

internal class SafLibrary(private val provider: ContentResolver, private val tree: Uri) {
    internal data class Entry(val uri: Uri, val name: String, val directory: Boolean, val bytes: Long?)
    val root: Uri get() = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))

    fun name(uri: Uri): String = provider.query(uri, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
    } ?: error("Cannot read the provider’s document name.")

    fun read(uri: Uri) = provider.openInputStream(uri) ?: error("Cannot read selected document.")

    private fun write(uri: Uri) = provider.openOutputStream(uri, "w") ?: error("Provider could not open the staged file.")

    private fun children(parent: Uri): List<Entry> {
        val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getDocumentId(parent))
        val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE)
        return provider.query(uri, columns, null, null, null)?.use {
            buildList {
                while (it.moveToNext()) {
                    val child = DocumentsContract.buildDocumentUriUsingTree(tree, it.getString(0))
                    add(Entry(child, it.getString(1), it.getString(2) == Document.MIME_TYPE_DIR, if (it.isNull(3)) null else it.getLong(3)))
                }
            }
        } ?: error("Cannot list the selected folder.")
    }

    fun bundle(skipUnsupported: Boolean = true, parent: Uri = root): Map<String, Entry> {
        val entries = linkedMapOf<String, Entry>()
        val seen = mutableSetOf<Uri>()
        fun walk(folder: Uri, prefix: String, depth: Int) {
            require(depth < 64 && seen.add(folder)) { "The selected provider has an invalid directory tree." }
            for (entry in children(folder)) {
                checkCanceled()
                if (entry.name.startsWith('.')) continue
                val path = prefix + entry.name
                require('/' !in entry.name && ModelBundles.safePath(path)) { "Unsupported path in selected folder." }
                if (entry.directory) walk(entry.uri, "$path/", depth + 1)
                else if (!skipUnsupported || ModelBundles.eligible(path)) {
                    require(entries.put(path, entry) == null && entries.size <= 10_000) { "Duplicate or excessive model files." }
                }
            }
        }
        walk(parent, "", 0)
        return entries
    }

    private fun create(parent: Uri, mime: String, name: String): Uri {
        val created = DocumentsContract.createDocument(provider, parent, mime, name)
            ?: error("The selected provider cannot create a staged document.")
        if (name(created) != name) {
            runCatching { DocumentsContract.deleteDocument(provider, created) }
            error("The provider could not preserve the model filename.")
        }
        return created
    }

    private fun ensureAbsent(name: String) {
        require(children(root).none { it.name.equals(name, true) }) { "A model with this name already exists." }
    }

    private fun publish(stage: Uri, name: String) {
        checkCanceled()
        ensureAbsent(name)
        val published = DocumentsContract.renameDocument(provider, stage, name)
            ?: error("The provider could not publish the staged model.")
        if (name(published) != name) {
            runCatching { DocumentsContract.deleteDocument(provider, published) }
            error("The provider could not preserve the bundle name.")
        }
    }

    fun importWeight(source: Uri, name: String) {
        require('/' !in name && ModelBundles.safePath(name) && name.endsWith(".gguf", true) &&
            !ModelBundles.isSplit(name)) { "Use Import bundle folder for SafeTensors, MLX, or split GGUF." }
        ensureAbsent(name)
        val stage = create(root, "application/octet-stream", ".uma-${UUID.randomUUID()}")
        try {
            val copied = read(source).use { input -> write(stage).use { copyAndHash(input, it) } }
            require(read(stage).use { copyAndHash(it) } == copied) { "Copy verification failed." }
            ModelBundles.validate(listOf(name), { read(stage) }, { copied.bytes })
            publish(stage, name)
        } catch (error: Exception) {
            runCatching { DocumentsContract.deleteDocument(provider, stage) }
            throw error
        }
    }

    fun publishBundle(
        name: String,
        paths: List<String>,
        fill: (String, OutputStream) -> Integrity,
        progress: (String) -> Unit,
        resume: Map<String, HubFile>? = null,
    ) {
        require('/' !in name && ModelBundles.safePath(name)) { "Invalid bundle name." }
        require(paths.size <= 10_000 && paths.toSet().size == paths.size && paths.all(ModelBundles::safePath)) {
            "Unsupported or duplicate model paths."
        }
        ensureAbsent(name)
        val key = copyAndHash(name.byteInputStream()).hash
        val stageName = if (resume == null) ".uma-${UUID.randomUUID()}" else ".uma-download-$key"
        val existingStage = if (resume == null) null else children(root).singleOrNull { it.name == stageName }
        require(existingStage == null || existingStage.directory) { "Invalid download staging folder." }
        val stage = existingStage?.uri ?: create(root, Document.MIME_TYPE_DIR, stageName)
        try {
            val directories = mutableMapOf("" to stage)
            val staged = mutableMapOf<String, Pair<Uri, Long>>()
            for ((index, path) in paths.withIndex()) {
                checkCanceled()
                progress("Transferring ${index + 1}/${paths.size}: $path")
                val parts = path.split('/')
                var parent = stage
                var prefix = ""
                for (part in parts.dropLast(1)) {
                    prefix += "$part/"
                    parent = directories.getOrPut(prefix) {
                        val prior = if (resume == null) null else children(parent).singleOrNull { it.name == part }
                        require(prior == null || prior.directory) { "Invalid staged directory." }
                        prior?.uri ?: create(parent, Document.MIME_TYPE_DIR, part)
                    }
                }
                val name = parts.last()
                val prior = if (resume == null) null else children(parent).singleOrNull { it.name == name }
                require(prior == null || !prior.directory) { "Invalid staged file." }
                if (prior != null) {
                    val expected = resume?.get(path)
                    val knownHash = expected?.sha256
                    if (knownHash != null) {
                        val saved = read(prior.uri).use { copyAndHash(it) }
                        if (knownHash.equals(saved.hash, true) && (expected.bytes == null || expected.bytes == saved.bytes)) {
                            staged[path] = prior.uri to saved.bytes
                            continue
                        }
                    }
                    require(DocumentsContract.deleteDocument(provider, prior.uri)) { "Cannot replace interrupted staged file." }
                }
                val file = create(parent, "application/octet-stream", name)
                val copied = write(file).use { fill(path, it) }
                require(read(file).use { copyAndHash(it) } == copied) { "Copy verification failed: $path" }
                staged[path] = file to copied.bytes
            }
            require(bundle(skipUnsupported = false, parent = stage).keys == paths.toSet()) {
                "Unexpected files in the model staging folder."
            }
            ModelBundles.validate(paths, { read(staged.getValue(it).first) }, { staged.getValue(it).second })
            publish(stage, name)
        } catch (error: Exception) {
            if (resume == null) runCatching { DocumentsContract.deleteDocument(provider, stage) }
            throw error
        }
    }
}
