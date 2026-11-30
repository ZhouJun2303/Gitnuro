package com.jetpackduba.gitnuro.domain.errors

sealed interface AppError

sealed interface GitError : AppError


data class GenericError(val message: String, val exception: Exception? = null) : GitError

sealed interface CreateBranchError : GitError {
    data class BranchAlreadyExists(val name: String): CreateBranchError
    data class NameNotAllowed(val name: String): CreateBranchError
}

/**
 * Repository path for current tab is not set
 */
data object RepositoryPathNotSetError : GitError

/**
 * Errors reading information from a repository (such as branches, status, etc.)
 */
data class RepositoryReadError(val message: String) : GitError

data class HookRejectionError(val message: String): GitError

/**
 * Another Git process (or a stale lock file) is using the repository. The operation can be
 * retried once the lock is released.
 */
data object RepositoryLockedError : GitError

/**
 * The operation (checkout, merge, ...) would overwrite local changes. [paths] contains the
 * affected files when JGit reports them.
 *
 * The user must commit or stash the local changes before retrying.
 */
data class LocalChangesOverwrittenError(val paths: List<String> = emptyList()) : GitError

/**
 * The repository still contains unresolved conflicts that must be resolved before continuing.
 * [paths] contains the affected files when they can be determined.
 */
data class UnresolvedConflictsError(val paths: List<String> = emptyList()) : GitError

/**
 * The remote rejected the provided credentials.
 */
data class AuthenticationFailedError(val message: String) : GitError

sealed interface StashChangesError: GitError {
    data object NoDataToStash: StashChangesError
}

sealed interface FSWatchError: AppError {

}

sealed interface OpenRepoError: AppError {
    data object DirectoryNotFoundError : OpenRepoError
    data object PathIsNotDirectory : OpenRepoError
    data object RepositoryNotFoundInPath : OpenRepoError
    data class RepositoryLoadFailed(val error: String) : OpenRepoError
}

sealed interface SshSigningError : AppError {
    data class InvalidPassword(val password: String): SshSigningError
    data class KeyNotFound(val path: String): SshSigningError
}