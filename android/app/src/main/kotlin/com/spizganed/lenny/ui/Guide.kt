package com.spizganed.lenny.ui

import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.EaseIn
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.util.lerp
import com.spizganed.lenny.App
import kotlinx.coroutines.launch
import kotlin.math.abs

private const val SITE = "https://github.com/spizganed/Lenny/releases/latest"

private val PAGES = listOf(
    "Your phone is the webcam" to "The good camera is already in your pocket. Lenny gives it to your computer.",
    "Get Lenny on your PC" to "Windows 11 or Linux. Every app there then finds a camera with the name Lenny.",
    "Ready when you are" to "The picture goes straight to your computer. No account, no cloud.",
)

/**
 * The first start. The mark of the app is the picture on each page: it opens
 * into a monitor, then closes into a phone, and follows the finger.
 */
@Composable
fun Guide(app: App, allowed: Boolean, askCamera: () -> Unit, finger: () -> Offset?) = AnimatedVisibility(
    app.guide, enter = fadeIn(tween(200)), exit = fadeOut(tween(260)) + scaleOut(spring(1f, 300f), 1.06f),
) {
    val p = LocalPalette.current
    val pages = rememberPagerState { PAGES.size }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val born = remember { Animatable(0f) }
    LaunchedEffect(Unit) { born.animateTo(1f, spring(0.7f, 120f)) }
    BackHandler(pages.currentPage > 0) { scope.launch { pages.animateScrollToPage(pages.currentPage - 1, animationSpec = Motion.scene()) } }

    Column(
        Modifier.fillMaxSize().background(p.page).clickable(null, null) {}.safeDrawingPadding().padding(bottom = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.fillMaxWidth().padding(end = 12.dp), Alignment.CenterEnd) {
            Box(Modifier.tap { app.guide = false }.height(48.dp).padding(horizontal = 16.dp), Alignment.Center) { Txt("Skip", Type.label, color = p.muted) }
        }
        Box(Modifier.weight(1f)) {
            HorizontalPager(pages, Modifier.fillMaxSize()) { i ->
                Column(
                    Modifier
                        .fillMaxSize()
                        .graphicsLayer {
                            val off = (pages.currentPage - i + pages.currentPageOffsetFraction)
                            alpha = 1f - EaseIn.transform(abs(off).coerceIn(0f, 1f))
                            translationX = off * size.width * 0.35f
                        }
                        .padding(horizontal = 32.dp),
                    Arrangement.spacedBy(10.dp, Alignment.Bottom),
                    Alignment.CenterHorizontally,
                ) {
                    Txt(PAGES[i].first, Type.title.copy(fontSize = 28.sp, lineHeight = 34.sp), align = TextAlign.Center)
                    Txt(PAGES[i].second, Type.body.copy(fontSize = 16.sp, lineHeight = 24.sp), Modifier.widthIn(max = 340.dp).height(80.dp), p.muted, TextAlign.Center)
                }
            }
            Canvas(Modifier.fillMaxSize().padding(bottom = 170.dp)) {
                val at = pages.currentPage + pages.currentPageOffsetFraction
                val pc = (1f - abs(at - 1f)).coerceIn(0f, 1f)
                val phone = (at - 1f).coerceIn(0f, 1f)
                val s = minOf(size.width, size.height) * lerp(0.86f, 1f, born.value)
                val frame = Size(
                    s * (0.46f + 0.24f * pc - 0.12f * phone),
                    s * (0.46f - 0.04f * pc + 0.24f * phone),
                )
                val u = s * 0.46f / 940f
                // The cat is in the frame, in place of the lens.
                mark(p, frame, if (app.cat) 0f else (1f - 0.45f * pc - 0.45f * phone) * born.value, u = u)
                // The foot of the monitor grows out of it.
                if (pc > 0.01f) {
                    val w = 62f * u
                    val low = center.y + frame.height / 2
                    val half = s * 0.13f * pc
                    drawRoundRect(p.muted, Offset(center.x - half, low + s * 0.07f), Size(half * 2, w), CornerRadius(w), alpha = pc)
                }
            }
            if (app.cat) {
                Box(
                    Modifier.fillMaxSize().padding(bottom = 170.dp).graphicsLayer {
                        alpha = born.value.coerceIn(0f, 1f)
                        // The phone of the last page is narrow.
                        scaleX = 1f - 0.3f * (pages.currentPage + pages.currentPageOffsetFraction - 1f).coerceIn(0f, 1f)
                        scaleY = scaleX
                        // The tail is at its right.
                        translationX = 18.dp.toPx() * scaleX
                    },
                    Alignment.Center,
                ) { Cat(finger, joy = pages.currentPage > 0, pixel = 3.dp, mood = if (pages.currentPage == 2) Mood.Film else Mood.Home) }
            }
        }
        Dots(pages.currentPage + pages.currentPageOffsetFraction)
        Column(Modifier.widthIn(max = 480.dp).padding(horizontal = 16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            AnimatedContent(pages.currentPage, transitionSpec = { fadeIn(tween(160)) togetherWith fadeOut(tween(100)) }, label = "button") { page ->
                Column {
                    PrimaryButton(if (page < 2) "Next" else if (allowed) "Start" else "Allow the camera", null) {
                        if (page < 2) {
                            scope.launch { pages.animateScrollToPage(page + 1, animationSpec = Motion.scene()) }
                        } else {
                            if (!allowed) askCamera()
                            app.guide = false
                        }
                    }
                    Box(Modifier.fillMaxWidth().height(52.dp), Alignment.Center) {
                        if (page == 1) {
                            Box(
                                Modifier.fillMaxSize().tap(depth = 0.97f) {
                                    context.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, SITE), null))
                                },
                                Alignment.Center,
                            ) { Txt("Send the link to my computer", Type.label, color = p.accent) }
                        }
                    }
                }
            }
        }
    }
}

/** The dot of the page stretches between two places. */
@Composable
private fun Dots(at: Float) {
    val p = LocalPalette.current
    Canvas(Modifier.padding(bottom = 24.dp).size(64.dp, 8.dp)) {
        val gap = (size.width - 24.dp.toPx()) / (PAGES.size - 1)
        var x = 0f
        repeat(PAGES.size) { i ->
            val on = (1f - abs(at - i)).coerceIn(0f, 1f)
            val w = size.height + (24.dp.toPx() - size.height) * on
            drawRoundRect(p.muted, Offset(x, 0f), Size(w, size.height), CornerRadius(size.height), alpha = 0.4f * (1 - on))
            drawRoundRect(p.accent, Offset(x, 0f), Size(w, size.height), CornerRadius(size.height), alpha = on)
            x += w + gap - size.height
        }
    }
}
