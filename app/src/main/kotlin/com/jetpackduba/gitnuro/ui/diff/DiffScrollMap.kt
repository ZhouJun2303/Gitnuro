package com.jetpackduba.gitnuro.ui.diff

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import com.jetpackduba.gitnuro.domain.models.Hunk
import com.jetpackduba.gitnuro.domain.models.Line
import com.jetpackduba.gitnuro.domain.models.LineType
import com.jetpackduba.gitnuro.domain.models.SplitHunk
import com.jetpackduba.gitnuro.theme.diffLineAdded
import com.jetpackduba.gitnuro.theme.diffLineRemoved
import com.jetpackduba.gitnuro.theme.scrollbarNormal
import kotlinx.coroutines.launch
import kotlin.math.max
import kotlin.math.min

private val SCROLL_MAP_WIDTH = 9.dp
private val SCROLL_MAP_END_PADDING = 16.dp
private val SCROLL_MAP_VERTICAL_PADDING = 4.dp
private val MIN_MARK_HEIGHT = 2.dp
private val MIN_VIEWPORT_HEIGHT = 12.dp

private const val MARK_CONTEXT = 0
private const val MARK_REMOVED = 1
private const val MARK_ADDED = 2
private const val MARK_BOTH = 3

/**
 * Per-diff scroll map information. Marks are stored in a flat [IntArray] (start item index, item
 * count, mark kind) to avoid allocating one object per line; only contiguous runs of lines with the
 * same type produce a mark.
 */
internal class DiffScrollMapData(
    val marks: IntArray,
    val totalItems: Int,
    val isSplit: Boolean,
)

private class ScrollMapMarkBuilder {
    private var marks = IntArray(48)
    private var size = 0

    fun add(startItem: Int, itemCount: Int, kind: Int) {
        if (size + 3 > marks.size) {
            marks = marks.copyOf(marks.size * 2)
        }

        marks[size++] = startItem
        marks[size++] = itemCount
        marks[size++] = kind
    }

    fun build(totalItems: Int, isSplit: Boolean): DiffScrollMapData =
        DiffScrollMapData(
            marks = if (size == 0) EMPTY_MARKS else marks.copyOf(size),
            totalItems = totalItems,
            isSplit = isSplit,
        )

    private companion object {
        val EMPTY_MARKS = IntArray(0)
    }
}

internal fun buildUnifiedScrollMapData(hunks: List<Hunk>): DiffScrollMapData {
    val builder = ScrollMapMarkBuilder()
    var itemIndex = 0

    for (hunk in hunks) {
        // Each hunk is displayed as a header item followed by one item per line
        itemIndex++

        val lines = hunk.lines
        if (lines.isNotEmpty()) {
            var runStart = 0
            var runKind = lines[0].lineType.toMarkKind()

            for (i in 1 until lines.size) {
                val kind = lines[i].lineType.toMarkKind()
                if (kind != runKind) {
                    builder.add(itemIndex + runStart, i - runStart, runKind)
                    runStart = i
                    runKind = kind
                }
            }

            builder.add(itemIndex + runStart, lines.size - runStart, runKind)
            itemIndex += lines.size
        }
    }

    return builder.build(itemIndex, isSplit = false)
}

internal fun buildSplitScrollMapData(hunks: List<SplitHunk>): DiffScrollMapData {
    val builder = ScrollMapMarkBuilder()
    var itemIndex = 0

    for (hunk in hunks) {
        // Each hunk is displayed as a header item followed by one item per line pair
        itemIndex++

        val lines = hunk.lines
        if (lines.isNotEmpty()) {
            var runStart = 0
            var runKind = lines[0].toMarkKind()

            for (i in 1 until lines.size) {
                val kind = lines[i].toMarkKind()
                if (kind != runKind) {
                    builder.add(itemIndex + runStart, i - runStart, runKind)
                    runStart = i
                    runKind = kind
                }
            }

            builder.add(itemIndex + runStart, lines.size - runStart, runKind)
            itemIndex += lines.size
        }
    }

    return builder.build(itemIndex, isSplit = true)
}

