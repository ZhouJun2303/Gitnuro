package com.jetpackduba.gitnuro.data.git.log

import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.data.git.WindowsFs
import com.jetpackduba.gitnuro.data.mappers.JGitCommitMapper
import com.jetpackduba.gitnuro.data.mappers.JGitIdentityMapper
import com.jetpackduba.gitnuro.domain.ShellManager
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.models.Commit
import kotlinx.coroutines.runBlocking
import org.eclipse.jgit.api.Git
import org.eclipse.jgit.lib.Constants
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.io.File
import java.nio.file.Files
import javax.inject.Provider

/**
 * Integration test for [SearchCommitsGitAction] against a temporary repository with commits on two
 * branches. It checks the query semantics (message, author, hash prefix), the branch scope and the
 * result limit.
 */
class SearchCommitsGitActionTest {
    @Test
    fun `message search is case insensitive`() = runWithRepository { repositoryPath, action, _ ->
        val results = search(action, repositoryPath, query = "SEARCH")

        assertEquals(listOf("Add search feature"), results.map { it.shortMessage })
    }

    @Test
    fun `author search matches author name and email`() = runWithRepository { repositoryPath, action, _ ->
        val results = search(action, repositoryPath, query = "BOB")

        assertEquals(listOf("Add search feature"), results.map { it.shortMessage })
    }

    @Test
    fun `hash prefix search finds the matching commit`() = runWithRepository { repositoryPath, action, heads ->
        val results = search(action, repositoryPath, query = heads.main.take(8))

        assertEquals(listOf(heads.main), results.map { it.hash })
    }

    @Test
    fun `searching all branches finds commits from other branches`() = runWithRepository { repositoryPath, action, _ ->
        val results = search(action, repositoryPath, query = "Feature-only", currentBranchOnly = false)

        assertEquals(listOf("Feature-only change"), results.map { it.shortMessage })
    }

    @Test
    fun `searching the current branch skips commits from other branches`() = runWithRepository { repositoryPath, action, heads ->
        val results = search(
            action = action,
            repositoryPath = repositoryPath,
            query = "Feature-only",
            currentBranchOnly = true,
            currentBranchHash = heads.main,
        )

        assertTrue(results.isEmpty(), "Expected no matches but got ${results.map { it.shortMessage }}")
    }

    @Test
    fun `limit caps the number of returned commits`() = runWithRepository { repositoryPath, action, _ ->
        val results = search(action, repositoryPath, query = COMMITTER_EMAIL, limit = 2)

        assertEquals(2, results.size)
    }

    @Test
    fun `blank query returns no results`() = runWithRepository { repositoryPath, action, _ ->
        val results = search(action, repositoryPath, query = "   ")

        assertTrue(results.isEmpty())
    }

    private fun search(
        action: SearchCommitsGitAction,
        repositoryPath: String,
        query: String,
        currentBranchOnly: Boolean = false,
        currentBranchHash: String? = null,
        limit: Int = 1000,
    ): List<Commit> = runBlocking {
        val commits = mutableListOf<Commit>()

        val result = action(
            repositoryPath = repositoryPath,
            query = query,
            currentBranchOnly = currentBranchOnly,
            currentBranchHash = currentBranchHash,
            limit = limit,
            onCommit = { commit -> commits.add(commit) },
        )

        assertTrue(result is Either.Ok<*>, "Expected a successful search but got $result")

        commits
    }

    private fun runWithRepository(block: (String, SearchCommitsGitAction, Heads) -> Unit) {
        val tempDir = Files.createTempDirectory("gitnuro-search-commits-test").toFile()
        val shellManager = ShellManager()
        val jgit = JGit(Provider { WindowsFs(shellManager) })

        try {
            Git.init().setDirectory(tempDir).call().use { git ->
                commit(git, "Initial commit", "Alice", "alice@test.local")
                commit(git, "Add search feature", "Bob", "bob@test.local")
                commit(git, "Fix startup crash", "Carol", "carol@test.local")

                val mainHead = checkNotNull(git.repository.resolve(Constants.HEAD))
                val originalBranch = checkNotNull(git.repository.branch)

                git.checkout().setCreateBranch(true).setName(FEATURE_BRANCH).call()
                commit(git, "Feature-only change", "Dave", "dave@test.local")
                val featureHead = checkNotNull(git.repository.resolve(Constants.HEAD))

                git.checkout().setName(originalBranch).call()

                block(
                    tempDir.absolutePath,
                    SearchCommitsGitAction(jgit, JGitCommitMapper(JGitIdentityMapper())),
                    Heads(main = mainHead.name, feature = featureHead.name),
                )
            }
        } finally {
            jgit.cleanup(tempDir.absolutePath)
            jgit.cleanup(File(tempDir, ".git").absolutePath)
            tempDir.deleteRecursively()
        }
    }

    private fun commit(git: Git, message: String, authorName: String, authorEmail: String) {
        val file = File(git.repository.workTree, FILE_NAME)
        file.appendText("$message\n")

        git.add().addFilepattern(FILE_NAME).call()
        git.commit()
            .setNoVerify(true)
            .setMessage(message)
            .setAuthor(authorName, authorEmail)
            .setCommitter(COMMITTER_NAME, COMMITTER_EMAIL)
            .call()
    }

    private data class Heads(val main: String, val feature: String)

    private companion object {
        const val FILE_NAME = "file.txt"
        const val FEATURE_BRANCH = "feature"
        const val COMMITTER_NAME = "Gitnuro Test"
        const val COMMITTER_EMAIL = "committer@gitnuro.test"
    }
}
