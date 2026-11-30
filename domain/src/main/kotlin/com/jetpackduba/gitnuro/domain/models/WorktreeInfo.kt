package com.jetpackduba.gitnuro.domain.models

/**
 * A worktree registered in a repository, as reported by `git worktree list --porcelain`.
 *
 * @param path Absolute path of the worktree.
 * @param head Commit currently checked out in the worktree, if any.
 * @param branch Local branch checked out in the worktree (without the `refs/heads/` prefix), if any.
 * @param isBare Whether this is the repository's bare main worktree.
 * @param isDetached Whether the worktree is in detached HEAD state.
 * @param isLocked Whether the worktree is locked (`git worktree lock`).
 * @param isPrunable Whether Git considers the worktree prunable (its directory is missing).
 */
data class WorktreeInfo(
    val path: String,
    val head: String?,
    val branch: String?,
    val isBare: Boolean,
    val isDetached: Boolean,
    val isLocked: Boolean,
    val isPrunable: Boolean,
) {
    val shortHead: String?
        get() = head?.take(SHORT_HASH_LENGTH)

    companion object {
        private const val SHORT_HASH_LENGTH = 7
    }
}
