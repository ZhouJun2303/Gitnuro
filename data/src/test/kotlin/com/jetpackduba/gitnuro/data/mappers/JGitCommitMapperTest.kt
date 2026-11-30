package com.jetpackduba.gitnuro.data.mappers

import org.eclipse.jgit.api.Git
import org.eclipse.jgit.revwalk.RevCommit
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.io.File
import java.nio.file.Files

/**
 * Tests for [JGitCommitMapper]. The domain model only keeps the subject of each commit message in
 * memory and flags whether the rest of the message still has to be loaded from the repository.
 */
class JGitCommitMapperTest {
    private val mapper = JGitCommitMapper(JGitIdentityMapper())

    @Test
    fun `multi line message keeps only the subject and is marked incomplete`() = runWithRepository { git ->
        val commit = mapper.toDomain(createCommit(git, MULTI_LINE_MESSAGE))

        assertEquals("Subject line", commit.message)
        assertEquals("Subject line", commit.shortMessage)
        assertFalse(commit.isMessageComplete)
    }

    @Test
    fun `single line message is kept as is and is marked complete`() = runWithRepository { git ->
        val commit = mapper.toDomain(createCommit(git, SINGLE_LINE_MESSAGE))

        assertEquals(SINGLE_LINE_MESSAGE, commit.message)
        assertEquals(SINGLE_LINE_MESSAGE, commit.shortMessage)
        assertTrue(commit.isMessageComplete)
    }

    private fun createCommit(git: Git, message: String): RevCommit {
        File(git.repository.workTree, FILE_NAME).appendText("change\n")
        git.add().addFilepattern(FILE_NAME).call()

        return git.commit()
            .setNoVerify(true)
            .setMessage(message)
            .setAuthor(TEST_NAME, TEST_EMAIL)
            .setCommitter(TEST_NAME, TEST_EMAIL)
            .call()
    }

    private fun runWithRepository(block: (Git) -> Unit) {
        val tempDir = Files.createTempDirectory("gitnuro-commit-mapper-test").toFile()

        try {
            Git.init().setDirectory(tempDir).call().use { git ->
                block(git)
            }
        } finally {
            tempDir.deleteRecursively()
        }
    }

    private companion object {
        const val FILE_NAME = "file.txt"
        const val SINGLE_LINE_MESSAGE = "Single line message"
        const val MULTI_LINE_MESSAGE = "Subject line\n\nBody line"
        const val TEST_NAME = "Gitnuro Test"
        const val TEST_EMAIL = "test@gitnuro.local"
    }
}
