@file:Suppress("unused")

package com.jetpackduba.gitnuro.theme

import androidx.compose.material.Colors
import androidx.compose.material.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.jetpackduba.gitnuro.domain.models.ui.LinesHeightType
import com.jetpackduba.gitnuro.domain.models.ui.Theme
import com.jetpackduba.gitnuro.ui.dropdowns.DropDownOption

private val defaultAppTheme: ColorsScheme = darkTheme
internal val LocalAppColors = staticCompositionLocalOf<ColorsScheme> { defaultAppTheme }
internal val LocalLinesHeight = compositionLocalOf { spacedLineHeight }

class LinesHeight internal constructor(
    val fileHeight: Dp,
    val logCommitHeight: Dp,
    val sidePanelItemHeight: Dp,
)

val spacedLineHeight = LinesHeight(
    fileHeight = 38.dp,
    logCommitHeight = 38.dp,
    sidePanelItemHeight = 36.dp
)

val compactLineHeight = LinesHeight(
    fileHeight = 34.dp,
    logCommitHeight = 34.dp,
    sidePanelItemHeight = 34.dp
)

@Composable
fun AppTheme(
    selectedTheme: Theme = Theme.Dark,
    linesHeightType: LinesHeightType = LinesHeightType.COMPACT,
    customTheme: ColorsScheme? = null,
    content: @Composable () -> Unit,
) {
    val theme = when (selectedTheme) {
        Theme.Light -> lightTheme
        Theme.Dark -> darkTheme
        Theme.Custom -> customTheme ?: defaultAppTheme
    }

    val lineHeight = when (linesHeightType) {
        LinesHeightType.SPACED -> spacedLineHeight
        LinesHeightType.COMPACT -> compactLineHeight
    }

    val composeColors = theme.toComposeColors()
    val compositionValues = arrayOf(
        LocalAppColors provides theme,
        LocalLinesHeight provides lineHeight,
    )

    CompositionLocalProvider(values = compositionValues) {
        MaterialTheme(
            colors = composeColors,
            content = content,
            typography = typography(composeColors),
        )
    }

}

val MaterialTheme.linesHeight: LinesHeight
    @Composable
    @ReadOnlyComposable
    get() = LocalLinesHeight.current


private val theme: ColorsScheme
    @Composable
    @ReadOnlyComposable
    get() = LocalAppColors.current

val Colors.backgroundSelected: Color
    @Composable
    get() = theme.backgroundSelected

val Colors.onBackgroundSecondary: Color
    @Composable
    get() = theme.onBackgroundSecondary

val Colors.secondarySurface: Color
    @Composable
    get() = theme.secondarySurface

val Colors.tertiarySurface: Color
    @Composable
    get() = theme.tertiarySurface

val Colors.addFile: Color
    @Composable
    get() = theme.addFile

val Colors.deleteFile: Color
    @Composable
    get() = theme.deletedFile

val Colors.modifyFile: Color
    @Composable
    get() = theme.modifiedFile

val Colors.conflictFile: Color
    @Composable
    get() = theme.conflictingFile

val Colors.abortButton: Color
    @Composable
    get() = theme.error

val Colors.scrollbarNormal: Color
    @Composable
    get() = theme.normalScrollbar

val Colors.scrollbarHover: Color
    @Composable
    get() = theme.hoverScrollbar

val Colors.dialogOverlay: Color
    @Composable
    get() = theme.dialogOverlay

val Colors.diffLineAdded: Color
    @Composable
    get() = theme.diffLineAdded


val Colors.diffContentAdded: Color
    @Composable
    get() = theme.diffContentAdded

val Colors.diffLineRemoved: Color
    @Composable
    get() = theme.diffLineRemoved

val Colors.diffContentRemoved: Color
    @Composable
    get() = theme.diffContentRemoved

val Colors.diffKeyword: Color
    @Composable
    get() = theme.diffKeyword

val Colors.diffAnnotation: Color
    @Composable
    get() = theme.diffAnnotation

val Colors.diffComment: Color
    @Composable
    get() = theme.diffComment

val Colors.refLocal: Color
    @Composable
    get() = theme.refLocal

val Colors.refRemote: Color
    @Composable
    get() = theme.refRemote

val Colors.refTag: Color
    @Composable
    get() = theme.refTag

val Colors.refHead: Color
    @Composable
    get() = theme.refHead

val Colors.commitGraphLine: Color
    @Composable
    get() = theme.commitGraphLine

val Colors.diffLineNumber: Color
    @Composable
    get() = theme.diffLineNumber

val Colors.diffHunkHeader: Color
    @Composable
    get() = theme.diffHunkHeader

val Colors.statusAdded: Color
    @Composable
    get() = theme.statusAdded

val Colors.statusModified: Color
    @Composable
    get() = theme.statusModified

val Colors.statusDeleted: Color
    @Composable
    get() = theme.statusDeleted

val Colors.statusConflicting: Color
    @Composable
    get() = theme.statusConflicting

val Colors.searchHighlight: Color
    @Composable
    get() = theme.searchHighlight

val Colors.isDark: Boolean
    get() = !this.isLight


// TODO Do not hardcode theme here and use proper string resource
val themeLists = listOf(
    DropDownOption(Theme.Light, "Light"),
    DropDownOption(Theme.Dark, "Dark"),
    DropDownOption(Theme.Custom, "Custom"),
)