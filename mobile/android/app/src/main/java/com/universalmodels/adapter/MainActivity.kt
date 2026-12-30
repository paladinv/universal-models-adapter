package com.universalmodels.adapter

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Bundle
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.text.InputType
import android.util.Base64
import android.view.Gravity
import android.view.WindowInsets
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject
import java.net.URL
import java.security.KeyStore
import java.security.MessageDigest
import java.util.concurrent.Executors
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import javax.net.ssl.HttpsURLConnection

class MainActivity : Activity() {
    private val dark = Color.rgb(16, 28, 33)
    private val panel = Color.rgb(27, 43, 48)
    private val mint = Color.rgb(150, 230, 200)
    private val bodyColor = Color.rgb(232, 240, 235)
    private val muted = Color.rgb(161, 184, 185)
    private val executor = Executors.newSingleThreadExecutor()
    private val prefs by lazy { getSharedPreferences("library", MODE_PRIVATE) }
    private lateinit var content: LinearLayout
    private lateinit var notice: TextView
    private var tree: Uri? = null
    private var endpoint = ""
    private var code = ""
    private var desktop = false
    private var catalog: JSONObject? = null
    private var transferring = false
    @Volatile private var transferThread: Thread? = null

    private data class Model(
        val name: String,
        val uri: Uri,
        val bytes: Long,
    )

