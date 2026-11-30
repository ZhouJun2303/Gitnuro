package com.jetpackduba.gitnuro.domain.models

/**
 * A Git repository discovered by scanning a directory tree.
 *
 * [name] is the repository directory name and [path] its normalized absolute path.
 */
data class RepositoryIndexEntry(
    val name: String,
    val path: String,
)
