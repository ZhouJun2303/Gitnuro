package com.jetpackduba.gitnuro.domain.interfaces

import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.models.Commit

/**
 * How the [ISearchCommitsGitAction] query is interpreted.
 */
enum class CommitSearchMode {
    /**
     * Matches the query against the commit message, author/committer name or email and the hash
     * prefix.
     */
    TEXT,

    /**
     * Matches commits that changed a path under the query (used as a path prefix, for example
     * `src/main`).
     */
    PATH,

    /**
     * Matches commits that added or removed a line containing the query.
     */
    CONTENT,
}

/**
 * Walks the commit history of a repository and reports every commit that matches [query] according
 * to [mode].
 *
 * Matching is case-insensitive. An empty [query] produces no results on purpose: an empty search
 * would walk the whole history of the repository.
 *
 * Results are streamed through [onCommit] as they are found, in log order (topological, newest first),
 * so the UI can show partial results while a large history is still being scanned. [limit] caps the
 * number of reported commits. PATH and CONTENT searches also stop after a bounded number of scanned
 * commits so a repository with a huge history cannot keep the search running forever.
 */
interface ISearchCommitsGitAction {
    suspend operator fun invoke(
        repositoryPath: String,
        query: String,
        currentBranchOnly: Boolean,
        currentBranchHash: String?,
        mode: CommitSearchMode = CommitSearchMode.TEXT,
        limit: Int = 1000,
        onCommit: suspend (Commit) -> Unit,
    ): Either<Unit, GitError>
}
