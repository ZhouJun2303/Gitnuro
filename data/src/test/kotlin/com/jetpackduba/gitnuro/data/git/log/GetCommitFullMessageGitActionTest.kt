package com.jetpackduba.gitnuro.data.git.log

import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.data.git.WindowsFs
import com.jetpackduba.gitnuro.domain.ShellManager
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.okOrNull
import kotlinx.coroutines.runBlocking
import org.eclipse.jgit.api.Git
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.io.File
import java.nio.file.Files
import javax.inject.Provider

/**
 * Integration tests for [GetCommitFullMessageGitAction] against a temporary JGit repository. This is
 * the on-demand path used to recover the body of commits whose log entry only kept the subject.
 */
class GetCommitFullMessageGitActionTest {
    @Test
    fun `returns the full message of a multi line commit`() = runWithRepository { repositoryPath, hash, jgit ->
        val result = runBlocking { GetCommitFullMessageGitAction(jgit)(repositoryPath, hash) }

        assertEquals(MULTI_LINE_MESSAGE, result.okOrNull())
    }

    @Test
    fun `missing commit is reported as an error`() = runWithRepository { repositoryPath, _, jgit ->
        val result = runBlocking { GetCommitFullMessageGitAction(jgit)(repositoryPath, MISSING_HASH) }

        assertTrue(result is Either.Err<*>, "Expected an error but got $result")
    }

    private fun runWithRepository(block: (repositoryPath: String, hash: String, jgit: JGit) -> Unit) {
        val tempDir = Files.createTempDirectory("gitnuro-full-message-test").toFile()
        val shellManager = ShellManager()
        val jgit = JGit(Provider { WindowsFs(shellManager) })

        try {
            Git.init().setDirectory(tempDir).call().use { git ->
                File(tempDir, FILE_NAME).writeText("content")
                git.add().addFilepattern(FILE_NAME).call()

                val commit = git.commit()
                    .setNoVerify(true)
                    .setMessage(MULTI_LINE_MESSAGE)
                    .setAuthor(TEST_NAME, TEST_EMAIL)
                    .setCommitter(TEST_NAME, TEST_EMAIL)
                    .call()

                block(tempDir.absolutePath, commit.name, jgit)
            }
        } finally {
            jgit.cleanup(tempDir.absolutePath)
            jgit.cleanup(File(tempDir, ".git").absolutePath)
            tempDir.deleteRecursively()
        }
    }

    private companion object {
        const val FILE_NAME = "file.txt"
        const val MULTI_LINE_MESSAGE = "Subject line\n\nBody line"
        const val MISSING_HASH = "0000000000000000000000000000000000000000"
        const val TEST_NAME = "Gitnuro Test"
        const val TEST_EMAIL = "test@gitnuro.local"
    }
}
