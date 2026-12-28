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
        executor.shutdown()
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
                addView(
                    button("Import model weight") {
                        if (tree ==
                            null
                        ) {
                            message("Choose a library folder first")
                        } else {
                            startActivityForResult(
                                Intent(
                                    Intent.ACTION_OPEN_DOCUMENT,
                                ).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
                                2,
                            )
                        }
                    },
                )
                addView(button("Refresh") { refreshLocal() })
            },
        )
        content.addView(
            card("Model files (${models.size})").apply {
                if (models.isEmpty())addView(label("No files found. Select a folder containing GGUF or SafeTensors weights.", 14f, muted))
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
        }
    }

    private fun refreshLocal() {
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
                message("${models.size} model files")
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
                val mime = cursor.getString(2)
                if (mime ==
                    DocumentsContract.Document.MIME_TYPE_DIR
                ) {
                    collect(root, child, out, seen)
                } else if (name.endsWith(".gguf", true) ||
                    name.endsWith(".safetensors", true)
                ) {
                    out.add(Model(name, DocumentsContract.buildDocumentUriUsingTree(root, child), cursor.getLong(3)))
                }
            }
        }
    }

    private fun importWeight(source: Uri) {
        val root = tree ?: return
        work {
            val name =
                contentResolver.query(source, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                    if (it.moveToFirst())it.getString(0)else null
                }
                    ?: error("Unknown filename")
            require(name.endsWith(".gguf", true) || name.endsWith(".safetensors", true)) { "Choose a GGUF or SafeTensors file" }
            require(!name.contains('/')) { "Invalid name" }
            val existing = mutableListOf<Model>()
            collect(root, DocumentsContract.getTreeDocumentId(root), existing, mutableSetOf())
            require(
                existing.none {
                    it.name ==
                        name
                },
            ) { "Model name already exists" }
            val parent = DocumentsContract.buildDocumentUriUsingTree(root, DocumentsContract.getTreeDocumentId(root))
            val stage =
                DocumentsContract.createDocument(
                    contentResolver,
                    parent,
                    "application/octet-stream",
                    ".uma-${java.util.UUID.randomUUID()}",
                ) ?: error("Provider cannot create file")
            try {
                val original = MessageDigest.getInstance("SHA-256")
                contentResolver.openInputStream(source)!!.use { input ->
                    contentResolver.openOutputStream(stage, "w")!!.use { output ->
                        val buffer =
                            ByteArray(1024 * 1024)
                        ;while (true) {
                            val count = input.read(buffer)
                            if (count <
                                0
                            ) {
                                break
                            }
                            original.update(buffer, 0, count)
                            output.write(buffer, 0, count)
                        }
                    }
                }
                val copied = MessageDigest.getInstance("SHA-256")
                contentResolver.openInputStream(stage)!!.use { input ->
                    val buffer =
                        ByteArray(1024 * 1024)
                    ;while (true) {
                        val count = input.read(buffer)
                        if (count <
                            0
                        ) {
                            break
                        }
                        copied.update(buffer, 0, count)
                    }
                }
                require(original.digest().contentEquals(copied.digest())) { "Copy verification failed" }
                require(DocumentsContract.renameDocument(contentResolver, stage, name) != null) { "Provider could not finalize import" }
                runOnUiThread {
                    message("Imported and verified $name")
                    refreshLocal()
                }
            } catch (
                e: Exception,
            ) {
                try {
                    DocumentsContract.deleteDocument(contentResolver, stage)
                } catch (_: Exception) {
                }
                throw e
            }
        }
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
