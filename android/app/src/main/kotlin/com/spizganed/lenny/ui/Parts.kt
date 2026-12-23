package com.spizganed.lenny.ui

import androidx.annotation.DrawableRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateDecay
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.exponentialDecay
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt

@Composable
fun Txt(
    text: String,
    style: TextStyle,
    modifier: Modifier = Modifier,
    color: Color = LocalPalette.current.text,
    align: TextAlign = TextAlign.Unspecified,
    lines: Int = Int.MAX_VALUE,
) = BasicText(text, modifier, style.copy(color = color, textAlign = align), maxLines = lines, overflow = TextOverflow.Ellipsis)

@Composable
fun Icon(@DrawableRes id: Int, color: Color = LocalPalette.current.text, size: Dp = 20.dp, modifier: Modifier = Modifier) =
    Image(painterResource(id), null, modifier.size(size), colorFilter = ColorFilter.tint(color))

/** Every tap in the app: it gives under the finger and springs back. No ripple. */
fun Modifier.tap(
    label: String? = null,
    enabled: Boolean = true,
    role: Role = Role.Button,
    depth: Float = 0.95f,
    onClick: () -> Unit,
) = composed {
    val touch = remember { MutableInteractionSource() }
    val pressed by touch.collectIsPressedAsState()
    val scale by animateFloatAsState(if (pressed) depth else 1f, Motion.touch(), label = "press")
    val haptics = LocalHapticFeedback.current
    graphicsLayer {
        scaleX = scale
        scaleY = scale
    }.clickable(touch, null, enabled, label, role) {
        haptics.performHapticFeedback(HapticFeedbackType.ContextClick)
        onClick()
    }
}

@Composable
fun PrimaryButton(text: String, @DrawableRes icon: Int?, modifier: Modifier = Modifier, onClick: () -> Unit) = Row(
    modifier.tap(onClick = onClick, depth = 0.97f).fillMaxWidth().height(56.dp).background(Cobalt, RoundedCornerShape(18.dp)),
    Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
    Alignment.CenterVertically,
) {
    if (icon != null) Icon(icon, Color.White)
    Txt(text, Type.button, color = Color.White)
}

@Composable
fun RoundButton(
    @DrawableRes icon: Int,
    label: String,
    modifier: Modifier = Modifier,
    on: Boolean = false,
    turn: Float = 0f,
    size: Dp = 48.dp,
    fill: Color = LocalPalette.current.control,
    onClick: () -> Unit,
) {
    val p = LocalPalette.current
    val back by animateColorAsState(if (on) Color.White else fill, Motion.fade(), label = "fill")
    val tint by animateColorAsState(if (on) Color.Black else p.text, Motion.fade(), label = "tint")
    val angle by animateFloatAsState(turn, Motion.part(), label = "turn")
    Box(
        modifier
            .semantics {
                contentDescription = label
                selected = on
            }
            .tap(onClick = onClick, depth = 0.88f)
            .size(size)
            .background(back, CircleShape),
        Alignment.Center,
    ) { Icon(icon, tint, 22.dp, Modifier.graphicsLayer { rotationZ = angle }) }
}

@Composable
fun Bar(modifier: Modifier = Modifier, shape: Shape = CircleShape, content: @Composable RowScope.() -> Unit) {
    val p = LocalPalette.current
    Row(
        modifier.clip(shape).background(p.panel).border(1.dp, p.border, shape),
        verticalAlignment = Alignment.CenterVertically,
        content = content,
    )
}

/** Choices in a row with one thumb that slides to the selected one. */
@Composable
fun <T> Segments(
    items: List<T>,
    selected: T?,
    label: (T) -> String,
    modifier: Modifier = Modifier,
    height: Dp = 44.dp,
    itemWidth: Dp? = null,
    onSelect: (T) -> Unit,
) {
    val p = LocalPalette.current
    val index = items.indexOf(selected)
    val at by animateFloatAsState(index.coerceAtLeast(0).toFloat(), Motion.part(), label = "thumb")
    val shown by animateFloatAsState(if (index >= 0) 1f else 0f, Motion.fade(), label = "thumb alpha")
    Row(
        modifier.height(height).drawBehind {
            val w = size.width / items.size
            drawRoundRect(Cobalt, Offset(w * at, 0f), Size(w, size.height), CornerRadius(size.height / 2), alpha = shown)
        },
    ) {
        items.forEach { item ->
            val on = item == selected
            val color by animateColorAsState(if (on) Color.White else p.muted, Motion.fade(), label = "text")
            Box(
                Modifier
                    .then(if (itemWidth != null) Modifier.width(itemWidth) else Modifier.weight(1f))
                    .height(height)
                    .semantics { this.selected = on }
                    .tap(role = Role.Tab, depth = 0.9f) { onSelect(item) },
                Alignment.Center,
            ) { Txt(label(item), Type.number, color = color, lines = 1) }
        }
    }
}