private fun LineType.toMarkKind(): Int = when (this) {
    LineType.ADDED -> MARK_ADDED
    LineType.REMOVED -> MARK_REMOVED
    LineType.CONTEXT -> MARK_CONTEXT
}

private fun Pair<Line?, Line?>.toMarkKind(): Int {
    val removed = first?.lineType == LineType.REMOVED
    val added = second?.lineType == LineType.ADDED
    return when {
        removed && added -> MARK_BOTH
        removed -> MARK_REMOVED
        added -> MARK_ADDED
        else -> MARK_CONTEXT
    }
}

/**
 * Narrow overlay drawn on the right edge of a text diff that shows where the added/removed lines
 * are and the current viewport. It is read-only except for click/drag, which seek the list via
 * [LazyListState.scrollToItem]. The viewport position is calculated in the draw phase (through a
 * [derivedStateOf]) so scrolling does not trigger recomposition.
 */
@Composable
internal fun DiffScrollMap(
    data: DiffScrollMapData,
    scrollState: LazyListState,
    modifier: Modifier = Modifier,
) {
    val addedColor = MaterialTheme.colors.diffLineAdded
    val removedColor = MaterialTheme.colors.diffLineRemoved
    val contextColor = MaterialTheme.colors.scrollbarNormal
    val viewportColor = MaterialTheme.colors.onBackground.copy(alpha = 0.28f)
    val trackColor = contextColor.copy(alpha = 0.12f)
    val scope = rememberCoroutineScope()

    val viewport = remember(scrollState) {
        derivedStateOf {
            val layoutInfo = scrollState.layoutInfo
            val totalItems = layoutInfo.totalItemsCount
            val visibleItems = layoutInfo.visibleItemsInfo

            if (
                totalItems <= 0 ||
                visibleItems.isEmpty() ||
                (!scrollState.canScrollBackward && !scrollState.canScrollForward)
            ) {
                null
            } else {
                val first = visibleItems.first()
                val last = visibleItems.last()

                val firstItemProgress = if (first.size > 0) {
                    (-first.offset).coerceAtLeast(0).toFloat() / first.size
                } else {
                    0f
                }

                val lastVisiblePixels = (layoutInfo.viewportEndOffset - last.offset)
                    .coerceIn(0, last.size)
                val lastItemProgress = if (last.size > 0) {
                    lastVisiblePixels.toFloat() / last.size
                } else {
                    1f
                }

                val startFraction = ((first.index + firstItemProgress) / totalItems.toFloat())
                    .coerceIn(0f, 1f)
                val endFraction = ((last.index + lastItemProgress) / totalItems.toFloat())
                    .coerceIn(startFraction, 1f)

                startFraction to endFraction
            }
        }
    }

    Box(
        modifier = modifier
            .padding(
                end = SCROLL_MAP_END_PADDING,
                top = SCROLL_MAP_VERTICAL_PADDING,
                bottom = SCROLL_MAP_VERTICAL_PADDING,
            )
            .width(SCROLL_MAP_WIDTH)
            .fillMaxHeight()
            .pointerInput(scrollState, data.totalItems) {
                if (data.totalItems <= 0) return@pointerInput

                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    down.consume()

                    fun seek(positionY: Float) {
                        val mapHeight = size.height
                        if (mapHeight <= 0) return

                        val fraction = (positionY / mapHeight).coerceIn(0f, 1f)
                        val targetItem = (fraction * data.totalItems)
                            .toInt()
                            .coerceIn(0, data.totalItems - 1)

                        scope.launch {
                            scrollState.scrollToItem(targetItem)
                        }
                    }

                    seek(down.position.y)

                    var pressed = true
                    while (pressed) {
                        val event = awaitPointerEvent()
                        event.changes.forEach { it.consume() }

                        event.changes.firstOrNull { it.pressed }?.let { change ->
                            seek(change.position.y)
                        }

                        pressed = event.changes.any { it.pressed }
                    }
                }
            }
    ) {
        // Static layer: only redraws when the diff changes
        Canvas(modifier = Modifier.fillMaxSize()) {
            if (size.width <= 0f || size.height <= 0f || data.totalItems <= 0) return@Canvas

            clipRect {
                drawRoundRect(
                    color = trackColor,
                    cornerRadius = CornerRadius(size.width / 2f, size.width / 2f),
                )

                drawMarks(data, addedColor, removedColor, contextColor)
            }
        }

        // Viewport layer: the only part that is redrawn while scrolling
        Canvas(modifier = Modifier.fillMaxSize()) {
            if (size.width <= 0f || size.height <= 0f || data.totalItems <= 0) return@Canvas

            clipRect {
                drawViewport(viewport.value, viewportColor)
            }
        }
    }
}

