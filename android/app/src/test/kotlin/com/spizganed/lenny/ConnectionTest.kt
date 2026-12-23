package com.spizganed.lenny

import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.DataInputStream
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.security.KeyStore
import java.util.Collections
import javax.net.ssl.KeyManagerFactory
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import kotlin.concurrent.thread

/** Against a small PC on this machine. */
class ConnectionTest {
    @get:Rule val folder = TemporaryFolder()
    private val heard = Collections.synchronizedList(mutableListOf<Message>())
    private lateinit var fingerprint: String

    /** Answers the first message on each connection. */
    private fun pc(vararg answers: String): Int {
        val file = folder.root.resolve("pc.p12")
        val tool = ProcessBuilder(
            System.getProperty("java.home") + "/bin/keytool", "-genkeypair", "-alias", "pc", "-keyalg", "EC", "-groupname", "secp256r1",
            "-dname", "CN=pc", "-keystore", "$file", "-storetype", "PKCS12", "-storepass", "secret",
        ).redirectErrorStream(true).start()
        assertEquals(tool.inputStream.reader().readText(), 0, tool.waitFor())
        val keys = KeyStore.getInstance("PKCS12").apply { load(file.inputStream(), "secret".toCharArray()) }
        fingerprint = Connection.fingerprint(keys.getCertificate("pc").encoded)
        val managers = KeyManagerFactory.getInstance(KeyManagerFactory.getDefaultAlgorithm()).apply { init(keys, "secret".toCharArray()) }
        val server = SSLContext.getInstance("TLSv1.3").apply { init(managers.keyManagers, null, null) }.serverSocketFactory.createServerSocket(0)
        thread(isDaemon = true) {
            while (true) {
                val s = server.accept() as SSLSocket
                thread(isDaemon = true) {
                    runCatching {
                        val from = DataInputStream(s.inputStream)
                        while (true) {
                            val body = ByteArray(Integer.reverseBytes(from.readInt())).also(from::readFully)
                            heard += Message.decode(body.decodeToString())!!
                            if (heard.last() is Message.Hello) answers.forEach {
                                s.outputStream.write(byteArrayOf(it.length.toByte(), (it.length shr 8).toByte(), 0, 0) + it.toByteArray())
                            }
                        }
                    }
                }
            }
        }
        return server.localPort
    }

    private fun connect(port: Int, pin: String?, host: String = "127.0.0.1", then: Connection.(Message.Welcome) -> Unit = {}): Why? {
        val c = Connection(Computer("", listOf(host), port, pin)) { s: Socket, to: InetSocketAddress -> s.connect(to, 1000) }
        return try {
            c.use { it.then(it.open({ pc -> Message.Hello(2, "id", "Phone", "1", secret = pc.fingerprint) }) {}) }
            null
        } catch (e: Failed) {
            e.why
        }
    }

    private val welcome = """{"t":"welcome","proto":2,"name":"Desk","app":"2","session":"s1","codecs":["av1","h264"],"secret":"new"}"""

    @Test fun pairsAndOpensTheVideo() {
        val port = pc("""{"t":"pending"}""", """{"t":"later"}""", welcome, """{"t":"ping","t1":7}""")
        assertEquals(null, connect(port, null) {
            assertEquals(listOf("av1", "h264"), it.codecs)
            assertEquals(Computer("Desk", listOf("127.0.0.1"), port, fingerprint, secret = "new"), found)
            assertEquals(Message.Ping(7), read())
            video(it.session).write(byteArrayOf(0))
            while (heard.size < 2) Thread.sleep(5)
        })
        assertEquals(Message.Hello(2, "id", "Phone", "1", secret = fingerprint), heard[0])
        assertEquals(Message.Video("s1"), heard[1])
    }

    @Test fun saysWhyItFailed() {
        val port = pc("""{"t":"bye","reason":"denied"}""")
        assertEquals(Why.Denied, connect(port, fingerprint))
        assertEquals(Why.Stranger, connect(port, "x".repeat(43)))
        assertEquals(Why.Refused, connect(ServerSocket(0).use { it.localPort }, null))
        val dumb = ServerSocket(0)
        thread { dumb.accept().close() }
        assertEquals(Why.Refused, connect(dumb.localPort, null))
    }

    @Test fun anUnknownReasonIsNoReason() = assertEquals(Why.Lost, connect(pc("""{"t":"bye","reason":"from_the_future"}"""), null))

    @Test fun otherVersion() = assertEquals(Why.Version, connect(pc(welcome.replace(":2,\"name", ":3,\"name")), null))
}