@Composable
fun Switch(on: Boolean, label: String, onChange: (Boolean) -> Unit) {
    val p = LocalPalette.current
    val at by animateFloatAsState(if (on) 1f else 0f, Motion.touch(), label = "knob")
    val track by animateColorAsState(if (on) Cobalt else p.border, Motion.fade(), label = "track")
    Row(
        Modifier
            .fillMaxWidth()
            .semantics { stateDescription = if (on) "On" else "Off" }
            .tap(role = Role.Switch, depth = 0.98f) { onChange(!on) }
            .padding(vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Txt(label, Type.label, Modifier.weight(1f))
        Box(
            Modifier.size(50.dp, 30.dp).background(track, CircleShape).drawBehind {
                val r = size.height / 2 - 4.dp.toPx()
                drawCircle(Color.White, r, Offset(size.height / 2 + (size.width - size.height) * at, size.height / 2))
            },
        )
    }
}

/**
 * A ruler under a fixed needle. It follows the finger, glides after a flick,
 * clicks at each mark and settles on one. Past the ends it gives like rubber.
 */
@Composable
fun Dial(
    count: Int,
    index: Int,
    label: String,
    value: String,
    modifier: Modifier = Modifier,
    major: Int = 3,
    onIndex: (Int) -> Unit,
) {
    val p = LocalPalette.current
    val haptics = LocalHapticFeedback.current
    val gap = with(LocalDensity.current) { 13.dp.toPx() }
    val at = remember(label, count) { Animatable(index.toFloat()) }
    var held by remember { mutableStateOf(false) }
    var last by remember(label, count) { mutableIntStateOf(index) }
    val scope = rememberCoroutineScope()
    val change by rememberUpdatedState(onIndex)

    fun report() {
        val now = at.value.roundToInt().coerceIn(0, count - 1)
        if (now != last) {
            last = now
            haptics.performHapticFeedback(HapticFeedbackType.SegmentFrequentTick)
            change(now)
        }
    }
    // The value also changes from outside: from the PC, or a reset to Auto.
    LaunchedEffect(index, held) {
        if (!held && index != last) {
            last = index
            at.animateTo(index.toFloat(), Motion.part())
        }
    }

    Box(
        modifier
            .height(56.dp)
            .semantics {
                contentDescription = label
                stateDescription = value
                progressBarRangeInfo = ProgressBarRangeInfo(index.toFloat(), 0f..(count - 1f), count - 2)
                setProgress {
                    change(it.roundToInt().coerceIn(0, count - 1))
                    true
                }
            }
            .draggable(
                rememberDraggableState { dx ->
                    val over = at.value < 0f || at.value > count - 1f
                    scope.launch {
                        at.snapTo(at.value - dx / gap * if (over) 0.3f else 1f)
                        report()
                    }
                },
                Orientation.Horizontal,
                startDragImmediately = true,
                onDragStarted = {
                    held = true
                    at.stop()
                },
                onDragStopped = { speed ->
                    at.updateBounds(-1.5f, count + 0.5f)
                    at.animateDecay(-speed / gap, exponentialDecay(2.2f)) { report() }
                    at.updateBounds(null, null)
                    at.animateTo(at.value.roundToInt().coerceIn(0, count - 1).toFloat(), Motion.part()) { report() }
                    held = false
                },
            )
            .drawBehind {
                val mid = size.width / 2
                val reach = (mid / gap).toInt() + 1
                val from = (at.value.roundToInt() - reach).coerceAtLeast(0)
                val to = (at.value.roundToInt() + reach).coerceAtMost(count - 1)
                for (i in from..to) {
                    val x = mid + (i - at.value) * gap
                    val far = (abs(x - mid) / mid).coerceIn(0f, 1f)
                    val tall = (if (i % major == 0) 20.dp else 12.dp).toPx()
                    drawLine(
                        p.text, Offset(x, (size.height - tall) / 2), Offset(x, (size.height + tall) / 2),
                        1.5.dp.toPx(), alpha = (1f - far * far) * if (i % major == 0) 0.9f else 0.45f,
                    )
                }
                val h = 34.dp.toPx()
                val w = 3.dp.toPx()
                drawRoundRect(p.accent, Offset(mid - w / 2, (size.height - h) / 2), Size(w, h), CornerRadius(w))
            },
    )
}
