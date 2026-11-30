package com.jetpackduba.gitnuro.data.git.repository

import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.domain.interfaces.ICloseRepositoryGitAction
import javax.inject.Inject

class CloseRepositoryGitAction @Inject constructor(
    private val jGit: JGit,
) : ICloseRepositoryGitAction {
    override fun invoke(repositoryPath: String) {
        jGit.release(repositoryPath)
    }
}
