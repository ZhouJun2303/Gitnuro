package com.jetpackduba.gitnuro.domain.interfaces

/**
 * Releases the cached JGit handle associated with a repository. Used when a tab is closed so the
 * underlying file handles are not kept alive until the app exits.
 */
interface ICloseRepositoryGitAction {
    operator fun invoke(repositoryPath: String)
}
