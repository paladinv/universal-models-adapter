package com.universalmodels.adapter

import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

fun main() {
    val before = ByteBuffer.allocate(32).order(ByteOrder.LITTLE_ENDIAN)
        .put("GGUF".toByteArray()).putInt(3).array()
    val valid = listOf("weights-00001-of-00002.gguf", "weights-00002-of-00002.gguf")
    ModelBundles.validate(valid, { before.inputStream() }, { before.size.toLong() })
    check(runCatching {
        ModelBundles.validate(valid.take(1), { before.inputStream() }, { before.size.toLong() })
    }.isFailure)
    check(runCatching {
        ModelBundles.validate(valid + valid[0].uppercase(), { before.inputStream() }, { before.size.toLong() })
    }.isFailure)
    check(!ModelBundles.safePath("subfolder/../outside.gguf"))
    val out = ByteArrayOutputStream()
    val digest = copyAndHash(before.inputStream(), out, before.size.toLong())
    check(out.toByteArray().contentEquals(before))
    check(copyAndHash(out.toByteArray().inputStream()) == digest)
    check(runCatching { copyAndHash(before.inputStream(), expectedBytes = 99) }.isFailure)
    val snapshot = HubSnapshot("a".repeat(40), "test", valid.map { HubFile(it, 32, null) })
    check(ModelBundles.selection(snapshot, valid.first()).map { it.path } == valid)
    val header = """{"w":{"dtype":"F32","shape":[1],"data_offsets":[0,4]}}""".toByteArray()
    val media = ByteBuffer.allocate(8 + header.size + 4).order(ByteOrder.LITTLE_ENDIAN).putLong(header.size.toLong()).put(header).putInt(0).array()
    ModelBundles.validate(listOf("vae.safetensors"), { media.inputStream() }, { media.size.toLong() })
    val manifest = """{"schema_version":1,"components":[{"files":["vae.safetensors"],"optional":false}]}""".toByteArray()
    val inputs = mapOf("vae.safetensors" to media, "uma-setup.json" to manifest)
    ModelBundles.validate(inputs.keys, { inputs.getValue(it).inputStream() }, { inputs.getValue(it).size.toLong() })
    val broken = """{"schema_version":1,"components":[{"files":["missing.safetensors"],"optional":false}]}""".toByteArray()
    check(runCatching { ModelBundles.validate(inputs.keys, { if (it == "uma-setup.json") broken.inputStream() else media.inputStream() }, { inputs.getValue(it).size.toLong() }) }.isFailure)
    println("Passed production Kotlin split-shard, unsafe-path, duplicate, and verified-stream checks.")
}
