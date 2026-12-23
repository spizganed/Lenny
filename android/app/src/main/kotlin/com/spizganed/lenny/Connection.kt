package com.spizganed.lenny

import java.io.Closeable
import java.io.DataInputStream
import java.io.IOException
import java.io.OutputStream
import java.net.InetSocketAddress
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.Base64
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509TrustManager
import kotlin.concurrent.thread

/** Why a link did not start or ended, in words for the user. A later one says more than an earlier one. */
enum class Why(val text: String, /** In a `bye`. */ val reason: String? = null) {
    Lost("The connection was lost."),
    NotFound("Not found. Check that the phone and the computer are on the same Wi-Fi."),
    Refused("The computer is there, but Lenny does not answer. Open Lenny on it."),
    Stranger("Another computer answers at this address. Scan the code on your PC."),
    Closing("Lenny was closed on the computer.", "closing"),
    User("Disconnected on the computer.", "user"),
    Version("The phone and the computer have different versions of Lenny. Update both.", "version"),
    Denied("The computer said no to this phone.", "denied"),
    Expired("This code is too old. Scan the one the computer shows now.", "expired"),
    Busy("Another phone is live on this computer.", "busy"),
}

class Failed(val why: Why) : IOException(why.text)

/**
 * Both connections to one computer. The calls block: use them off the main
 * thread. [close] from any thread ends them all.
 */
class Connection(
    private val pc: Computer,
    /** Connects a socket. On a phone it also picks the network. */
    private val reach: (Socket, InetSocketAddress) -> Unit,
) : Closeable {
    private val raws = CopyOnWriteArrayList<Socket>()
    private val outbox = LinkedBlockingQueue<List<Message>>()
    @Volatile private var closed = false
    private lateinit var control: SSLSocket
    private lateinit var input: DataInputStream

    /** The computer as it really is: with the address that works, its certificate and the secret. */
    lateinit var found: Computer
        private set

    /** Only looks who is there. */
    fun peek(): String {
        dial()
        return found.fingerprint!!
    }

    /** [hello] gets the computer with its certificate, to find the secret for it. */
    fun open(hello: (Computer) -> Message.Hello, pending: () -> Unit): Message.Welcome {
        control = dial()
        val first = hello(found)
        input = DataInputStream(control.inputStream)
        thread(name = "control") {
            try {
                while (true) {
                    val messages = outbox.take()
                    if (messages.isEmpty()) break
                    messages.forEach { control.outputStream.write(frame(it)) }
                }
            } catch (_: IOException) {
            }
            close()
        }
        send(first)
        while (true) {
            when (val m = read()) {
                is Message.Pending -> {
                    pending()
                    control.soTimeout = 180_000 // a person has to walk to the PC
                }
                is Message.Welcome -> {
                    if (m.proto != PROTOCOL) throw Failed(Why.Version)
                    control.soTimeout = DEAD_MS
                    found = found.copy(name = m.name, token = null, secret = m.secret ?: first.secret)
                    return m
                }
                else -> {}
            }
        }
    }

    /** The next known message. A `bye` and a dead link throw. */
    fun read(): Message {
        while (true) {
            val head = ByteArray(4)
            input.readFully(head)
            val len = ByteBuffer.wrap(head).order(ByteOrder.LITTLE_ENDIAN).int
            if (len !in 0..MAX_LEN) throw Failed(Why.Lost)
            val message = Message.decode(ByteArray(len).also(input::readFully).decodeToString()) ?: continue
            // A reason from a newer PC counts as none: the phone connects again.
            if (message is Message.Bye) throw Failed(Why.entries.find { it.reason == message.reason } ?: Why.Lost)
            return message
        }
    }

    fun send(vararg messages: Message) {
        outbox.put(messages.toList())
    }

    /** Says goodbye, then closes. */
    fun end() {
        outbox.put(listOf(Message.Bye("user")))
        outbox.put(emptyList())
    }

    /** The second connection. */
    fun video(session: String): OutputStream =
        line(found.hosts.first(), found.fingerprint).tls.outputStream.also { it.write(frame(Message.Video(session))) }

    /** The raw sockets: closing TLS first says goodbye, and that can block on a dead network. */
    override fun close() {
        closed = true
        outbox.offer(emptyList())
        raws.forEach { runCatching { it.close() } }
    }

    private class Line(val host: String, val raw: Socket, val tls: SSLSocket)

    /** Tries every address at once. The first with the right certificate wins. */
    private fun dial(): SSLSocket {
        val results = LinkedBlockingQueue<Result<Line>>()
        pc.hosts.forEach { host ->
            thread(name = "dial") {
                if (pc.cable && host != Computer.LOOPBACK) Thread.sleep(200) // the cable has the lowest delay
                results += runCatching { line(host, pc.fingerprint) }
            }
        }
        var why = Why.NotFound
        repeat(pc.hosts.size) {
            results.take().onSuccess { line ->
                raws.filter { it !== line.raw }.forEach { runCatching { it.close() } }
                found = pc.copy(
                    hosts = listOf(line.host) + (pc.hosts - line.host),
                    fingerprint = fingerprint(line.tls.session.peerCertificates[0].encoded),
                )
                return line.tls
            }.onFailure {
                why = maxOf(why, (it as? Failed)?.why ?: if ("refused" in it.message.orEmpty()) Why.Refused else Why.NotFound)
            }
        }
        throw Failed(why)
    }

    private fun line(host: String, pin: String?): Line {
        val raw = Socket()
        raws += raw
        if (closed) raw.close()
        raw.tcpNoDelay = true
        reach(raw, InetSocketAddress(host, pc.port))
        val trust = Pin(pin)
        val context = SSLContext.getInstance("TLSv1.3").apply { init(null, arrayOf(trust), null) }
        val tls = context.socketFactory.createSocket(raw, host, pc.port, true) as SSLSocket
        try {
            tls.enabledProtocols = arrayOf("TLSv1.3")
            tls.soTimeout = 5000
            tls.startHandshake()
        } catch (e: IOException) {
            raw.close()
            // Over USB, adb takes the connection even when nothing listens on the PC.
            throw Failed(if (trust.stranger) Why.Stranger else Why.Refused)
        }
        return Line(host, raw, tls)
    }

    companion object {
        const val DEAD_MS = 3000
        private const val MAX_LEN = 256 * 1024

        fun frame(message: Message): ByteArray {
            val body = message.encode().encodeToByteArray()
            return ByteBuffer.allocate(4 + body.size).order(ByteOrder.LITTLE_ENDIAN).putInt(body.size).put(body).array()
        }

        fun fingerprint(certificate: ByteArray): String =
            Base64.getUrlEncoder().withoutPadding().encodeToString(MessageDigest.getInstance("SHA-256").digest(certificate))
    }
}

/** Trusts one certificate. Without a pin, any: the user then allows the phone on the PC, and the pin is kept. */
private class Pin(private val pin: String?) : X509TrustManager {
    var stranger = false

    override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
        if (pin != null && Connection.fingerprint(chain[0].encoded) != pin) {
            stranger = true
            throw CertificateException("another certificate")
        }
    }

    override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) = throw CertificateException()
    override fun getAcceptedIssuers() = emptyArray<X509Certificate>()
}
