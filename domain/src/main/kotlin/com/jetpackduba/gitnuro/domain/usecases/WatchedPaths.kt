package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.GitConstants
import java.io.File
import java.nio.file.InvalidPathException
import java.nio.file.Path

/**
 * Helpers to compare paths reported by the file changes watcher with the paths used by the app.
 *
 * The watcher (backed by the Rust `notify` crate) reports native paths, while the app used to build
 * expected paths by plain string concatenation with a hardcoded `/`. That never matches on Windows
 * because the app path uses `\` (e.g. `C:\repo\.git` + `/` + `COMMIT_EDITMSG`). All comparisons here
 * go through [Path], which normalizes separators and, on Windows, compares case-insensitively.
 */
object WatchedPaths {
    private const val PROBE_FILE_PREFIX = ".probe-"

    private val commitMessageFileNames = setOf(
        GitConstants.COMMIT_MSG,
        GitConstants.MERGE_MSG,
        GitConstants.SQUASH_MSG,
    )

    private val isWindowsFileSystem: Boolean by lazy {
        File.separatorChar == '\\'
    }

    /**
     * Returns true when both strings point to the same path once normalized.
     */
    fun isSamePath(a: String, b: String): Boolean {
        val pathA = toPathOrNull(a) ?: return fallbackStringEquals(a, b)
        val pathB = toPathOrNull(b) ?: return fallbackStringEquals(a, b)

        return pathA.normalize() == pathB.normalize()
    }

    /**
     * Returns true when the event path refers to a git message file (COMMIT_EDITMSG, MERGE_MSG or
     * SQUASH_MSG) located somewhere inside the repository directory.
     */
    fun isCommitMessageFile(eventPath: String, repositoryPath: String): Boolean {
        val fileName = fileNameOf(eventPath) ?: return false

        if (fileName !in commitMessageFileNames) {
            return false
        }

        return isInsideRepository(eventPath, repositoryPath)
    }

    /**
     * Returns true for the temporary probe files created by JGit (e.g. `.probe-abc123`).
     */
    fun isProbeFile(eventPath: String): Boolean {
        val fileName = fileNameOf(eventPath) ?: return false

        return fileName.startsWith(PROBE_FILE_PREFIX)
    }

    /**
     * Returns true when [eventPath] is equal to or a descendant of [repositoryPath].
     */
    fun isInsideRepository(eventPath: String, repositoryPath: String): Boolean {
        val event = toPathOrNull(eventPath) ?: return false
        val repository = toPathOrNull(repositoryPath) ?: return false

        return event.normalize().startsWith(repository.normalize())
    }

    private fun toPathOrNull(path: String): Path? = try {
        Path.of(path)
    } catch (e: InvalidPathException) {
        null
    } catch (e: Exception) {
        // Be conservative: a malformed path reported by the watcher must never crash the
        // coroutine that collects the events.
        null
    }

    private fun fileNameOf(path: String): String? {
        val parsed = toPathOrNull(path)

        if (parsed != null) {
            return parsed.fileName?.toString()
        }

        // Fallback for invalid paths: extract the last segment manually.
        return path
            .substringAfterLast('/')
            .substringAfterLast('\\')
            .takeIf { it.isNotEmpty() }
    }

    private fun fallbackStringEquals(a: String, b: String): Boolean {
        return if (isWindowsFileSystem) {
            a.equals(b, ignoreCase = true)
        } else {
            a == b
        }
    }
}
