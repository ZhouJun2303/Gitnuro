package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.common.printError
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.interfaces.CommitSearchMode
import com.jetpackduba.gitnuro.domain.interfaces.ISearchCommitsGitAction
import com.jetpackduba.gitnuro.domain.models.Commit
import com.jetpackduba.gitnuro.domain.repositories.RepositoryDataRepository
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import javax.inject.Inject

private const val TAG = "SearchCommitsUseCase"

/**
 * Streams the commits of the current repository that match [query] according to [mode]. The flow is
 * cold: every collector starts a new search, and cancelling the collection (for example, when the
 * dialog is closed or a new query is typed) cancels the underlying walk.
 *
 * Git errors are logged instead of thrown so a failed search never breaks the screen.
 */
class SearchCommitsUseCase @Inject constructor(
    private val searchCommitsGitAction: ISearchCommitsGitAction,
    private val repositoryDataRepository: RepositoryDataRepository,
) {
    operator fun invoke(
        query: String,
        currentBranchOnly: Boolean,
        currentBranchHash: String?,
        mode: CommitSearchMode = CommitSearchMode.TEXT,
        limit: Int = DEFAULT_SEARCH_LIMIT,
    ): Flow<Commit> = flow {
        val repositoryPath = repositoryDataRepository.repositoryPath ?: return@flow

        try {
            val result = searchCommitsGitAction(
                repositoryPath = repositoryPath,
                query = query,
                currentBranchOnly = currentBranchOnly,
                currentBranchHash = currentBranchHash,
                mode = mode,
                limit = limit,
                onCommit = { commit -> emit(commit) },
            )

            if (result is Either.Err) {
                printError(TAG, "Could not search commits: ${result.error}")
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            printError(TAG, "Unexpected error while searching commits: ${e.message}", e)
        }
    }

    companion object {
        const val DEFAULT_SEARCH_LIMIT = 1000
    }
}
