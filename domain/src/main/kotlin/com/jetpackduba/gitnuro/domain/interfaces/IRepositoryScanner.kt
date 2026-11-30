package com.jetpackduba.gitnuro.domain.interfaces

import com.jetpackduba.gitnuro.domain.models.RepositoryIndexEntry
import java.io.File

/**
 * Scans a directory tree looking for Git repositories (directories that contain a `.git` directory or
 * file). Implementations must not follow symbolic links and must be cancellation-friendly.
 */
interface IRepositoryScanner {
    /**
     * @param root directory where the scan starts.
     * @param maxDepth maximum depth to descend. The root itself is depth 0, so a repository inside a
     * direct child of [root] is at depth 1. A value of 0 only checks [root] itself.
     * @param maxResults maximum number of repositories to return. Scanning stops once the limit is
     * reached.
     */
    suspend fun scan(
        root: File,
        maxDepth: Int = DEFAULT_MAX_DEPTH,
        maxResults: Int = DEFAULT_MAX_RESULTS,
    ): List<RepositoryIndexEntry>

    companion object {
        const val DEFAULT_MAX_DEPTH = 4
        const val DEFAULT_MAX_RESULTS = 500

        /** Directories that are never descended into: VCS metadata, build output and dependency caches. */
        val IGNORED_DIRECTORY_NAMES = setOf(
            ".git",
            "node_modules",
            "build",
            "target",
            ".gradle",
            ".idea",
            ".vscode",
            "dist",
            "out",
            "venv",
            ".venv",
            "vendor",
        )
    }
}
