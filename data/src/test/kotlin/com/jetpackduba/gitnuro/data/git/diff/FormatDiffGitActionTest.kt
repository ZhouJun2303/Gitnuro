package com.jetpackduba.gitnuro.data.git.diff

import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.data.git.RawFileManager
import com.jetpackduba.gitnuro.data.git.WindowsFs
import com.jetpackduba.gitnuro.data.git.branches.GetBranchesGitAction
import com.jetpackduba.gitnuro.data.git.branches.GetCurrentBranchGitAction
import com.jetpackduba.gitnuro.data.git.repository.GetRepositoryStateGitAction
import com.jetpackduba.gitnuro.data.git.submodules.GetSubmodulesGitAction
import com.jetpackduba.gitnuro.data.mappers.JGitBranchMapper
import com.jetpackduba.gitnuro.data.mappers.JGitSubmoduleMapper
import com.jetpackduba.gitnuro.data.mappers.RepositoryStateMapper
import com.jetpackduba.gitnuro.domain.AppFilesManager
import com.jetpackduba.gitnuro.domain.ShellManager
import com.jetpackduba.gitnuro.domain.TempFilesManager
import com.jetpackduba.gitnuro.domain.errors.okOrNull
import com.jetpackduba.gitnuro.domain.models.DiffResult
import com.jetpackduba.gitnuro.domain.models.DiffType
import com.jetpackduba.gitnuro.domain.models.EntryType
import com.jetpackduba.gitnuro.domain.models.LineType
import com.jetpackduba.gitnuro.domain.models.StatusEntry
import com.jetpackduba.gitnuro.domain.models.StatusType
import kotlinx.coroutines.runBlocking
import org.eclipse.jgit.api.Git
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.io.File
import java.nio.file.Files
import javax.inject.Provider

/**
 * Integration test for the JGit pipeline used by the diff pane. A real temporary repository is created and
 * modified, and [FormatDiffGitAction] is expected to produce the edited lines. It covers the working-tree
 * (unstaged) path, which is the only one that relies on [org.eclipse.jgit.diff.DiffFormatter.scan] to read
 * working-tree contents, and the staged path, which reads both blobs from the object database.
 */
class FormatDiffGitActionTest {
    @Test
    fun `unstaged worktree modification produces the expected hunk lines`() = runWithRepository { tempDir, _, action ->
        File(tempDir, FILE_NAME).writeText(MODIFIED_CONTENT)

        val diffResult = runBlocking {
            action(
                tempDir.absolutePath,
                DiffType.UncommittedDiff(
                    StatusEntry(FILE_NAME, StatusType.MODIFIED, EntryType.UNSTAGED),
                    EntryType.UNSTAGED,
                ),
                isDisplayFullFile = false,
            ).okOrNull()
        }

        assertContainsChangedLine(diffResult)
    }

    @Test
    fun `staged modification produces the expected hunk lines`() = runWithRepository { tempDir, git, action ->
        File(tempDir, FILE_NAME).writeText(MODIFIED_CONTENT)
        git.add().addFilepattern(FILE_NAME).call()

        val diffResult = runBlocking {
            action(
                tempDir.absolutePath,
                DiffType.UncommittedDiff(
                    StatusEntry(FILE_NAME, StatusType.MODIFIED, EntryType.STAGED),
                    EntryType.STAGED,
                ),
                isDisplayFullFile = false,
            ).okOrNull()
        }

        assertContainsChangedLine(diffResult)
    }

    private fun assertContainsChangedLine(diffResult: DiffResult?) {
        val textDiff = diffResult as? DiffResult.Text
        assertTrue(textDiff != null, "Expected a text diff but got $diffResult")

        val lines = textDiff!!.hunks.flatMap { hunk -> hunk.lines }

        assertTrue(
            lines.any { it.lineType == LineType.REMOVED && it.text == REMOVED_LINE },
            "Expected the removed line to be present, got $lines",
        )
        assertTrue(
            lines.any { it.lineType == LineType.ADDED && it.text == ADDED_LINE },
            "Expected the added line to be present, got $lines",
        )
    }

    private fun runWithRepository(block: (File, Git, FormatDiffGitAction) -> Unit) {
        val tempDir = Files.createTempDirectory("gitnuro-format-diff-test").toFile()
        val shellManager = ShellManager()
        val jgit = JGit(Provider { WindowsFs(shellManager) })

        try {
            Git.init().setDirectory(tempDir).call().use { git ->
                val file = File(tempDir, FILE_NAME)
                file.writeText(ORIGINAL_CONTENT)
                git.add().addFilepattern(FILE_NAME).call()
                git.commit()
                    .setNoVerify(true)
                    .setMessage("Initial commit")
                    .setAuthor(TEST_NAME, TEST_EMAIL)
                    .setCommitter(TEST_NAME, TEST_EMAIL)
                    .call()

                block(tempDir, git, createFormatDiffGitAction(jgit))
            }
        } finally {
            jgit.cleanup(tempDir.absolutePath)
            jgit.cleanup(File(tempDir, ".git").absolutePath)
            tempDir.deleteRecursively()
        }
    }

    private fun createFormatDiffGitAction(jgit: JGit): FormatDiffGitAction {
        val getRepositoryStateGitAction = GetRepositoryStateGitAction(jgit, RepositoryStateMapper())
        val getBranchesGitAction = GetBranchesGitAction(JGitBranchMapper(), jgit)
        val getCurrentBranchGitAction = GetCurrentBranchGitAction(getBranchesGitAction, jgit)
        val getDiffEntryFromStatusEntryGitAction = GetDiffEntryFromStatusEntryGitAction(
            getRepositoryStateGitAction,
            getCurrentBranchGitAction,
        )

        return FormatDiffGitAction(
            formatHunksGitAction = FormatHunksGitAction(),
            getDiffContentGitAction = GetDiffContentGitAction(
                RawFileManager(TempFilesManager(AppFilesManager())),
            ),
            canGenerateTextDiffGitAction = CanGenerateTextDiffGitAction(),
            getDiffEntryFromDiffTypeGitAction = GetDiffEntryFromDiffTypeGitAction(getDiffEntryFromStatusEntryGitAction),
            getSubmodulesGitAction = GetSubmodulesGitAction(jgit, JGitSubmoduleMapper()),
            textDiffFromDiffLinesGitAction = TextDiffFromDiffLinesGitAction(),
            jgit = jgit,
        )
    }

    private companion object {
        const val FILE_NAME = "a.txt"
        const val ORIGINAL_CONTENT = "line1\nline2\nline3\n"
        const val MODIFIED_CONTENT = "line1\nline2 changed\nline3\n"
        const val REMOVED_LINE = "line2\n"
        const val ADDED_LINE = "line2 changed\n"
        const val TEST_NAME = "Gitnuro Test"
        const val TEST_EMAIL = "test@gitnuro.local"
    }
}
