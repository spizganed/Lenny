package com.spizganed.lenny

import android.content.Context
import android.net.ConnectivityManager
import android.net.InetAddresses
import android.os.ParcelFileDescriptor
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.net.Socket
import java.net.SocketTimeoutException

/** The networks of the phone: reaching an address on the right one, and asking them all for computers. */
class Networks(context: Context) {
    private val manager = context.getSystemService(ConnectivityManager::class.java)

    /** On a Wi-Fi without internet, Android sends everything over mobile data unless the socket is tied to the Wi-Fi. */
    @Suppress("DEPRECATION") // The new way is a callback that has to run all the time.
    private fun of(address: InetAddress): android.net.Network? = manager.allNetworks.find { net ->
        manager.getLinkProperties(net)?.linkAddresses.orEmpty().any { near(it.address.address, address.address, it.prefixLength) }
    }

    private fun near(a: ByteArray, b: ByteArray, bits: Int) =
        a.size == b.size && (0 until bits).all { (a[it / 8].toInt() xor b[it / 8].toInt()) shr (7 - it % 8) and 1 == 0 }

    fun reach(socket: Socket, to: InetSocketAddress) {
        if (to.isUnresolved) throw IOException("no such name")
        of(to.address)?.bindSocket(socket)
        socket.connect(to, 3000)
        // Without a limit the system hides about a second of old video in its own queue.
        ParcelFileDescriptor.fromSocket(socket).use {
            try {
                Os.setsockoptInt(it.fileDescriptor, OsConstants.IPPROTO_TCP, 25 /* TCP_NOTSENT_LOWAT */, 16 * 1024)
            } catch (_: ErrnoException) {
                socket.sendBufferSize = 128 * 1024
            }
        }
    }

    /** Blocks for about a second and a half. Every computer that answers, once for each address. */
    fun search(): List<Computer> {
        val sockets = NetworkInterface.getNetworkInterfaces().asSequence()
            .filter { runCatching { it.isUp && !it.isLoopback }.getOrDefault(false) }
            .flatMap { it.interfaceAddresses }
            .mapNotNull { it.broadcast }
            .distinct()
            .mapNotNull { ask(it) }
            .toList()
        val found = mutableListOf<Computer>()
        val end = System.nanoTime() + 1_500_000_000
        for (socket in sockets) socket.use {
            val packet = DatagramPacket(ByteArray(2048), 2048)
            while (true) {
                // The others wait in the queues of their sockets meanwhile.
                it.soTimeout = ((end - System.nanoTime()) / 1_000_000).toInt().coerceAtLeast(1)
                try {
                    it.receive(packet)
                } catch (_: SocketTimeoutException) {
                    break
                } catch (_: IOException) {
                    break
                }
                val pc = try {
                    Computer.parse(String(packet.data, 0, packet.length))
                } catch (_: Failed) { // Another version of Lenny.
                    null
                }
                if (pc != null) found += pc.copy(hosts = listOf(packet.address.hostAddress!!))
            }
        }
        return found
    }

    /** [host] is at the other end of a USB cable: `adb reverse`, or the network that USB tethering makes. */
    fun wired(host: String): Boolean {
        if (host == Computer.LOOPBACK) return true
        val to = try {
            InetAddresses.parseNumericAddress(host).address
        } catch (_: IllegalArgumentException) {
            return false
        }
        return NetworkInterface.getNetworkInterfaces().asSequence().filter { USB.containsMatchIn(it.name) }
            .flatMap { it.interfaceAddresses }.any { near(it.address.address, to, it.networkPrefixLength.toInt()) }
    }

    private fun ask(broadcast: InetAddress): DatagramSocket? {
        val socket = DatagramSocket()
        return try {
            of(broadcast)?.bindSocket(socket)
            socket.broadcast = true
            socket.send(DatagramPacket(PROBE, PROBE.size, broadcast, PORT))
            socket
        } catch (_: IOException) {
            socket.close()
            null
        }
    }

    /** The certificate of the computer behind `adb reverse`, or `null` without one. */
    fun cable(): String? = try {
        Connection(Computer("", listOf(Computer.LOOPBACK)), ::reach).use { it.peek() }
    } catch (_: IOException) {
        null
    }

    private companion object {
        /** The names that the kernels of phones give to USB tethering. */
        val USB = Regex("^(rndis|usb|ncm|ecm)\\d")
        val PROBE = "LENNY?$PROTOCOL".toByteArray()
    }
}
