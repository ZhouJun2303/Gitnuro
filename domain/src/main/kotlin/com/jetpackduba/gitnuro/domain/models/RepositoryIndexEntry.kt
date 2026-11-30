package com.jetpackduba.gitnuro.domain.models

/**
 * A Git repository discovered by scanning a directory tree.
 *
 * [name] is the repository directory name and [path] its normalized absolute path. When the entry comes from a
 * multi-workspace scan, [rootId] and [rootPath] identify the [WorkspaceRoot] that produced it; both are null for
 * plain single-folder scans.
 */
data class RepositoryIndexEntry(
    val name: String,
    val path: String,
    val rootId: String? = null,
    val rootPath: String? = null,
)
