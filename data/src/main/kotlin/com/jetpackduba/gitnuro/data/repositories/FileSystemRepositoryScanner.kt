package com.jetpackduba.gitnuro.data.repositories

import com.jetpackduba.gitnuro.domain.interfaces.IRepositoryScanner
import com.jetpackduba.gitnuro.domain.models.RepositoryIndexEntry
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import java.io.File
import java.nio.file.Files
import javax.inject.Inject

/**
 * Walks a directory tree (breadth-first) looking for directories that contain a `.git` marker
 * (either a directory or a file, as used by worktrees and submodules).
 *
 * - Does not follow symbolic links, except for the root itself (explicitly chosen by the user).
 * - Skips hidden and heavy directories such as `node_modules`, `build` or `target`.
 * - Checks for cancellation on every visited directory.
 * - Stops after [IRepositoryScanner.DEFAULT_MAX_RESULTS] repositories or when [maxDepth] is reached.
 * - Errors reading individual directories (for example permission errors) are ignored.
 */
class FileSystemRepositoryScanner @Inject constructor() : IRepositoryScanner {

    override suspend fun scan(
        root: File,
        maxDepth: Int,
        maxResults: Int,
    ): List<RepositoryIndexEntry> = withContext(Dispatchers.IO) {
        if (!root.isDirectory || maxDepth < 0 || maxResults <= 0) {
            return@withContext emptyList()
        }

        val repositories = mutableListOf<RepositoryIndexEntry>()
        val visitedDirectories = mutableSetOf<String>()
        val pendingDirectories = ArrayDeque<Pair<File, Int>>()

        pendingDirectories.addLast(root to 0)

        while (pendingDirectories.isNotEmpty() && repositories.size < maxResults) {
            currentCoroutineContext().ensureActive()

            val (directory, depth) = pendingDirectories.removeFirst()

            if (!directory.isDirectory) continue
            if (directory != root && Files.isSymbolicLink(directory.toPath())) continue

            // Canonical paths also resolve junctions on Windows, so a loop is visited only once.
            val canonicalPath = canonicalPathOf(directory) ?: continue
            if (!visitedDirectories.add(canonicalPath)) continue

            if (isGitRepository(directory)) {
                repositories.add(
                    RepositoryIndexEntry(
                        name = directory.name,
                        path = canonicalPath,
                    )
                )

                if (repositories.size >= maxResults) break
            }

            if (depth >= maxDepth) continue

            // listFiles() returns null (or throws) when the directory cannot be read; skip it.
            val children = runCatching { directory.listFiles() }.getOrNull() ?: continue

            children
                .asSequence()
                .filter { it.isDirectory }
                .filterNot { Files.isSymbolicLink(it.toPath()) }
                .filterNot { isIgnoredDirectory(it.name) }
                .sortedBy { it.name.lowercase() }
                .forEach { pendingDirectories.addLast(it to depth + 1) }
        }

        repositories
    }

    private fun isGitRepository(directory: File): Boolean {
        val gitMarker = File(directory, GIT_DIRECTORY_NAME)
        return gitMarker.isDirectory || gitMarker.isFile
    }

    private fun isIgnoredDirectory(name: String): Boolean {
        // Hidden directories (.git included) are never descended into.
        return name.startsWith(".") || name.lowercase() in IGNORED_LOWERCASE_NAMES
    }

    private fun canonicalPathOf(directory: File): String? {
        return runCatching { directory.canonicalPath }.getOrNull()
            ?: runCatching { directory.absoluteFile.normalize().path }.getOrNull()
    }

    private companion object {
        const val GIT_DIRECTORY_NAME = ".git"

        val IGNORED_LOWERCASE_NAMES = IRepositoryScanner.IGNORED_DIRECTORY_NAMES
            .map { it.lowercase() }
            .toSet()
    }
}
