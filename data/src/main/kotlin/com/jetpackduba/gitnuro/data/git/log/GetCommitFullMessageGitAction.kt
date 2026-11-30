package com.jetpackduba.gitnuro.data.git.log

import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.domain.interfaces.IGetCommitFullMessageGitAction
import org.eclipse.jgit.lib.ObjectId
import javax.inject.Inject

/**
 * Loads the full message of a single commit. The log only keeps each commit subject in memory, so
 * the body is read here only when a view needs it (commit details, amend, interactive rebase).
 */
class GetCommitFullMessageGitAction @Inject constructor(
    private val jgit: JGit,
) : IGetCommitFullMessageGitAction {
    override suspend operator fun invoke(repositoryPath: String, commitHash: String) =
        jgit.provide(repositoryPath) { git ->
            git.repository
                .parseCommit(ObjectId.fromString(commitHash))
                ?.fullMessage
                ?: throw NoSuchElementException("Commit $commitHash not found in $repositoryPath")
        }
}
