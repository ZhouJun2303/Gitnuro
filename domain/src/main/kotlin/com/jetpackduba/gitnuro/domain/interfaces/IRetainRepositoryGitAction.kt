package com.jetpackduba.gitnuro.domain.interfaces

/**
 * Registers the current tab as a user of the cached JGit handle for a repository. It must be paired
 * with [ICloseRepositoryGitAction] when the tab stops using the repository.
 */
interface IRetainRepositoryGitAction {
    operator fun invoke(repositoryPath: String)
}
