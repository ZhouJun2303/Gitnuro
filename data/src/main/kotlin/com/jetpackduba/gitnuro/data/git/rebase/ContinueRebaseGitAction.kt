package com.jetpackduba.gitnuro.data.git.rebase

import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.domain.exceptions.UnresolvedConflictsException
import com.jetpackduba.gitnuro.domain.interfaces.IContinueRebaseGitAction
import org.eclipse.jgit.api.RebaseCommand
import org.eclipse.jgit.api.RebaseResult
import javax.inject.Inject

class ContinueRebaseGitAction @Inject constructor(
    private val jgit: JGit,
) : IContinueRebaseGitAction {
    override suspend operator fun invoke(repositoryPath: String) = jgit.provide(repositoryPath) { git ->
        val rebaseResult = git.rebase()
            .setOperation(RebaseCommand.Operation.CONTINUE)
            .call()

        when (rebaseResult.status) {
            RebaseResult.Status.FAILED -> throw IllegalStateException(
                rebaseResult.failingPaths
                    ?.keys
                    ?.takeIf { it.isNotEmpty() }
                    ?.let { paths -> "Rebase continue failed for: ${paths.joinToString()}" }
                    ?: "Rebase continue failed"
            )

            // The index still contains unmerged paths: the user must resolve them and continue
            // again. Map to UnresolvedConflictsError so the conflicting files can be shown.
            RebaseResult.Status.UNCOMMITTED_CHANGES -> throw UnresolvedConflictsException(
                rebaseResult.uncommittedChanges.orEmpty()
            )

            // STOPPED/CONFLICTS are normal pauses of a rebase (conflict or edit); the UI refreshes
            // and lets the user resolve them. The remaining statuses finish or skip normally.
            RebaseResult.Status.STOPPED,
            RebaseResult.Status.CONFLICTS,
            RebaseResult.Status.OK,
            RebaseResult.Status.FAST_FORWARD,
            RebaseResult.Status.UP_TO_DATE,
            RebaseResult.Status.NOTHING_TO_COMMIT,
            RebaseResult.Status.EDIT -> Unit

            else -> Unit
        }

        Unit
    }
}