    private var models = emptyList<Model>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        tree = prefs.getString("tree", null)?.let(Uri::parse)
        endpoint = prefs.getString("endpoint", "") ?: ""
        render()
        refreshLocal()
    }

    override fun onDestroy() {
        executor.shutdownNow()
        super.onDestroy()
    }

    private fun dp(n: Int) = (n * resources.displayMetrics.density).toInt()

    private fun label(
        value: String,
        size: Float = 15f,
        color: Int = bodyColor,
        bold: Boolean = false,
    ) = TextView(this).apply {
        text = value
        textSize = size
        setTextColor(color)
        if (bold)setTypeface(typeface, Typeface.BOLD)
        setPadding(0, dp(4), 0, dp(4))
    }

    private fun background(
        color: Int,
        radius: Int = 12,
    ) = GradientDrawable().apply {
        setColor(color)
        cornerRadius = dp(radius).toFloat()
    }

    private fun column() =
        LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(16), dp(16), dp(16))
        }

    private fun button(
        title: String,
        primary: Boolean = false,
        action: () -> Unit,
    ) = Button(this).apply {
        text = title
        isAllCaps = false
        setTextColor(if (primary) dark else bodyColor)
        background =
            background(if (primary) mint else Color.rgb(41, 61, 65))
        setPadding(dp(12), dp(12), dp(12), dp(12))
        setOnClickListener { action() }
        layoutParams =
            LinearLayout.LayoutParams(-1, dp(48)).apply { topMargin = dp(8) }
    }

    private fun card(title: String): LinearLayout =
        column().apply {
            background = background(panel)
            addView(label(title, 18f, bodyColor, true))
            layoutParams =
                LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(12) }
        }

    private fun render() {
        val root = column().apply { setBackgroundColor(dark) }
        root.setOnApplyWindowInsetsListener { view, insets ->
            val top =
                if (android.os.Build.VERSION.SDK_INT >=
                    30
                ) {
                    insets.getInsets(WindowInsets.Type.systemBars()).top
                } else {
                    insets.systemWindowInsetTop
                }
            val bottom =
                if (android.os.Build.VERSION.SDK_INT >=
                    30
                ) {
                    insets.getInsets(WindowInsets.Type.systemBars()).bottom
                } else {
                    insets.systemWindowInsetBottom
                }
            view.setPadding(dp(16), top + dp(10), dp(16), bottom + dp(10))
            insets
        }
        root.addView(label("UNIVERSAL MODELS", 12f, mint, true))
        root.addView(label(if (desktop)"Desktop companion" else "Shared library", 30f, bodyColor, true))
        val tabs =
            LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER
                addView(
                    button("Models", !desktop) {
                        desktop =
                            false
                        ;render()
                    },
                    LinearLayout.LayoutParams(0, dp(46), 1f),
                )
                addView(
                    button("Desktop", desktop) {
                        desktop = true
                        render()
                    },
                    LinearLayout.LayoutParams(0, dp(46), 1f),
                )
            }
        root.addView(tabs)
        notice = label("", 13f, muted)
        root.addView(notice)
        val scroll = ScrollView(this)
        content = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        scroll.addView(content)
        root.addView(scroll, LinearLayout.LayoutParams(-1, 0, 1f))
        setContentView(root)
        if (desktop) showDesktop() else showLibrary()
    }

    private fun showLibrary() {
        content.addView(
            card("Model library").apply {
                addView(label(tree?.toString() ?: "Choose a shared folder with the system file picker.", 13f, muted))
                addView(
                    button("Choose folder", true) {
                        if (transferring) return@button
                        startActivityForResult(
                            Intent(
                                Intent.ACTION_OPEN_DOCUMENT_TREE,
                            ).addFlags(
                                Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                                    Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION,
                            ),
                            1,
                        )
                    },
                )
                addView(button("Import GGUF file") {
                    if (requireLibrary()) {
                        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT)
                            .setType("*/*").addCategory(Intent.CATEGORY_OPENABLE)
                            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                        startActivityForResult(intent, 2)
                    }
                })
                addView(button("Import bundle folder") {
                    if (requireLibrary()) {
                        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                        startActivityForResult(intent, 3)
                    }
                })
                addView(button("Download from Hugging Face") { if (requireLibrary()) downloadDialog() })
                if (transferring) addView(button("Cancel transfer") { transferThread?.interrupt() })
                addView(button("Refresh") { refreshLocal() })
            },
        )
        content.addView(
            card("Model files (${models.size})").apply {
                if (models.isEmpty())addView(label("No model files found. Import a complete model or media setup folder.", 14f, muted))
                for (m in models) {
                    addView(label(m.name, 15f, bodyColor, true))
                    addView(
                        label(
                            android.text.format.Formatter
                                .formatFileSize(this@MainActivity, m.bytes),
                            12f,
                            muted,
                        ),
                    )
                    addView(
                        button("Open with compatible app") {
                            val intent =
                                Intent(
                                    Intent.ACTION_VIEW,
                                ).setDataAndType(m.uri, "application/octet-stream").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                            try {
                                startActivity(Intent.createChooser(intent, "Open model"))
                            } catch (
                                e: Exception,
                            ) {
                                message("No app can open this model directly. Use the shared folder in its file picker.")
                            }
                        },
                    )
                }
            },
        )
    }

    override fun onActivityResult(
        request: Int,
        result: Int,
        data: Intent?,
    ) {
        super.onActivityResult(request, result, data)
        if (result !=
            RESULT_OK
        ) {
            return
        }
        val uri =
            data?.data ?: return
        if (request ==
            1
        ) {
            try {
                val flags =
                    data.flags and (Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                contentResolver.takePersistableUriPermission(uri, flags)
                tree =
                    uri
                prefs.edit().putString("tree", uri.toString()).apply()
                refreshLocal()
            } catch (e: Exception) {
                message(e.message ?: "Permission unavailable")
            }
        } else if (request == 2) {
            importWeight(uri)
        } else if (request == 3) {
            importBundle(uri)
        }
    }

    private fun refreshLocal(completion: String? = null) {
        val root =
            tree ?: return
        work {
            val found = mutableListOf<Model>()
            val seen = mutableSetOf<String>()
            collect(root, DocumentsContract.getTreeDocumentId(root), found, seen)
            runOnUiThread {
                models =
                    found.sortedBy { it.name.lowercase() }
                ;render()
                message(completion ?: "${models.size} model files")
            }
        }
    }

    private fun collect(
        root: Uri,
        id: String,
        out: MutableList<Model>,
        seen: MutableSet<String>,
    ) {
        if (!seen.add(id))return
        val uri = DocumentsContract.buildChildDocumentsUriUsingTree(root, id)
        val columns =
            arrayOf(
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE,
                DocumentsContract.Document.COLUMN_SIZE,
            )
        contentResolver.query(uri, columns, null, null, null)?.use { cursor ->
            while (cursor.moveToNext()) {
                val child = cursor.getString(0)
                val name = cursor.getString(1)
                if (name.startsWith('.')) continue
                val mime = cursor.getString(2)
                if (mime ==
                    DocumentsContract.Document.MIME_TYPE_DIR
                ) {
                    collect(root, child, out, seen)
                } else if (ModelBundles.weight(name) || name == "uma-setup.json") {
                    out.add(Model(name, DocumentsContract.buildDocumentUriUsingTree(root, child), cursor.getLong(3)))
                }
            }
        }
    }

    private fun requireLibrary(): Boolean {
        if (transferring) {
            message("A transfer is already running.")
            return false
        }
        if (tree == null) {
            message("Choose a library folder first.")
            return false
        }
        return true
    }

    private fun importWeight(source: Uri) = transfer { library ->
        val name = library.name(source)
        library.importWeight(source, name)
        "Imported $name"
    }

    private fun importBundle(source: Uri) = transfer { library ->
        val sourceLibrary = SafLibrary(contentResolver, source)
        val sourceId = DocumentsContract.getDocumentId(sourceLibrary.root)
        val targetId = DocumentsContract.getDocumentId(library.root)
        require(source.authority != library.root.authority ||
            (sourceId != targetId && !targetId.startsWith("$sourceId/"))) {
            "Choose a source folder that does not contain the library."
        }
        val entries = sourceLibrary.bundle()
        ModelBundles.validate(entries.keys, { sourceLibrary.read(entries.getValue(it).uri) }, { entries.getValue(it).bytes })
        val name = sourceLibrary.name(sourceLibrary.root)
        library.publishBundle(name, entries.keys.sorted(), { path, output ->
            val entry = entries.getValue(path)
            sourceLibrary.read(entry.uri).use { copyAndHash(it, output, entry.bytes) }
        }, ::transferProgress)
        "Imported bundle $name"
    }

    private fun transferProgress(status: String) = runOnUiThread {
        if (!isDestroyed && transferring) message(status)
    }

    private fun transfer(action: (SafLibrary) -> String) {
        if (!requireLibrary()) return
        val selected = tree ?: return
        transferring = true
        render()
        message("Preparing transfer…")
        executor.execute {
            transferThread = Thread.currentThread()
            val result = try {
                action(SafLibrary(contentResolver, selected))
            } catch (error: Exception) {
                if (error is InterruptedException || Thread.currentThread().isInterrupted) {
                    "Transfer canceled."
                } else {
                    error.message ?: "Transfer failed."
                }
            } finally {
                transferThread = null
                Thread.interrupted()
            }
            runOnUiThread {
                if (!isDestroyed) {
                    transferring = false
                    render()
                    message(result)
                    if (result.startsWith("Imported ") || result.startsWith("Downloaded ")) refreshLocal(result)
                }
            }
        }
    }

    private fun downloadDialog() {
        val fields = column()
        val repository = EditText(this).apply { hint = "owner/model"; setSingleLine(true) }
        val revision = EditText(this).apply { hint = "Revision"; setText("main"); setSingleLine(true) }
        val token = EditText(this).apply {
            hint = "Access token (optional)"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
        }
        listOf(repository, revision, token).forEach(fields::addView)
        AlertDialog.Builder(this).setTitle("Download from Hugging Face").setView(fields)
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Inspect revision") { _, _ ->
                val repo = repository.text.toString().trim()
                val branch = revision.text.toString().trim()
                val secret = token.text.toString().trim()
                token.text.clear()
                work {
                    val client = HubClient(repo, secret)
                    val snapshot = client.inspect(branch)
                    runOnUiThread { if (!isDestroyed) chooseDownload(client, snapshot) }
                }
            }.show()
    }

    private fun chooseMediaFiles(client: HubClient, snapshot: HubSnapshot) {
        val files = snapshot.files.filter { ModelBundles.safePath(it.path) && ModelBundles.eligible(it.path) }
        val selected = BooleanArray(files.size)
        AlertDialog.Builder(this).setTitle("Choose one variant and all dependencies")
            .setMultiChoiceItems(files.map { it.path }.toTypedArray(), selected) { _, index, checked -> selected[index] = checked }
            .setNegativeButton("Cancel", null).setPositiveButton("Review") { _, _ ->
                val chosen = files.filterIndexed { index, _ -> selected[index] }
                if (chosen.isEmpty()) { message("Choose media weights and their required components."); return@setPositiveButton }
                val bytes = chosen.mapNotNull { it.bytes }.sum()
                AlertDialog.Builder(this).setTitle("Download media setup")
                    .setMessage("${chosen.size} files · ${android.text.format.Formatter.formatFileSize(this, bytes)} known\nLicense: ${snapshot.license}\nCommit: ${snapshot.revision}\nInclude the pipeline index, configs, tokenizers, and every required component. Generation memory depends on the full setup.")
                    .setNegativeButton("Cancel", null).setPositiveButton("Download") { _, _ ->
                        val digest = java.security.MessageDigest.getInstance("SHA-256").digest(chosen.joinToString("\n") { it.path }.toByteArray()).take(8).joinToString("") { "%02x".format(it) }
                        val name = client.repo.replace("/", "--") + "-" + snapshot.revision.take(12) + "-media-" + digest
                        transfer { library ->
                            val byPath = chosen.associateBy { it.path }
                            library.publishBundle(name, chosen.map { it.path }, { path, output -> client.download(byPath.getValue(path), snapshot.revision, output) }, ::transferProgress, resume = byPath)
                            "Downloaded media bundle $name"
                        }
                    }.show()
            }.show()
    }

    private fun chooseDownload(client: HubClient, snapshot: HubSnapshot) {
        val variants = buildList {
            add("media")
            if (snapshot.files.any { it.path.endsWith(".safetensors") }) add("")
            addAll(snapshot.files.map { it.path }.filter { it.endsWith(".gguf") && ModelBundles.safePath(it) })
        }
        if (variants.isEmpty()) {
            message("This revision has no supported weight files.")
            return
        }
        val names = variants.map { if (it == "media") "Choose media components" else it.ifEmpty { "Complete SafeTensors / MLX bundle" } }
        AlertDialog.Builder(this).setTitle("Choose weights").setItems(names.toTypedArray()) { _, index ->
            val variant = variants[index]
            if (variant == "media") { chooseMediaFiles(client, snapshot); return@setItems }
            val files = try { ModelBundles.selection(snapshot, variant) } catch (error: Exception) {
                message(error.message ?: "Invalid selection.")
                return@setItems
            }
            val bytes = files.mapNotNull { it.bytes }.sum()
            val size = android.text.format.Formatter.formatFileSize(this, bytes)
            val unknown = if (files.any { it.bytes == null }) " known" else ""
            AlertDialog.Builder(this).setTitle("Download ${files.size} files")
                .setMessage("$size$unknown\nLicense: ${snapshot.license}\nCommit: ${snapshot.revision}\nRetry the same revision to reuse verified weights.")
                .setNegativeButton("Cancel", null).setPositiveButton("Download") { _, _ ->
                    val key = variant.substringAfterLast('/').take(100).ifEmpty { "checkpoint" }
                    val name = client.repo.replace("/", "--") + "-" + snapshot.revision.take(12) + "-" + key
                    transfer { library ->
                        val byPath = files.associateBy { it.path }
                        library.publishBundle(name, files.map { it.path }, { path, output ->
                            client.download(byPath.getValue(path), snapshot.revision, output)
                        }, ::transferProgress, resume = byPath)
                        "Downloaded bundle $name"
                    }
                }.show()
        }.setNegativeButton("Cancel", null).show()
    }

    private fun showDesktop() {
        val address =
            EditText(this).apply {
                setText(endpoint)
                hint = "https://desktop:8443"
                inputType =
                    InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
                setSingleLine(true)
            }
        val pairing =
            EditText(this).apply {
                hint = "Pairing code"
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
                setSingleLine(true)
            }
        content.addView(
            card("Connect securely").apply {
                addView(
                    label(
                        "Use the desktop's HTTPS endpoint on LAN or private VPN. The certificate must be trusted by your device.",
                        13f,
                        muted,
                    ),
                )
                addView(address)
                addView(pairing)
                addView(
                    button("Pair desktop", true) {
                        endpoint =
                            address.text.toString().trim()
                        ;code = pairing.text.toString().trim()
                        work {
                            val response = request("/v1/pair", JSONObject().put("code", code), false)
                            saveToken(response.getString("token"))
                            prefs.edit().putString("endpoint", endpoint).apply()
                            code =
                                ""
                            loadRemote()
                        }
                    },
                )
                addView(
                    button("Refresh desktop library") {
                        endpoint = address.text.toString().trim()
                        work { loadRemote() }
                    },
                )
                addView(
                    button("Remove pairing") {
                        work {
                            try {
                                request("/v1/revoke", JSONObject())
                            } finally {
                                prefs.edit().remove("token:$endpoint").apply()
                                catalog =
                                    null
                                runOnUiThread {
                                    render()
                                    message("Pairing removed")
                                }
                            }
                        }
                    },
                )
            },
        )
        content.addView(card("Desktop media setups").apply {
            val media = catalog?.optJSONObject("media")
            val setups = media?.optJSONArray("setups") ?: JSONArray()
            for (i in 0 until setups.length()) {
                val entry = setups.getJSONObject(i)
                val setup = entry.getJSONObject("setup")
                val check = entry.getJSONObject("check")
                addView(label(setup.getString("name"), 15f, bodyColor, true))
                addView(label("${setup.optString("modality")} · ${setup.optString("family")} · ${if (check.optBoolean("ready")) "Ready for runtime validation" else "Needs attention"}", 12f, muted))
            }
            val jobs = media?.optJSONArray("jobs") ?: JSONArray()
            for (i in 0 until jobs.length()) {
                val job = jobs.getJSONObject(i)
                addView(label("${job.getJSONObject("setup").optString("name")} · ${job.optString("runtime")} · ${job.optString("state")}", 12f, muted))
            }
        })
        content.addView(
            card("Desktop models").apply {
                val rows =
                    catalog?.optJSONArray("models") ?: JSONArray()
                if (rows.length() ==
                    0
                ) {
                    addView(label("No remote models loaded", 14f, muted))
                }
                for (i in 0 until rows.length()) {
                    val m = rows.getJSONObject(i)
                    addView(label(m.getString("name"), 15f, bodyColor, true))
                    m.optJSONObject("media")?.let { identity -> addView(label("${identity.optString("modality")} · ${identity.optString("role")} · ${identity.optString("family", "Unknown family")}", 12f, muted)) }
                    addView(
                        label(
                            android.text.format.Formatter
                                .formatFileSize(this@MainActivity, m.optLong("bytes")),
                            12f,
                            muted,
                        ),
                    )
                }
            },
        )
        content.addView(
            card("Migration jobs").apply {
                val rows =
                    catalog?.optJSONArray("jobs") ?: JSONArray()
                for (i in 0 until rows.length()) {
                    val j = rows.getJSONObject(i)
                    val state = j.getString("state")
                    addView(label(j.getJSONObject("model").getString("name"), 15f, bodyColor, true))
                    addView(label(state.replace('_', ' '), 12f, muted))
                    if (state in
                        listOf("preview", "applying")
                    ) {
                        addView(button("Request migration") { send(j, "apply") })
                    }
                    if (state ==
                        "awaiting_verification"
                    ) {
                        addView(button("Request verified cleanup") { send(j, "finalize") })
                    }
                    if (state in
                        listOf("preview", "applying", "awaiting_verification")
                    ) {
                        addView(button("Request undo") { send(j, "rollback") })
                    }
                }
            },
        )
    }

    private fun send(
        job: JSONObject,
        action: String,
    ) {
        AlertDialog
            .Builder(
                this,
            ).setTitle(
                "Request $action?",
            ).setMessage("The desktop must confirm this operation.")
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Request") { _, _ ->
                work {
                    request("/v1/request", JSONObject().put("job", job.getString("id")).put("action", action))
                    runOnUiThread { message("Request sent. Confirm it on the desktop.") }
                }
            }.show()
    }

    private fun loadRemote() {
        catalog = request("/v1/catalog")
        runOnUiThread {
            desktop = true
            render()
            message("Connected to desktop")
        }
    }

    private fun request(
        path: String,
        body: JSONObject? = null,
        auth: Boolean = true,
    ): JSONObject {
        val base = URL(endpoint)
        require(base.protocol == "https" && base.userInfo == null && base.host.isNotBlank()) { "Use a trusted HTTPS desktop address" }
        val connection =
            URL(endpoint.trimEnd('/') + path).openConnection() as HttpsURLConnection
        ;connection.connectTimeout = 15000
        connection.readTimeout = 15000
        connection.instanceFollowRedirects =
            false
        try {
            if (auth)connection.setRequestProperty("Authorization", "Bearer ${readToken() ?: error("Pair desktop first")}")
            if (body !=
                null
            ) {
                connection.requestMethod = "POST"
                connection.doOutput = true
                connection.setRequestProperty("Content-Type", "application/json")
                connection.outputStream.use { it.write(body.toString().toByteArray(Charsets.UTF_8)) }
            }
            require(connection.responseCode in 200..299) { "Desktop returned ${connection.responseCode}" }
            return connection.inputStream.bufferedReader().use { JSONObject(it.readText()) }
        } finally {
            connection.disconnect()
        }
    }

    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val alias = "uma.desktop.token"
        val existing = ks.getKey(alias, null)
        if (existing is SecretKey)return existing
        return KeyGenerator
            .getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
            .apply {
                init(
                    KeyGenParameterSpec
                        .Builder(
                            alias,
                            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                        ).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                        .build(),
                )
            }.generateKey()
    }

    private fun saveToken(token: String) {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val data =
            cipher.iv + cipher.doFinal(token.toByteArray(Charsets.UTF_8))
        prefs.edit().putString("token:$endpoint", Base64.encodeToString(data, Base64.NO_WRAP)).apply()
    }

    private fun readToken(): String? {
        val encoded =
            prefs.getString("token:$endpoint", null) ?: return null
        val data = Base64.decode(encoded, Base64.NO_WRAP)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, data.copyOfRange(0, 12)))
        return String(cipher.doFinal(data.copyOfRange(12, data.size)), Charsets.UTF_8)
    }

    private fun message(value: String) {
        notice.text = value
    }

    private fun work(block: () -> Unit) {
        message("Working…")
        executor.execute {
            try {
                block()
            } catch (e: Exception) {
                runOnUiThread {
                    message(e.message ?: "Operation failed")
                }
            }
        }
    }
}
