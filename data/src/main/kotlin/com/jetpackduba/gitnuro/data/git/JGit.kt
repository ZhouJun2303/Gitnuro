package com.jetpackduba.gitnuro.data.git

import com.jetpackduba.gitnuro.common.printError
import com.jetpackduba.gitnuro.domain.errors.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import org.eclipse.jgit.api.Git
import org.eclipse.jgit.util.FS
import org.eclipse.jgit.util.FS_Win32
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import javax.inject.Inject
import javax.inject.Provider
import javax.inject.Singleton

private const val TAG = "JGit"

/**
 * Delays used when a Git operation fails because the repository (or a ref) is locked. The number of
 * entries is the number of extra attempts: the block is retried at most twice.
 */
private val LOCK_RETRY_DELAYS_MS = longArrayOf(100L, 200L)

@Singleton
class JGit @Inject constructor(
    private val windowsFs: Provider<WindowsFs>,
) {
    private val repositories: MutableMap<String, Git> = ConcurrentHashMap()
    private val tabRefs: MutableMap<String, Int> = ConcurrentHashMap()

    /**
     * Registers one tab as a user of [repositoryPath]. The cached [Git] handle stays open until the
     * last tab that retained it releases it.
     */
    fun retain(repositoryPath: String) {
        tabRefs.merge(repositoryPath, 1, Int::plus)
    }

    /**
     * Releases the reference held by one tab. The handle is closed only when no other tab keeps the
     * same repository open, so closing one of several tabs on the same repository is safe.
     */
    fun release(repositoryPath: String) {
        val remaining = tabRefs.compute(repositoryPath) { _, count ->
            if (count == null || count <= 1) null else count - 1
        }

        if (remaining == null) {
            cleanup(repositoryPath)
        }
    }

    suspend fun <T> provide(
        repositoryPath: String,
        errorHandle: ((Exception) -> GitError)? = null,
        block: suspend EitherContext<GitError>.(Git) -> T,
    ) = either<T, GitError> {
        val cachedGit = repositories[repositoryPath]

        val git = if (cachedGit == null) {
            val newGit = handleException(
                exceptionMapper = { RepositoryReadError(it.message.orEmpty()) }
            ) {
                val fs = FS.detect()

                val fsToUse = if (fs is FS_Win32) {
                    windowsFs.get()
                } else {
                    fs
                }

                Git
                    .open(File(repositoryPath), fsToUse)
            }.bind()

            repositories[repositoryPath] = newGit
            newGit
        } else {
            cachedGit
        }

        runBlockWithLockRetry(errorHandle) { block(git) }
    }

    suspend fun <T> provideOptional(
        repositoryPath: String?,
        errorHandle: ((Exception) -> GitError)? = null,
        block: suspend EitherContext<GitError>.(Git?) -> T,
    ) = either<T, GitError> {

        val git = if (repositoryPath != null) {
            val cachedGit = repositories[repositoryPath]

            if (cachedGit == null) {
                val newGit = handleException(
                    exceptionMapper = { RepositoryReadError(it.message.orEmpty()) }
                ) {
                    Git
                        .open(File(repositoryPath))
                }.bind()

                repositories[repositoryPath] = newGit
                newGit
            } else {
                cachedGit
            }
        } else {
            null
        }

        runBlockWithLockRetry(errorHandle) { block(git) }
    }

    /**
     * Runs [block] and maps any exception to a [GitError], retrying a limited number of times when
     * the repository is locked by another process (index.lock, ref lock, ...).
     *
     * A locked Git operation normally fails before acquiring the lock, so re-running the whole
     * block is safe in the common case. For the rare operation that already produced a side effect
     * before hitting the lock, the effect could be repeated; that is an accepted trade-off for
     * transparent recovery.
     *
     * Cancellation is never mapped to an error nor retried: it must keep propagating.
     */
    private suspend fun <T> EitherContext<GitError>.runBlockWithLockRetry(
        errorHandle: ((Exception) -> GitError)?,
        block: suspend EitherContext<GitError>.() -> T,
    ): Either<T, GitError> {
        var lastError: GitError? = null

        for (attempt in 0..LOCK_RETRY_DELAYS_MS.size) {
            try {
                return Either.Ok(block())
            } catch (ex: CancellationException) {
                throw ex
            } catch (ex: Exception) {
                val error = errorHandle?.invoke(ex) ?: GitErrorMapper.map(ex)
                lastError = error
                val retryDelay = LOCK_RETRY_DELAYS_MS.getOrNull(attempt)

                if (error !is RepositoryLockedError || retryDelay == null) {
                    return Either.Err(error)
                }

                delay(retryDelay)
            }
        }

        return Either.Err(lastError ?: GenericError("Unknown error while accessing the repository"))
    }

    /**
     * Removes the cached [Git] handle for [repositoryPath] and closes it so the underlying file
     * handles are released. Never throws: closing a repository must not break tab disposal.
     *
     * Note that [JGit] is a singleton and the same [Git] instance can be shared by more than one
     * tab exploring the same repository. Closing it here means the other tabs will transparently
     * reopen the repository on their next operation.
     */
    fun cleanup(repositoryPath: String) {
        try {
            tabRefs.remove(repositoryPath)
        } catch (e: Exception) {
            printError(TAG, "Could not remove the references for $repositoryPath", e)
        }

        val git = try {
            repositories.remove(repositoryPath)
        } catch (e: Exception) {
            printError(TAG, "Could not remove the cached Git instance for $repositoryPath", e)
            null
        } ?: return

        try {
            git.close()
        } catch (e: Exception) {
            printError(TAG, "Could not close the Git repository at $repositoryPath", e)
        }
    }
}

