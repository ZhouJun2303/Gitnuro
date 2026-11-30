package com.jetpackduba.gitnuro.domain.models

/**
 * A lock held on a file tracked by Git LFS, as reported by `git lfs locks --json`.
 *
 * @param id Server-side identifier of the lock. It can be empty when the server does not provide one.
 * @param path Repository-relative path of the locked file.
 * @param ownerName Name of the user that owns the lock, if the server reports it.
 */
data class LfsLockInfo(
    val id: String,
    val path: String,
    val ownerName: String?,
)
