package com.spizganed.lenny

import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonClassDiscriminator
import java.net.URLDecoder
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Base64

// docs/protocol.md. The names and fields are those of crates/lenny-proto.

const val PROTOCOL = 2
const val PORT = 47474

@OptIn(ExperimentalSerializationApi::class)
private val json = Json {
    ignoreUnknownKeys = true
    explicitNulls = false
}

@OptIn(ExperimentalSerializationApi::class)
@Serializable
@JsonClassDiscriminator("t")
sealed interface Message {
    @Serializable @SerialName("hello")
    data class Hello(
        val proto: Int, val id: String, val name: String, val app: String, val token: String? = null, val secret: String? = null,
        /** Over a cable that the PC sees as a network: USB tethering. */
        val usb: Boolean = false,
    ) : Message
    @Serializable @SerialName("video") data class Video(val session: String) : Message
    @Serializable @SerialName("caps") data class Caps(val cameras: List<CameraInfo>) : Message
    @Serializable @SerialName("state")
    data class State(
        val ack: Int,
        val camera: String,
        val quality: Quality? = null,
        val mode: Mode,
        val codec: Codec,
        val kbps: Int,
        val zoom: Double,
        val pan: Point,
        val point: Point? = null,
        val controls: Map<String, Value>,
        val off: List<String>,
        val mirror: Boolean,
        val rotate: Int,
        @SerialName("lock_turn") val lockTurn: Boolean,
        /** The camera is off on purpose. The PC shows a card, with the cat when [cat] is on. */
        val paused: Boolean = false,
        val cat: Boolean = false,
    ) : Message
    @Serializable @SerialName("status") data class Status(val status: Health) : Message
    @Serializable @SerialName("phone") data class Phone(val battery: Int, val charging: Boolean, val thermal: Int) : Message
    @Serializable @SerialName("notice") data class Notice(val code: String, val text: String) : Message
    @Serializable @SerialName("pong") data class Pong(val t1: Long, val t2: Long) : Message

    @Serializable @SerialName("pending") data object Pending : Message
    @Serializable @SerialName("welcome")
    data class Welcome(
        val proto: Int, val name: String, val app: String, val session: String,
        /** Names, not [Codec]: a newer PC may know more of them. */
        val codecs: List<String>,
        val secret: String? = null,
    ) : Message
    @Serializable @SerialName("set")
    data class Set(
        val req: Int,
        val camera: String? = null,
        val quality: Quality? = null,
        val mode: Mode? = null,
        val zoom: Double? = null,
        val pan: Point? = null,
        val point: Point? = null,
        val controls: Map<String, Value> = emptyMap(),
        val reset: Boolean = false,
        val mirror: Boolean? = null,
        val rotate: Int? = null,
        @SerialName("lock_turn") val lockTurn: Boolean? = null,
        val paused: Boolean? = null,
    ) : Message
    @Serializable @SerialName("keyframe") data object Keyframe : Message
    @Serializable @SerialName("ping") data class Ping(val t1: Long) : Message
    @Serializable @SerialName("got") data class Got(val seq: Int, @SerialName("delay_ms") val delayMs: Int) : Message

    @Serializable @SerialName("bye") data class Bye(val reason: String) : Message

    fun encode() = json.encodeToString(serializer(), this)

    companion object {
        /** `null`: a message of a newer version, or a broken one. Skip it. */
        fun decode(text: String): Message? = try {
            json.decodeFromString(serializer(), text)
        } catch (_: IllegalArgumentException) {
            null
        }
    }
}

@Serializable
enum class Codec(val mime: String) {
    @SerialName("h264") H264("video/avc"),
    @SerialName("hevc") Hevc("video/hevc"),
}

/** What matters more. The app picks the best that phone, link and PC can do. */
@Serializable
enum class Quality(val label: String, val about: String) {
    @SerialName("fast") Fast("Fast", "The lowest delay, also on weak Wi-Fi"),
    @SerialName("balanced") Balanced("Balanced", "Sharp and quick. Right for calls"),
    @SerialName("best") Best("Best", "The finest picture, a little more delay"),
}

@Serializable
enum class Health {
    @SerialName("live") Live,
    @SerialName("camera_busy") CameraBusy,
    @SerialName("camera_failed") CameraFailed,
    @SerialName("too_hot") TooHot,
}

