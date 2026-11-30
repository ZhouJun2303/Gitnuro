package com.jetpackduba.gitnuro.data.git.repository

import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.domain.interfaces.IRetainRepositoryGitAction
import javax.inject.Inject

class RetainRepositoryGitAction @Inject constructor(
    private val jGit: JGit,
) : IRetainRepositoryGitAction {
    override fun invoke(repositoryPath: String) {
        jGit.retain(repositoryPath)
    }
}
