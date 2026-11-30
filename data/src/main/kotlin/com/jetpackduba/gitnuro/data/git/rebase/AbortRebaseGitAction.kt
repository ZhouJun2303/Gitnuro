package com.jetpackduba.gitnuro.data.git.rebase

import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.domain.interfaces.IAbortRebaseGitAction
import org.eclipse.jgit.api.RebaseCommand
import org.eclipse.jgit.api.RebaseResult
import javax.inject.Inject

class AbortRebaseGitAction @Inject constructor(
    private val jgit: JGit,
) : IAbortRebaseGitAction {
    override suspend operator fun invoke(repositoryPath: String) = jgit.provide(repositoryPath) { git ->
        val rebaseResult = git.rebase()
            .setOperation(RebaseCommand.Operation.ABORT)
            .call()

        // JGit returns ABORTED once the original HEAD is restored. Anything else (FAILED, ...)
        // means the repository is in an unexpected state and must be reported to the user.
        when (rebaseResult.status) {
            RebaseResult.Status.ABORTED,
            RebaseResult.Status.OK -> Unit

            else -> throw IllegalStateException(
                "Abort rebase failed with status ${rebaseResult.status}"
            )
        }

        Unit
    }
}
