package com.jetpackduba.gitnuro.domain.interfaces

import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.models.Commit

/**
 * Walks the commit history of a repository and reports every commit that matches [query].
 *
 * Matching is case-insensitive against the full commit message, the author and committer name/email
 * and the commit hash prefix. An empty [query] produces no results on purpose: an empty search would
 * walk the whole history of the repository.
 *
 * Results are streamed through [onCommit] as they are found, in log order (topological, newest first),
 * so the UI can show partial results while a large history is still being scanned. [limit] caps the
 * number of reported commits.
 */
interface ISearchCommitsGitAction {
    suspend operator fun invoke(
        repositoryPath: String,
        query: String,
        currentBranchOnly: Boolean,
        currentBranchHash: String?,
        limit: Int = 1000,
        onCommit: suspend (Commit) -> Unit,
    ): Either<Unit, GitError>
}
