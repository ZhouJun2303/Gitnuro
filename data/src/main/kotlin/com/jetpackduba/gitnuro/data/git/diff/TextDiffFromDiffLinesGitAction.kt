package com.jetpackduba.gitnuro.data.git.diff

import com.jetpackduba.gitnuro.domain.DiffMatchPatch
import com.jetpackduba.gitnuro.domain.interfaces.ITextDiffFromDiffLinesGitAction
import com.jetpackduba.gitnuro.domain.models.Line
import com.jetpackduba.gitnuro.domain.models.LineType
import com.jetpackduba.gitnuro.domain.models.MatchLine
import javax.inject.Inject
import kotlin.math.min

class TextDiffFromDiffLinesGitAction @Inject constructor() : ITextDiffFromDiffLinesGitAction {
    override operator fun invoke(lines: List<Line>, deadline: Long): List<Line> {
        if (System.currentTimeMillis() >= deadline) return lines

        val linesToDiff = mutableListOf<Line>()

        var contextCount = 0

        val lastNonContextIndex = lines.indexOfLast { it.lineType != LineType.CONTEXT }

        val newLines = mutableListOf<Line>()

        lines.forEachIndexed { index, line ->
            if (line.lineType == LineType.CONTEXT) {
                contextCount++
            } else {
                contextCount = 0
            }

            if (!(linesToDiff.isEmpty() && line.lineType == LineType.CONTEXT)) {
                linesToDiff.add(line)
            } else {
                newLines.add(line)
            }

            if (
                (contextCount >= 1 && linesToDiff.count() > 1) ||
                (index == lines.lastIndex || index == lastNonContextIndex)
            ) {
                if (linesToDiff.isNotEmpty()) {
                    val ne = diffHunkLines(linesToDiff.trimContextLines(), deadline)
                    newLines.addAll(ne)

                    if (line.lineType == LineType.CONTEXT) {
                        newLines.add(line)
                    }

                    linesToDiff.clear()
                }

                contextCount = 0
            }
        }

        return newLines
    }

    private fun List<Line>.trimContextLines(): List<Line> {
        val firsNonContextIndex = indexOfFirst { it.lineType != LineType.CONTEXT }
        val lastNonContextIndex = indexOfLast { it.lineType != LineType.CONTEXT }

        return subList(firsNonContextIndex, min(count(), lastNonContextIndex + 1))
    }

    private fun diffHunkLines(lines: List<Line>, deadline: Long): List<Line> {
        if (System.currentTimeMillis() >= deadline) return lines

        // Fast path (same idea as Fork's PatchHighlighter): if the block has the same number of removed and
        // added lines and every pair has the same length, the word-level diff can be computed by comparing
        // the common prefix and suffix of each pair. This is O(n) and avoids running DMP entirely.
        matchEqualLengthLines(lines)?.let { return it }

        val remainingMillis = deadline - System.currentTimeMillis()

        if (remainingMillis <= 0) return lines

        val oldText = lines
            .filter { it.lineType == LineType.CONTEXT || it.lineType == LineType.REMOVED }
            .joinToString("") { it.text }

        val newText = lines
            .filter { it.lineType == LineType.CONTEXT || it.lineType == LineType.ADDED }
            .joinToString("") { it.text }

        var oldIndex = 0
        var newIndex = 0

        val dmp = DiffMatchPatch()
        // Never exceed the global budget. Note that DMP treats a timeout <= 0 as "infinite", hence the
        // remainingMillis <= 0 check above.
        dmp.diffTimeout = min(1.0f, remainingMillis / 1000f)

        val diffs = dmp.diffMain(oldText, newText, false)

        dmp.diffCleanupSemantic(diffs)

        val mapping = diffs
            .asSequence()
            .map { diff ->
                val endsInNewLine = diff.text.endsWith("\n")

                val parts = diff.text
                    .split("\n")
                    .run {
                        if (endsInNewLine && this.isNotEmpty()) {
                            this.subList(0, this.count() - 1)
                        } else {
                            this
                        }
                    }

                parts
                    .mapIndexed { index: Int, s: String ->
                        val part = if (index == parts.lastIndex && !endsInNewLine) {
                            DiffMatchPatch.Diff(diff.operation, s)
                        } else {
                            DiffMatchPatch.Diff(diff.operation, s + "\n")
                        }

                        part
                    }
            }
            .fold(DiffAcc()) { accumulator, newDiffs ->
                for (newDiff in newDiffs) {
                    addOldLine(accumulator, newDiff)
                    addNewLine(accumulator, newDiff)
                }

                accumulator
            }

        val oldMatchLines = mapping.oldMatchLineDiffs

        val newMatchLines = mapping.newLinesDiffs

        val newLines = lines.map { line ->
            when (line.lineType) {
                LineType.CONTEXT -> {
                    line
                }

                LineType.ADDED -> {
                    if (newMatchLines.isEmpty()) {
                        line
                    } else {
                        val newLine = line.copy(
                            textDiffed = newMatchLines[newIndex]
                        )

                        newIndex++

                        newLine
                    }
                }

                LineType.REMOVED -> {
                    if (oldMatchLines.isEmpty()) {
                        line
                    } else {
                        val oldLine = line.copy(
                            textDiffed = oldMatchLines[min(oldMatchLines.lastIndex, oldIndex)]
                        )

                        oldIndex++

                        oldLine
                    }
                }
            }
        }

        return newLines
    }