private fun DrawScope.drawMarks(
    data: DiffScrollMapData,
    addedColor: Color,
    removedColor: Color,
    contextColor: Color,
) {
    val height = size.height
    val width = size.width
    val totalItems = data.totalItems
    if (height <= 0f || width <= 0f || totalItems <= 0) return

    val minMarkHeight = min(MIN_MARK_HEIGHT.toPx(), height)
    val middleGap = width * 0.06f
    val splitLeftEnd = width / 2f - middleGap
    val splitRightStart = width / 2f + middleGap
    val contextMarkColor = contextColor.copy(alpha = 0.35f)
    val marks = data.marks

    var index = 0
    while (index < marks.size) {
        val startItem = marks[index]
        val itemCount = marks[index + 1]
        val kind = marks[index + 2]
        index += 3

        if (itemCount <= 0 || startItem >= totalItems) continue

        val top = height * startItem / totalItems
        var bottom = height * (startItem + itemCount) / totalItems
        bottom = max(bottom, top + minMarkHeight).coerceAtMost(height)
        if (bottom <= top) continue

        val markHeight = bottom - top

        when (kind) {
            MARK_REMOVED -> drawRect(
                color = removedColor,
                topLeft = Offset(0f, top),
                size = Size(if (data.isSplit) splitLeftEnd else width, markHeight),
            )

            MARK_ADDED -> drawRect(
                color = addedColor,
                topLeft = Offset(if (data.isSplit) splitRightStart else 0f, top),
                size = Size(if (data.isSplit) width - splitRightStart else width, markHeight),
            )

            MARK_BOTH -> {
                drawRect(
                    color = removedColor,
                    topLeft = Offset(0f, top),
                    size = Size(splitLeftEnd, markHeight),
                )
                drawRect(
                    color = addedColor,
                    topLeft = Offset(splitRightStart, top),
                    size = Size(width - splitRightStart, markHeight),
                )
            }

            else -> drawRect(
                color = contextMarkColor,
                topLeft = Offset(0f, top),
                size = Size(width, markHeight),
            )
        }
    }
}

private fun DrawScope.drawViewport(
    viewport: Pair<Float, Float>?,
    color: Color,
) {
    if (viewport == null) return

    val height = size.height
    val width = size.width
    if (height <= 0f || width <= 0f) return

    val minViewportHeight = min(MIN_VIEWPORT_HEIGHT.toPx(), height)
    var top = (viewport.first * height).coerceIn(0f, height)
    var bottom = (viewport.second * height).coerceIn(0f, height)

    if (bottom - top < minViewportHeight) {
        bottom = (top + minViewportHeight).coerceAtMost(height)
        if (bottom - top < minViewportHeight) {
            top = (bottom - minViewportHeight).coerceAtLeast(0f)
        }
    }

    if (bottom <= top) return

    drawRoundRect(
        color = color,
        topLeft = Offset(0f, top),
        size = Size(width, bottom - top),
        cornerRadius = CornerRadius(width / 2f, width / 2f),
    )
}
