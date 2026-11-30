package com.jetpackduba.gitnuro.data.git.log

import com.jetpackduba.gitnuro.common.printError
import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.data.mappers.JGitCommitMapper
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.interfaces.ISearchCommitsGitAction
import com.jetpackduba.gitnuro.domain.models.Commit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import org.eclipse.jgit.lib.Constants
import org.eclipse.jgit.lib.ObjectId
import org.eclipse.jgit.lib.Ref
import org.eclipse.jgit.lib.Repository
import org.eclipse.jgit.revwalk.RevCommit
import org.eclipse.jgit.revwalk.RevSort
import org.eclipse.jgit.revwalk.RevWalk
import javax.inject.Inject

private const val TAG = "SearchCommitsGitAction"

/**
 * How many commits are walked before checking whether the coroutine running the search was cancelled
 * (for example, because the user typed a new query or closed the dialog).
 */
private const val COMMITS_BEFORE_CANCELLATION_CHECK = 64

class SearchCommitsGitAction @Inject constructor(
    private val jgit: JGit,
    private val commitMapper: JGitCommitMapper,
) : ISearchCommitsGitAction {
    override suspend operator fun invoke(
        repositoryPath: String,
        query: String,
        currentBranchOnly: Boolean,
        currentBranchHash: String?,
        limit: Int,
        onCommit: suspend (Commit) -> Unit,
    ): Either<Unit, GitError> = jgit.provide(repositoryPath) { git ->
        val trimmedQuery = query.trim()

        // An empty query would walk the entire repository, so it is treated as "no results".
        if (trimmedQuery.isEmpty() || limit <= 0) {
            return@provide
        }

        withContext(Dispatchers.IO) {
            RevWalk(git.repository).use { revWalk ->
                revWalk.sort(RevSort.TOPO, true)
                revWalk.sort(RevSort.COMMIT_TIME_DESC, true)

                if (currentBranchOnly && currentBranchHash != null) {
                    markCommitAsStart(revWalk, currentBranchHash)
                } else {
                    markAllRefsAsStart(revWalk, git.repository)
                }

                var reportedCommits = 0
                var walkedCommits = 0
                var revCommit = revWalk.next()

                while (revCommit != null && reportedCommits < limit) {
                    // This allows collectLatest/LaunchedEffect cancellation to stop a long walk.
                    if (walkedCommits++ % COMMITS_BEFORE_CANCELLATION_CHECK == 0) {
                        currentCoroutineContext().ensureActive()
                    }

                    if (matches(revCommit, trimmedQuery)) {
                        onCommit(commitMapper.toDomain(revCommit))
                        reportedCommits++
                    }

                    revCommit = revWalk.next()
                }
            }
        }
    }

    /**
     * Starts the walk from every ref in the repository (branches, remote branches, tags...) plus HEAD.
     * A ref that cannot be resolved or does not point to a commit (for example, a tag pointing to a
     * blob) is skipped instead of aborting the whole search.
     */
    private fun markAllRefsAsStart(revWalk: RevWalk, repository: Repository) {
        val refs = try {
            repository.refDatabase.getRefsByPrefix(Constants.R_REFS)
        } catch (e: Exception) {
            printError(TAG, "Could not list repository refs: ${e.message}", e)
            emptyList()
        }

        for (ref in refs) {
            markRefAsStart(revWalk, repository, ref)
        }

        // getRefsByPrefix(R_REFS) does not include HEAD, so the checked out commit is added explicitly.
        try {
            val headId = repository.resolve(Constants.HEAD)

            if (headId != null) {
                revWalk.markStart(revWalk.parseCommit(headId))
            }
        } catch (e: Exception) {
            printError(TAG, "Could not use HEAD as a search starting point: ${e.message}", e)
        }
    }

    private fun markRefAsStart(revWalk: RevWalk, repository: Repository, ref: Ref) {
        try {
            // Annotated tags point to a tag object, so the ref has to be peeled to get the commit.
            val peeledRef = repository.refDatabase.peel(ref)
            val objectId = peeledRef.peeledObjectId ?: peeledRef.objectId

            if (objectId != null) {
                revWalk.markStart(revWalk.parseCommit(objectId))
            }
        } catch (e: Exception) {
            printError(TAG, "Skipping ref ${ref.name} while searching commits: ${e.message}", e)
        }
    }

    private fun markCommitAsStart(revWalk: RevWalk, hash: String) {
        try {
            revWalk.markStart(revWalk.parseCommit(ObjectId.fromString(hash)))
        } catch (e: Exception) {
            printError(TAG, "Could not use commit $hash as a search starting point: ${e.message}", e)
        }
    }

    private fun matches(commit: RevCommit, query: String): Boolean {
        if (commit.fullMessage.contains(query, ignoreCase = true)) {
            return true
        }

        val author = commit.authorIdent

        if (author?.name.orEmpty().contains(query, ignoreCase = true) ||
            author?.emailAddress.orEmpty().contains(query, ignoreCase = true)
        ) {
            return true
        }

        val committer = commit.committerIdent

        if (committer?.name.orEmpty().contains(query, ignoreCase = true) ||
            committer?.emailAddress.orEmpty().contains(query, ignoreCase = true)
        ) {
            return true
        }

        return commit.name.startsWith(query, ignoreCase = true)
    }
}
