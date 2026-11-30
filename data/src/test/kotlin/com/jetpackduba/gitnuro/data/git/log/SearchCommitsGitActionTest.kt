package com.jetpackduba.gitnuro.data.git.log

import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.data.git.WindowsFs
import com.jetpackduba.gitnuro.data.mappers.JGitCommitMapper
import com.jetpackduba.gitnuro.data.mappers.JGitIdentityMapper
import com.jetpackduba.gitnuro.domain.ShellManager
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.interfaces.CommitSearchMode
import com.jetpackduba.gitnuro.domain.models.Commit
import kotlinx.coroutines.runBlocking
import org.eclipse.jgit.api.Git
import org.eclipse.jgit.lib.Constants
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.io.File
import java.nio.file.Files
import javax.inject.Provider

/**
 * Integration test for [SearchCommitsGitAction] against a temporary repository with commits on two
 * branches and files in several directories. It checks the TEXT, PATH and CONTENT query semantics,
 * the branch scope and the result limit.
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

    @Test
    fun `path search only matches commits that changed the path`() = runWithRepository { repositoryPath, action, _ ->
        val results = search(action, repositoryPath, query = "src/main", mode = CommitSearchMode.PATH)

        assertEquals(listOf("Add source file"), results.map { it.shortMessage })
    }

    @Test
    fun `path search includes root commit additions`() = runWithRepository { repositoryPath, action, _ ->
        val results = search(action, repositoryPath, query = ROOT_FILE, mode = CommitSearchMode.PATH)

        assertEquals(listOf("Initial commit"), results.map { it.shortMessage })
    }

    @Test
    fun `path search falls back for invalid path filters`() = runWithRepository { repositoryPath, action, _ ->
        // PathFilter.rejects a path made only of slashes, so the changed-path fallback is used
        val results = search(action, repositoryPath, query = "/", mode = CommitSearchMode.PATH)
        val messages = results.map { it.shortMessage }.toSet()

        assertTrue("Add source file" in messages)
        assertFalse("Initial commit" in messages)
    }

    @Test
    fun `path search honors scope and limit`() = runWithRepository { repositoryPath, action, heads ->
        val allBranches = search(action, repositoryPath, query = "src", mode = CommitSearchMode.PATH)
        assertEquals(
            setOf("Add source file", "Add legacy file", "Clean up legacy file", "Feature-only change"),
            allBranches.map { it.shortMessage }.toSet(),
        )

        val currentBranch = search(
            action = action,
            repositoryPath = repositoryPath,
            query = "src",
            mode = CommitSearchMode.PATH,
            currentBranchOnly = true,
            currentBranchHash = heads.main,
        )
        assertEquals(
            setOf("Add source file", "Add legacy file", "Clean up legacy file"),
            currentBranch.map { it.shortMessage }.toSet(),
        )

        val limited = search(action, repositoryPath, query = "src", mode = CommitSearchMode.PATH, limit = 2)
        assertEquals(2, limited.size)
    }

    @Test
    fun `content search matches added and removed lines`() = runWithRepository { repositoryPath, action, _ ->
        val results = search(action, repositoryPath, query = "needle", mode = CommitSearchMode.CONTENT)

        assertEquals(
            setOf("Add source file", "Add legacy file", "Clean up legacy file", "Feature-only change"),
            results.map { it.shortMessage }.toSet(),
        )
    }

    @Test
    fun `content search is case insensitive`() = runWithRepository { repositoryPath, action, _ ->
        val results = search(action, repositoryPath, query = "NeEdLe", mode = CommitSearchMode.CONTENT)

        assertEquals(4, results.size)
    }

    @Test
    fun `content search skips binary files`() = runWithRepository { repositoryPath, action, _ ->
        val results = search(action, repositoryPath, query = "needle", mode = CommitSearchMode.CONTENT)
        val messages = results.map { it.shortMessage }

        assertFalse("Add binary file" in messages)
        assertEquals(4, results.size)
    }

    @Test
    fun `content search honors scope and limit`() = runWithRepository { repositoryPath, action, heads ->
        val currentBranch = search(
            action = action,
            repositoryPath = repositoryPath,
            query = "needle",
            mode = CommitSearchMode.CONTENT,
            currentBranchOnly = true,
            currentBranchHash = heads.main,
        )
        assertEquals(
            setOf("Add source file", "Add legacy file", "Clean up legacy file"),
            currentBranch.map { it.shortMessage }.toSet(),
        )

        val limited = search(action, repositoryPath, query = "needle", mode = CommitSearchMode.CONTENT, limit = 2)
        assertEquals(2, limited.size)
    }

    private fun search(
        action: SearchCommitsGitAction,
        repositoryPath: String,
        query: String,
        mode: CommitSearchMode = CommitSearchMode.TEXT,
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
            mode = mode,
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
                commit(git, "Initial commit", "Alice", "alice@test.local", ROOT_FILE, "root\n")
                commit(git, "Add search feature", "Bob", "bob@test.local")
                commit(git, "Fix startup crash", "Carol", "carol@test.local")
                commit(git, "Add source file", "Erin", "erin@test.local", SRC_FILE, "val needle = 1\n")
                commit(git, "Add docs file", "Frank", "frank@test.local", DOCS_FILE, "# Docs\n")
                commit(git, "Add legacy file", "Grace", "grace@test.local", LEGACY_FILE, "val needle = 2\n")
                commit(git, "Clean up legacy file", "Heidi", "heidi@test.local", LEGACY_FILE, "val legacy = 0\n")
                commit(
                    git,
                    "Add binary file",
                    "Ivan",
                    "ivan@test.local",
                    BINARY_FILE,
                    byteContent = byteArrayOf(
                        'n'.code.toByte(),
                        'e'.code.toByte(),
                        'e'.code.toByte(),
                        'd'.code.toByte(),
                        'l'.code.toByte(),
                        'e'.code.toByte(),
                        0,
                        1,
                        2,
                    ),
                )

                val mainHead = checkNotNull(git.repository.resolve(Constants.HEAD))
                val originalBranch = checkNotNull(git.repository.branch)

                git.checkout().setCreateBranch(true).setName(FEATURE_BRANCH).call()
                commit(
                    git,
                    "Feature-only change",
                    "Dave",
                    "dave@test.local",
                    FEATURE_FILE,
                    "// needle in feature\n",
                )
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

    private fun commit(
        git: Git,
        message: String,
        authorName: String,
        authorEmail: String,
        filePath: String = FILE_NAME,
        content: String? = null,
        byteContent: ByteArray? = null,
    ) {
        val file = File(git.repository.workTree, filePath)
        file.parentFile?.mkdirs()

        when {
            byteContent != null -> file.writeBytes(byteContent)
            content != null -> file.writeText(content)
            else -> file.appendText("$message\n")
        }

        git.add().addFilepattern(filePath).call()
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
        const val ROOT_FILE = "root-only.txt"
        const val SRC_FILE = "src/main/App.kt"
        const val DOCS_FILE = "docs/README.md"
        const val LEGACY_FILE = "src/legacy/Old.kt"
        const val FEATURE_FILE = "src/feature/Feature.kt"
        const val BINARY_FILE = "assets/blob.bin"
        const val FEATURE_BRANCH = "feature"
        const val COMMITTER_NAME = "Gitnuro Test"
        const val COMMITTER_EMAIL = "committer@gitnuro.test"
    }
}
