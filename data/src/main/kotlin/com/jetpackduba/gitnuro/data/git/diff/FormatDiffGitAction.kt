package com.jetpackduba.gitnuro.data.git.diff

import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.domain.extensions.filePath
import com.jetpackduba.gitnuro.domain.models.DiffType
import com.jetpackduba.gitnuro.domain.models.EntryContent
import com.jetpackduba.gitnuro.domain.models.EntryType
import com.jetpackduba.gitnuro.data.git.submodules.GetSubmodulesGitAction
import com.jetpackduba.gitnuro.domain.errors.bind
import com.jetpackduba.gitnuro.domain.interfaces.IFormatDiffGitAction
import com.jetpackduba.gitnuro.domain.models.DiffResult
import com.jetpackduba.gitnuro.domain.models.Hunk
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.eclipse.jgit.api.Git
import org.eclipse.jgit.dircache.DirCacheIterator
import org.eclipse.jgit.treewalk.FileTreeIterator
import java.io.InvalidObjectException
import javax.inject.Inject

private const val MAX_DIFF_CHARS = 1_048_576 // 1 MB, same threshold as Fork's MaxDiffSize
private const val MINIFIED_LINE_LENGTH = 2048 // Fork treats any line at least this long as minified
private const val WORD_DIFF_GLOBAL_BUDGET_MS = 2_000L

class FormatDiffGitAction @Inject constructor(
    private val formatHunksGitAction: FormatHunksGitAction,
    private val getDiffContentGitAction: GetDiffContentGitAction,
    private val canGenerateTextDiffGitAction: CanGenerateTextDiffGitAction,
    private val getDiffEntryFromDiffTypeGitAction: GetDiffEntryFromDiffTypeGitAction,
    private val getSubmodulesGitAction: GetSubmodulesGitAction,
    private val textDiffFromDiffLinesGitAction: TextDiffFromDiffLinesGitAction,
    private val jgit: JGit,
) : IFormatDiffGitAction {
    override suspend operator fun invoke(
        repositoryPath: String,
        diffType: DiffType,
        isDisplayFullFile: Boolean,
        forceLoadLargeDiff: Boolean,
    ) = jgit.provide(repositoryPath) { git ->
        val repository = git.repository
        val submodules = getSubmodulesGitAction(repositoryPath).bind()

        val diffEntry = getDiffEntryFromDiffTypeGitAction(git, diffType)

        var diffResult: DiffResult
        val submoduleStatus = submodules[diffEntry.filePath]

        if (submoduleStatus != null) {
            diffResult = DiffResult.Submodule(diffEntry, submoduleStatus)
        } else {
            val oldTree: DirCacheIterator?
            val newTree: FileTreeIterator?

            if (diffType is DiffType.UncommittedDiff && diffType.entryType == EntryType.UNSTAGED) {
                oldTree = DirCacheIterator(repository.readDirCache())
                newTree = FileTreeIterator(repository)
            } else {
                oldTree = null
                newTree = null
            }

            val diffContent = getDiffContentGitAction(repository, diffEntry, oldTree, newTree, forceLoadLargeDiff)
            val fileHeader = diffContent.fileHeader

            val rawOld = diffContent.rawOld
            val rawNew = diffContent.rawNew

            if (rawOld == EntryContent.InvalidObjectBlob || rawNew == EntryContent.InvalidObjectBlob) {
                throw InvalidObjectException("Invalid object in diff format")
            } else if (rawOld == EntryContent.Submodule || rawNew == EntryContent.Submodule) {
                diffResult = DiffResult.Submodule(diffEntry, null)
            } else if (rawOld == EntryContent.TooLargeEntry || rawNew == EntryContent.TooLargeEntry) {
                diffResult = DiffResult.TooLarge(diffEntry, rawOld, rawNew)
            } else {
                diffResult = DiffResult.Text(diffEntry, emptyList())

                // If we can, generate text diff (if one of the files has never been a binary file)
                val hasGeneratedTextDiff = canGenerateTextDiffGitAction(rawOld, rawNew) { oldRawText, newRawText ->
                    val hunks = formatHunksGitAction(fileHeader, oldRawText, newRawText, isDisplayFullFile)

                    if (!forceLoadLargeDiff && isTooLarge(hunks)) {
                        diffResult = DiffResult.TooLarge(diffEntry, rawOld, rawNew)
                    } else {
                        val hunksDiffed = diffHunksParts(hunks)
                        diffResult =
                            DiffResult.Text(
                                diffEntry,
                                hunksDiffed,
                            )
                    }
                }

                if (!hasGeneratedTextDiff) {
                    diffResult = DiffResult.NonText(diffEntry, rawOld, rawNew)
                }
            }
        }

        diffResult
    }

    /**
     * Fork-compatible post-check: the diff is too large when all its lines add up to more than 1 MB of
     * characters or when it contains a minified (very long) line.
     */
    private fun isTooLarge(hunks: List<Hunk>): Boolean {
        var totalChars = 0L

        for (hunk in hunks) {
            for (line in hunk.lines) {
                if (line.text.length >= MINIFIED_LINE_LENGTH) {
                    return true
                }

                totalChars += line.text.length

                if (totalChars > MAX_DIFF_CHARS) {
                    return true
                }
            }
        }

        return false
    }

    private suspend fun diffHunksParts(hunks: List<Hunk>): List<Hunk> = withContext(Dispatchers.Default) {
        val newHunksList = MutableList<Hunk>(hunks.count(), { Hunk("", emptyList()) })
        // A single budget shared by every hunk, so adding more hunks cannot grow the total word-diff time.
        val deadline = System.currentTimeMillis() + WORD_DIFF_GLOBAL_BUDGET_MS

        hunks.mapIndexed { index, hunk ->
            launch {
                val newHunk = textDiffFromDiffLinesGitAction(hunk.lines, deadline)

                synchronized(newHunksList) {
                    newHunksList[index] = hunk.copy(lines = newHunk)
                }
            }
        }.joinAll()

        newHunksList
    }
}