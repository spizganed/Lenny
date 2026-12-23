package com.spizganed.lenny

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecInfo.CodecProfileLevel
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.view.Surface
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

/** A running encoder. Frames go into [surface], packets come out on the encoder thread. */
class Encoder private constructor(val mode: Mode, val codec: Codec, private val media: MediaCodec, val surface: Surface) {
    /** Frames that came out, to see if the mode really works. */
    val frames = AtomicInteger()
    @Volatile var alive = true
        private set

    val name: String = media.name

    fun bitrate(bps: Int) = set(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, bps)
    fun keyframe() = set(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0)

    private fun set(key: String, value: Int) = work.post {
        if (alive) try {
            media.setParameters(Bundle().apply { putInt(key, value) })
        } catch (e: IllegalStateException) {
            Journal.add("encoder: $e")
        }
    }

    fun release(done: () -> Unit = {}) = work.post {
        alive = false
        media.release()
        surface.release()
        done()
    }

    fun interface Out {
        /** [config] goes before a keyframe. */
        fun frame(from: Encoder, config: ByteBuffer?, data: ByteBuffer, ptsUs: Long)
    }

    companion object {
        private val work = Handler(HandlerThread("encoder").apply { start() }.looper)

        /** Hardware first. */
        private val all = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos
            .filter { it.isEncoder && !it.isAlias }.sortedByDescending { it.isHardwareAccelerated }

        private fun encoders(codec: Codec, mode: Mode) = all.filter { info ->
            codec.mime in info.supportedTypes && (info.isHardwareAccelerated || mode.area <= 1280 * 720 && mode.fps <= 30)
        }

        /** What the encoders claim. Only a real try proves it. */
        fun claims(codec: Codec, mode: Mode) = claimed.getOrPut(codec to mode) {
            encoders(codec, mode).any {
                it.getCapabilitiesForType(codec.mime).videoCapabilities!!.areSizeAndRateSupported(mode.w, mode.h, mode.fps.toDouble())
            }
        }

        private val claimed = ConcurrentHashMap<Pair<Codec, Mode>, Boolean>()

        /**
         * `null`: no encoder takes this mode. [fast]: the camera gives more frames than the mode wants.
         * [strict]: only with all the settings we want.
         */
        fun open(codec: Codec, mode: Mode, bps: Int, fast: Boolean, strict: Boolean, out: Out): Encoder? {
            for (info in encoders(codec, mode)) for (strip in 0..if (strict) 0 else 2) {
                val media = try {
                    MediaCodec.createByCodecName(info.name)
                } catch (e: Exception) {
                    Journal.add("${info.name}: $e")
                    break
                }
                try {
                    val caps = info.getCapabilitiesForType(codec.mime)
                    val callback = Callback(out)
                    media.setCallback(callback, work)
                    media.configure(format(caps, codec, mode, bps, fast, strip), null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
                    val encoder = Encoder(mode, codec, media, media.createInputSurface())
                    callback.encoder = encoder
                    media.start()
                    Journal.add("encoder ${info.name} $mode try $strip")
                    return encoder
                } catch (e: Exception) { // Vendors throw more than the documented ones.
                    Journal.add("${info.name} $mode try $strip: ${(e as? MediaCodec.CodecException)?.diagnosticInfo ?: e}")
                    media.release()
                }
            }
            return null
        }

        /** Each [strip] leaves out more of what an encoder may refuse. */
        private fun format(caps: MediaCodecInfo.CodecCapabilities, codec: Codec, mode: Mode, bps: Int, fast: Boolean, strip: Int) =
            MediaFormat.createVideoFormat(codec.mime, mode.w, mode.h).apply {
                setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                setInteger(MediaFormat.KEY_BIT_RATE, caps.videoCapabilities!!.bitrateRange.clamp(bps))
                setInteger(MediaFormat.KEY_FRAME_RATE, mode.fps)
                setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 3600)
                // Without these Android tags 4K as BT.2020, and the colours are wrong.
                setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT709)
                setInteger(MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_SDR_VIDEO)
                setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
                if (fast) setFloat(MediaFormat.KEY_MAX_FPS_TO_ENCODER, mode.fps.toFloat())
                if (strip < 2) {
                    setInteger(MediaFormat.KEY_PRIORITY, 0)
                    setInteger(MediaFormat.KEY_LATENCY, 1)
                    val cbr = MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_CBR
                    if (caps.encoderCapabilities!!.isBitrateModeSupported(cbr)) setInteger(MediaFormat.KEY_BITRATE_MODE, cbr)
                }
                if (strip < 1) {
                    val (profile, level) = level(codec, mode)
                    // Both or none: some encoders refuse a profile without a level.
                    if (caps.profileLevels.any { it.profile == profile && it.level >= level }) {
                        setInteger(MediaFormat.KEY_PROFILE, profile)
                        setInteger(MediaFormat.KEY_LEVEL, level)
                    }
                }
            }

        private fun level(codec: Codec, mode: Mode): Pair<Int, Int> {
            val quick = mode.fps > 30
            return if (codec == Codec.H264) CodecProfileLevel.AVCProfileHigh to when {
                mode.h > 1440 -> if (quick) CodecProfileLevel.AVCLevel52 else CodecProfileLevel.AVCLevel51
                mode.h > 1080 -> if (quick) CodecProfileLevel.AVCLevel51 else CodecProfileLevel.AVCLevel5
                mode.h > 720 -> if (quick) CodecProfileLevel.AVCLevel42 else CodecProfileLevel.AVCLevel4
                else -> if (quick) CodecProfileLevel.AVCLevel32 else CodecProfileLevel.AVCLevel31
            } else CodecProfileLevel.HEVCProfileMain to when {
                mode.h > 1080 -> if (quick) CodecProfileLevel.HEVCMainTierLevel51 else CodecProfileLevel.HEVCMainTierLevel5
                else -> if (quick) CodecProfileLevel.HEVCMainTierLevel41 else CodecProfileLevel.HEVCMainTierLevel4
            }
        }
    }

    private class Callback(private val out: Out) : MediaCodec.Callback() {
        lateinit var encoder: Encoder
        private var config: ByteBuffer? = null

        override fun onOutputBufferAvailable(codec: MediaCodec, index: Int, info: MediaCodec.BufferInfo) = try {
            val data = codec.getOutputBuffer(index)!!
            data.position(info.offset).limit(info.offset + info.size)
            if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) {
                config = ByteBuffer.allocate(info.size).put(data).apply { flip() }
            } else if (info.size > 0) {
                encoder.frames.incrementAndGet()
                val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
                out.frame(encoder, if (key) config?.duplicate() ?: ByteBuffer.allocate(0) else null, data, info.presentationTimeUs)
            }
            codec.releaseOutputBuffer(index, false)
        } catch (e: IllegalStateException) { // Released meanwhile.
            Journal.add("encoder: $e")
            Unit
        }

        override fun onError(codec: MediaCodec, e: MediaCodec.CodecException) {
            Journal.add("encoder: $e")
            encoder.alive = false
        }

        override fun onInputBufferAvailable(codec: MediaCodec, index: Int) {}
        override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) {}
    }
}
