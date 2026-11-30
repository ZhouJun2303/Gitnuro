package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.GitConstants
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Assumptions.assumeTrue
import org.junit.jupiter.api.Test
import java.io.File

class WatchedPathsTest {
    private val worktreePath = File("test-repo").absolutePath
    private val repositoryPath = File(worktreePath, ".git").absolutePath

    @Test
    fun `same native path is equal`() {
        assertTrue(WatchedPaths.isSamePath(repositoryPath, repositoryPath))
    }

    @Test
    fun `path with trailing separator is equal to the same path without it`() {
        assertTrue(WatchedPaths.isSamePath(repositoryPath + File.separator, repositoryPath))
        assertTrue(WatchedPaths.isSamePath(repositoryPath, repositoryPath + File.separator))
    }

    @Test
    fun `forward slashes match native separators`() {
        val forwardSlashes = repositoryPath.replace(File.separatorChar, '/')

        assertTrue(WatchedPaths.isSamePath(forwardSlashes, repositoryPath))
    }

    @Test
    fun `mixed separators match native separators`() {
        val lastSeparatorIndex = repositoryPath.lastIndexOf(File.separatorChar)
        val mixed = repositoryPath.substring(0, lastSeparatorIndex) +
                "/" +
                repositoryPath.substring(lastSeparatorIndex + 1)

        assertTrue(WatchedPaths.isSamePath(mixed, repositoryPath))
    }

    @Test
    fun `backslashes match native separators on Windows`() {
        assumeTrue(File.separatorChar == '\\', "Windows-only check")

        val forwardSlashes = repositoryPath.replace('\\', '/')
        val backslashes = repositoryPath.replace('/', '\\')

        assertTrue(WatchedPaths.isSamePath(forwardSlashes, repositoryPath))
        assertTrue(WatchedPaths.isSamePath(backslashes, repositoryPath))
    }

    @Test
    fun `path comparison is case insensitive on Windows`() {
        assumeTrue(File.separatorChar == '\\', "Windows-only check")

        assertTrue(WatchedPaths.isSamePath(repositoryPath.uppercase(), repositoryPath))
    }

    @Test
    fun `different paths are not equal`() {
        val otherPath = File(File(worktreePath).parentFile, ".git").absolutePath

        assertFalse(WatchedPaths.isSamePath(repositoryPath, otherPath))
    }

    @Test
    fun `all git message files inside the repository are detected`() {
        val messageFileNames = listOf(
            GitConstants.COMMIT_MSG,
            GitConstants.MERGE_MSG,
            GitConstants.SQUASH_MSG,
        )

        for (fileName in messageFileNames) {
            val eventPath = File(repositoryPath, fileName).absolutePath
            assertTrue(
                WatchedPaths.isCommitMessageFile(eventPath, repositoryPath),
                "Expected $eventPath to be detected as a message file"
            )
        }
    }

    @Test
    fun `message file built with a forward slash matches a native repository path`() {
        // Regression check for the old "repositoryPath/COMMIT_EDITMSG" concatenation that never
        // matched on Windows.
        val eventPath = repositoryPath + "/" + GitConstants.COMMIT_MSG

        assertTrue(WatchedPaths.isCommitMessageFile(eventPath, repositoryPath))
    }

    @Test
    fun `message file with the same name in another repository is not detected`() {
        val otherRepositoryPath = File(File(File(worktreePath).parentFile, "other-repo"), ".git").absolutePath
        val eventPath = File(otherRepositoryPath, GitConstants.COMMIT_MSG).absolutePath

        assertFalse(WatchedPaths.isCommitMessageFile(eventPath, repositoryPath))
    }

    @Test
    fun `other files inside the repository are not message files`() {
        val eventPath = File(repositoryPath, "index").absolutePath

        assertFalse(WatchedPaths.isCommitMessageFile(eventPath, repositoryPath))
    }

    @Test
    fun `probe files are detected`() {
        val probePath = File(repositoryPath, ".probe-1234567890").absolutePath

        assertTrue(WatchedPaths.isProbeFile(probePath))
    }

    @Test
    fun `regular files are not probe files`() {
        assertFalse(WatchedPaths.isProbeFile(File(repositoryPath, GitConstants.COMMIT_MSG).absolutePath))
        assertFalse(WatchedPaths.isProbeFile(File(worktreePath, "probe-file.txt").absolutePath))
    }

    @Test
    fun `events inside the repository are detected`() {
        val eventPath = File(repositoryPath, GitConstants.COMMIT_MSG).absolutePath

        assertTrue(WatchedPaths.isInsideRepository(eventPath, repositoryPath))
    }

    @Test
    fun `worktree events are not inside the git directory`() {
        val eventPath = File(worktreePath, "src/Main.kt").absolutePath

        assertFalse(WatchedPaths.isInsideRepository(eventPath, repositoryPath))
    }

    @Test
    fun `sibling directory with a shared prefix is not inside the repository`() {
        val siblingPath = File(File(repositoryPath).parentFile, ".git-hooks").absolutePath
        val eventPath = File(siblingPath, "pre-commit").absolutePath

        assertFalse(WatchedPaths.isInsideRepository(eventPath, repositoryPath))
    }

    @Test
    fun `invalid paths fall back to string comparison without throwing`() {
        val invalidPath = "invalid\u0000path"

        assertTrue(WatchedPaths.isSamePath(invalidPath, invalidPath))
        assertFalse(WatchedPaths.isSamePath(invalidPath, repositoryPath))
        assertFalse(WatchedPaths.isInsideRepository(invalidPath, repositoryPath))
    }
}
