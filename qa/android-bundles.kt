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
    println("Passed production Kotlin split-shard, unsafe-path, duplicate, and verified-stream checks.")
}