    /**
     * Builds the word-level diff without DMP when every removed line can be paired with an added line of the
     * same length. Returns null when the block does not meet that condition (the caller then falls back to DMP).
     */
    private fun matchEqualLengthLines(lines: List<Line>): List<Line>? {
        val removedLines = lines.filter { it.lineType == LineType.REMOVED }
        val addedLines = lines.filter { it.lineType == LineType.ADDED }

        if (removedLines.isEmpty() || removedLines.size != addedLines.size) return null

        val allPairsHaveSameLength = removedLines.indices.all { index ->
            removedLines[index].text.length == addedLines[index].text.length
        }

        if (!allPairsHaveSameLength) return null

        val oldMatchLines = removedLines.mapIndexed { index, removedLine ->
            prefixSuffixMatchLine(
                lineText = removedLine.text,
                otherText = addedLines[index].text,
                middleOperation = DiffMatchPatch.Operation.DELETE,
            )
        }

        val newMatchLines = addedLines.mapIndexed { index, addedLine ->
            prefixSuffixMatchLine(
                lineText = addedLine.text,
                otherText = removedLines[index].text,
                middleOperation = DiffMatchPatch.Operation.INSERT,
            )
        }

        var oldIndex = 0
        var newIndex = 0

        return lines.map { line ->
            when (line.lineType) {
                LineType.CONTEXT -> line
                LineType.ADDED -> line.copy(textDiffed = newMatchLines[newIndex++])
                LineType.REMOVED -> line.copy(textDiffed = oldMatchLines[oldIndex++])
            }
        }
    }

    private fun prefixSuffixMatchLine(
        lineText: String,
        otherText: String,
        middleOperation: DiffMatchPatch.Operation,
    ): MatchLine {
        val prefixLength = commonPrefixLength(lineText, otherText)
        val maxSuffixLength = lineText.length - prefixLength
        val suffixLength = commonSuffixLength(lineText, otherText, maxSuffixLength)
        val middleEnd = lineText.length - suffixLength

        val diffs = mutableListOf<DiffMatchPatch.Diff>()

        if (prefixLength > 0) {
            diffs.add(
                DiffMatchPatch.Diff(
                    DiffMatchPatch.Operation.EQUAL,
                    lineText.substring(0, prefixLength),
                )
            )
        }

        if (middleEnd > prefixLength) {
            diffs.add(
                DiffMatchPatch.Diff(
                    middleOperation,
                    lineText.substring(prefixLength, middleEnd),
                )
            )
        }

        if (middleEnd < lineText.length) {
            diffs.add(
                DiffMatchPatch.Diff(
                    DiffMatchPatch.Operation.EQUAL,
                    lineText.substring(middleEnd),
                )
            )
        }

        if (diffs.isEmpty()) {
            diffs.add(DiffMatchPatch.Diff(DiffMatchPatch.Operation.EQUAL, lineText))
        }

        return MatchLine(diffs)
    }

    private fun commonPrefixLength(first: String, second: String): Int {
        val maxLength = min(first.length, second.length)
        var length = 0

        while (length < maxLength && first[length] == second[length]) {
            length++
        }

        return length
    }

    private fun commonSuffixLength(first: String, second: String, maxLength: Int): Int {
        var length = 0

        while (
            length < maxLength &&
            first[first.length - 1 - length] == second[second.length - 1 - length]
        ) {
            length++
        }

        return length
    }
}


fun addOldLine(
    diffAcc: DiffAcc,
    newValue: DiffMatchPatch.Diff,
) {
    val oldLineDiffs = diffAcc.oldMatchLineDiffs
    val oldLastLine = oldLineDiffs.lastOrNull()

    if (
        oldLastLine != null &&
        oldLastLine.diffs.lastOrNull()?.text?.endsWith("\n") == false &&
        (newValue.operation == DiffMatchPatch.Operation.DELETE || newValue.operation == DiffMatchPatch.Operation.EQUAL)
    ) {
        oldLineDiffs[oldLineDiffs.lastIndex] = oldLastLine.copy(diffs = oldLastLine.diffs + newValue)
    } else if (
        (newValue.operation == DiffMatchPatch.Operation.DELETE || newValue.operation == DiffMatchPatch.Operation.EQUAL)
    ) {
        oldLineDiffs.add(MatchLine(listOf(newValue)))
    }
}

fun addNewLine(
    diffAcc: DiffAcc,
    newValue: DiffMatchPatch.Diff,
) {
    val newLineDiffs = diffAcc.newLinesDiffs
    val newLastLine = newLineDiffs.lastOrNull()

    if (
        newLastLine != null &&
        newLastLine.diffs.lastOrNull()?.text?.endsWith("\n") == false &&
        (newValue.operation == DiffMatchPatch.Operation.INSERT || newValue.operation == DiffMatchPatch.Operation.EQUAL)
    ) {
        newLineDiffs[newLineDiffs.lastIndex] = newLastLine.copy(newLastLine.diffs + newValue)
    } else if (
        (newValue.operation == DiffMatchPatch.Operation.INSERT || newValue.operation == DiffMatchPatch.Operation.EQUAL)
    ) {
        newLineDiffs.add(MatchLine(listOf(newValue)))
    }
}

class DiffAcc {
    val oldMatchLineDiffs = mutableListOf<MatchLine>()
    val newLinesDiffs = mutableListOf<MatchLine>()
}


