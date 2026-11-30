package com.jetpackduba.gitnuro.domain.models

import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.Json

/**
 * A named folder that is scanned for Git repositories. Roots are persisted to the app settings and are shown
 * as groups by the repositories & workspaces dialog.
 *
 * [id] is stable while the root exists and is used as a UI key; [path] is the canonical path of the folder.
 */
@Serializable
data class WorkspaceRoot(
    val id: String,
    val name: String,
    val path: String,
)

/**
 * Result of scanning a single workspace root. [errorMessage] is set when that root could not be scanned;
 * the remaining roots are always scanned regardless.
 */
data class WorkspaceScanResult(
    val root: WorkspaceRoot,
    val entries: List<RepositoryIndexEntry>,
    val errorMessage: String? = null,
)

/** State of the aggregated repository index shown by the repositories & workspaces dialog. */
sealed interface WorkspaceIndexState {
    data object Idle : WorkspaceIndexState
    data object Scanning : WorkspaceIndexState
    data class Loaded(
        val results: List<WorkspaceScanResult>,
        val elapsedMillis: Long = 0L,
    ) : WorkspaceIndexState

    data class Failed(val message: String) : WorkspaceIndexState
}

/** Pure helpers used by the multi-workspace repository index. */
object WorkspaceIndexing {
    private val json = Json {
        ignoreUnknownKeys = true
        isLenient = true
        encodeDefaults = true
    }

    private val rootsSerializer = ListSerializer(WorkspaceRoot.serializer())

    fun encodeRoots(roots: List<WorkspaceRoot>): String = json.encodeToString(rootsSerializer, roots)

    /**
     * Decodes the persisted workspace roots. Malformed or partially unknown data is treated as an empty list so
     * that a corrupted settings document never prevents the app from starting. Roots without a path are dropped
     * because they can never be scanned.
     */
    fun decodeRoots(raw: String?): List<WorkspaceRoot> {
        if (raw.isNullOrBlank()) return emptyList()

        return runCatching { json.decodeFromString(rootsSerializer, raw) }
            .getOrDefault(emptyList())
            .filter { it.path.isNotBlank() }
            // Ids are used as LazyColumn keys, so duplicates (only possible with hand-edited data) must not reach the UI.
            .distinctBy { it.id }
    }

    /** Sorts scan groups by root name (case-insensitive), using the path to break ties. */
    fun sortResults(results: List<WorkspaceScanResult>): List<WorkspaceScanResult> =
        results.sortedWith { a, b ->
            val nameComparison = a.root.name.compareTo(b.root.name, ignoreCase = true)

            if (nameComparison != 0) {
                nameComparison
            } else {
                a.root.path.compareTo(b.root.path, ignoreCase = true)
            }
        }

    /**
     * Whether [roots] already contains a root for [canonicalPath]. [ignoreCase] should be true on file systems
     * that are case-insensitive (Windows) so the same folder is not added twice.
     */
    fun containsRootPath(roots: List<WorkspaceRoot>, canonicalPath: String, ignoreCase: Boolean): Boolean =
        roots.any { root ->
            if (ignoreCase) root.path.equals(canonicalPath, ignoreCase = true) else root.path == canonicalPath
        }
}
