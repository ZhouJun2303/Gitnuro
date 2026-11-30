package com.jetpackduba.gitnuro.data.repositories

import com.jetpackduba.gitnuro.domain.models.RepositoryIndexEntry
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.AfterEach
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.BeforeEach
import org.junit.jupiter.api.Test
import java.io.File
import java.nio.file.Files
import java.nio.file.Path

class FileSystemRepositoryScannerTest {

    private lateinit var tempDir: Path
    private val scanner = FileSystemRepositoryScanner()

    @BeforeEach
    fun setUp() {
        tempDir = Files.createTempDirectory("gitnuro-repository-index")
    }

    @AfterEach
    fun tearDown() {
        tempDir.toFile().deleteRecursively()
    }

    @Test
    fun `finds repositories at the root and in nested directories`() {
        createRepository("repoA")
        createRepository("group/repoB")

        val foundPaths = scan().map { it.path }.toSet()

        assertEquals(
            setOf(canonical(tempDir.resolve("repoA")), canonical(tempDir.resolve("group/repoB"))),
            foundPaths,
        )
    }

    @Test
    fun `finds the root directory when it is a repository`() {
        val root = createRepository("")

        val found = scan(root = root)

        assertEquals(listOf(canonical(root.toPath())), found.map { it.path })
    }

    @Test
    fun `finds nested repositories inside another repository`() {
        createRepository("outer")
        createRepository("outer/inner")

        val foundPaths = scan().map { it.path }.toSet()

        assertEquals(
            setOf(canonical(tempDir.resolve("outer")), canonical(tempDir.resolve("outer/inner"))),
            foundPaths,
        )
    }

    @Test
    fun `a git marker file is treated as a repository`() {
        val worktree = createRepository("worktree", gitMarkerIsFile = true)

        val found = scan()

        assertEquals(listOf(canonical(worktree.toPath())), found.map { it.path })
    }

    @Test
    fun `ignored and hidden directories are not scanned`() {
        createRepository("visible")
        createRepository("node_modules/hiddenRepo")
        createRepository("build/hiddenRepo")
        createRepository("target/hiddenRepo")
        createRepository(".gradle/hiddenRepo")
        createRepository(".idea/hiddenRepo")
        createRepository("vendor/hiddenRepo")
        createRepository(".hidden/hiddenRepo")

        val foundPaths = scan().map { it.path }

        assertEquals(listOf(canonical(tempDir.resolve("visible"))), foundPaths)
    }

    @Test
    fun `directories deeper than maxDepth are not scanned`() {
        createRepository("repoAtDepth1")
        createRepository("level1/repoAtDepth2")

        val foundAtDepthOne = scan(maxDepth = 1).map { it.path }
        val foundAtDepthTwo = scan(maxDepth = 2).map { it.path }

        assertEquals(listOf(canonical(tempDir.resolve("repoAtDepth1"))), foundAtDepthOne)
        assertEquals(
            setOf(
                canonical(tempDir.resolve("repoAtDepth1")),
                canonical(tempDir.resolve("level1/repoAtDepth2")),
            ),
            foundAtDepthTwo.toSet(),
        )
    }

    @Test
    fun `maxDepth zero only checks the root directory`() {
        createRepository("")
        createRepository("child")

        val found = scan(maxDepth = 0)

        assertEquals(listOf(canonical(tempDir)), found.map { it.path })
    }

    @Test
    fun `results are limited to maxResults`() {
        createRepository("repoA")
        createRepository("repoB")
        createRepository("repoC")

        val found = scan(maxResults = 2)

        assertEquals(2, found.size)
        assertEquals(listOf("repoA", "repoB"), found.map { it.name })
    }

    @Test
    fun `an empty directory returns no repositories`() {
        val found = scan()

        assertTrue(found.isEmpty())
    }

    @Test
    fun `entry name matches the repository directory name`() {
        createRepository("my-project")

        val found = scan()

        assertEquals("my-project", found.single().name)
    }

    private fun scan(
        root: File = tempDir.toFile(),
        maxDepth: Int = 4,
        maxResults: Int = 500,
    ): List<RepositoryIndexEntry> = runBlocking {
        scanner.scan(root, maxDepth, maxResults)
    }

    private fun createRepository(
        relativePath: String,
        gitMarkerIsFile: Boolean = false,
    ): File {
        val directory = if (relativePath.isEmpty()) {
            tempDir.toFile()
        } else {
            tempDir.resolve(relativePath).toFile()
        }

        assertTrue(directory.isDirectory || directory.mkdirs(), "Could not create $directory")

        val gitMarker = File(directory, ".git")

        if (gitMarkerIsFile) {
            gitMarker.writeText("gitdir: ../.git/worktrees/sample")
        } else {
            assertTrue(gitMarker.isDirectory || gitMarker.mkdirs(), "Could not create $gitMarker")
        }

        return directory
    }

    private fun canonical(path: Path): String = path.toFile().canonicalPath
}
