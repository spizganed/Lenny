package com.spizganed.lenny

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import java.io.File
import java.nio.ByteBuffer

/** The same files are read by `tests/vectors.rs` on the PC side. */
class VectorsTest {
    private fun vectors(name: String) = Json.parseToJsonElement(File("../../protocol/vectors/$name.json").readText()).jsonArray
    private fun decode(v: JsonElement) = Message.decode(v.toString())
    private fun JsonElement.text(key: String) = jsonObject[key]?.jsonPrimitive?.content

    @Test fun messagesComeBackTheSame() = vectors("messages").forEach {
        assertEquals(it, Json.parseToJsonElement(decode(it)!!.encode()))
    }

    @Test fun badMessagesAreIgnored() = vectors("ignored").forEach {
        // An unknown reason still ends the link: ConnectionTest.
        if (it.text("t") != "bye") assertNull("$it", decode(it))
    }

    @Test fun unknownFieldsAreSkipped() = vectors("extra_fields").forEach {
        val message = decode(it.jsonObject.getValue("got"))
        assertNotNull(message)
        // The phone keeps unknown reasons and codecs as text, and leaves them out where it reads them.
        fun meaning(m: Message?): Any? = when (m) {
            is Message.Bye -> Why.entries.find { w -> w.reason == m.reason }
            is Message.Welcome -> m.copy(codecs = m.codecs.filter { c -> Codec.entries.any { e -> e.name.lowercase() == c } })
            else -> m
        }
        assertEquals(meaning(decode(it.jsonObject.getValue("same_as"))), meaning(message))
    }

    @Test fun videoHeaders() = vectors("video").forEach { v ->
        val hex = v.text("hex")!!
        val want = ByteArray(hex.length / 2) { hex.substring(it * 2, it * 2 + 2).toInt(16).toByte() }
        fun flag(key: String) = v.jsonObject.getValue(key).jsonPrimitive.boolean
        val packet = videoPacket(
            ByteBuffer.allocate(v.jsonObject.getValue("len").jsonPrimitive.int),
            v.text("kind") == "config", flag("key"), flag("mirror"), v.text("rotation")!!.toInt(),
            if (v.text("codec") == "hevc") Codec.Hevc else Codec.H264,
            v.jsonObject.getValue("seq").jsonPrimitive.long.toInt(), v.jsonObject.getValue("pts_us").jsonPrimitive.long,
        )
        assertArrayEquals(want, packet.copyOf(20))
    }

    @Test fun links() = vectors("links").forEach { v ->
        val want = Computer(
            v.text("name")!!, v.jsonObject.getValue("hosts").jsonArray.map { it.jsonPrimitive.content }, v.text("port")!!.toInt(),
            v.text("fingerprint"), v.text("token"),
        )
        assertEquals(want, Computer.parse(v.text("link")!!))
    }

    @Test fun badLinks() {
        val good = "lenny://c?v=2&p=47474&f=47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU&n=pc"
        assertNotNull(Computer.parse(good))
        for (bad in listOf("https://example.com", "lenny://c?", good.replace("47474", "99999"), good.replace("&f=47", "&f="), good.replace("&n=pc", ""), good + "%"))
            assertNull(bad, runCatching { Computer.parse(bad) }.getOrElse { if (it is Failed) null else throw it })
        val newer = runCatching { Computer.parse(good.replace("v=2", "v=3")) }.exceptionOrNull() as Failed
        assertEquals(Why.Version, newer.why)
    }

    @Test fun typedAddresses() {
        assertEquals(Computer("192.0.2.7", listOf("192.0.2.7")), Computer.typed(" 192.0.2.7 "))
        assertEquals(Computer("desk", listOf("desk"), 5000), Computer.typed("desk:5000"))
        assertEquals(Computer("2001:db8::1", listOf("2001:db8::1")), Computer.typed("2001:db8::1"))
    }
}