@Serializable
enum class Facing {
    @SerialName("back") Back,
    @SerialName("front") Front,
    @SerialName("external") External,
}

@Serializable data class Span(val min: Double, val max: Double)
@Serializable data class Point(val x: Double, val y: Double)
@Serializable data class Value(val auto: Boolean, val value: Double)

@Serializable
data class Mode(val w: Int, val h: Int, val fps: Int) {
    val area get() = w * h
    /** As people say it: "1080p at 60". */
    val label get() = "${if (h == 2160) "4K" else "${h}p"} at $fps"
}

@Serializable
data class CameraInfo(
    val id: String,
    val label: String,
    val facing: Facing,
    val stops: List<Double>,
    val zoom: Span,
    val pan: Boolean,
    @SerialName("tap_focus") val tapFocus: Boolean,
    val modes: List<Mode>,
    val controls: List<Control>,
)

/** `kind` is "range" (with min, max, step, log), "choice" (with options) or "toggle". */
@Serializable
data class Control(
    val id: String,
    val label: String,
    val auto: Boolean,
    val kind: String,
    val min: Double? = null,
    val max: Double? = null,
    val step: Double? = null,
    val log: Boolean? = null,
    val options: List<String>? = null,
)

/** One video packet with its header, see video.rs. */
fun videoPacket(
    data: ByteBuffer, config: Boolean, key: Boolean, mirror: Boolean, rotation: Int, codec: Codec, seq: Int, ptsUs: Long,
): ByteArray = ByteBuffer.allocate(20 + data.remaining()).order(ByteOrder.LITTLE_ENDIAN)
    .putInt(data.remaining())
    .put(if (config) 0 else 1)
    .put(((if (key) 1 else 0) or (if (mirror) 2 else 0)).toByte())
    .put(rotation.toByte())
    .put(codec.ordinal.toByte())
    .putInt(seq)
    .putLong(ptsUs)
    .put(data)
    .array()

/** A computer, from its QR code, its answer on the network, or an address typed by hand. */
@Serializable
data class Computer(
    val name: String,
    val hosts: List<String>,
    val port: Int = PORT,
    /** SHA-256 of its certificate, base64url. `null`: not known yet, a typed address. */
    val fingerprint: String? = null,
    /** From the QR code, works once. */
    val token: String? = null,
    /** From the first pairing. */
    val secret: String? = null,
    /** The first of [hosts] is over a cable: `adb reverse` ([LOOPBACK]) or USB tethering. */
    val wired: Boolean = false,
) {

    /** Found by another way, or its address changed: still the same one. */
    fun same(other: Computer?) = other != null && if (fingerprint != null) fingerprint == other.fingerprint else hosts == other.hosts

    companion object {
        const val LOOPBACK = "127.0.0.1"

        /** `null`: not a link of Lenny. A link of another version throws. */
        fun parse(link: String): Computer? {
            val query = link.trim().takeIf { it.startsWith("lenny://c?") }?.substringAfter('?') ?: return null
            return try {
                val fields = query.split('&').associate { it.substringBefore('=') to URLDecoder.decode(it.substringAfter('=', ""), "UTF-8") }
                if (fields["v"]?.toInt() != PROTOCOL) throw Failed(Why.Version)
                Computer(
                    name = fields.getValue("n"),
                    hosts = fields["h"]?.split(',').orEmpty(),
                    port = fields.getValue("p").toInt().also { require(it in 1..65535) },
                    fingerprint = fields.getValue("f").also { require(Base64.getUrlDecoder().decode(it).size == 32) },
                    token = fields["t"],
                )
            } catch (_: IllegalArgumentException) {
                null
            } catch (_: NoSuchElementException) {
                null
            }
        }

        /** An address typed by hand, with or without a port. A pasted link works too. */
        fun typed(text: String): Computer = parse(text) ?: text.trim().let { t ->
            val port = t.substringAfterLast(':', "").toIntOrNull()?.takeIf { it in 1..65535 && t.count { c -> c == ':' } == 1 }
            val host = if (port != null) t.substringBeforeLast(':') else t
            Computer(host, listOf(host), port ?: PORT)
        }
    }
}
