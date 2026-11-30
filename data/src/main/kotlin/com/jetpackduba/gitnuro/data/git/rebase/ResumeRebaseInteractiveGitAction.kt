package com.jetpackduba.gitnuro.data.git.rebase

import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.domain.exceptions.UnresolvedConflictsException
import com.jetpackduba.gitnuro.domain.interfaces.IResumeRebaseInteractiveGitAction
import org.eclipse.jgit.api.RebaseCommand
import org.eclipse.jgit.api.RebaseResult
import javax.inject.Inject

class ResumeRebaseInteractiveGitAction @Inject constructor(
    private val jgit: JGit,
) : IResumeRebaseInteractiveGitAction {
    override suspend operator fun invoke(repositoryPath: String, interactiveHandler: RebaseCommand.InteractiveHandler) =
        jgit.provide(repositoryPath) { git ->
            val rebaseResult = git.rebase()
                .runInteractively(interactiveHandler)
                .setOperation(RebaseCommand.Operation.PROCESS_STEPS)
                .call()

            when (rebaseResult.status) {
                RebaseResult.Status.FAILED -> throw IllegalStateException(
                    rebaseResult.failingPaths
                        ?.keys
                        ?.takeIf { it.isNotEmpty() }
                        ?.let { paths -> "Rebase interactive failed for: ${paths.joinToString()}" }
                        ?: "Rebase interactive failed"
                )

                // The index still contains unmerged paths: the user must resolve them and
                // continue again. Map to UnresolvedConflictsError so the files can be shown.
                RebaseResult.Status.UNCOMMITTED_CHANGES -> throw UnresolvedConflictsException(
                    rebaseResult.uncommittedChanges.orEmpty()
                )

                // A stopped or conflicted rebase is a normal pause that the UI refreshes and the
                // user resumes; it must not be reported as a failure.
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
