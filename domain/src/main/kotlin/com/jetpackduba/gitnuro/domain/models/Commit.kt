package com.jetpackduba.gitnuro.domain.models

data class Commit(
    val hash: String,
    /**
     * Message loaded so far: the full commit message when [isMessageComplete] is true, otherwise only
     * its subject. Use [com.jetpackduba.gitnuro.domain.usecases.GetCommitFullMessageUseCase] to load
     * the rest when it is needed.
     */
    val message: String,
    val committer: Identity,
    val author: Identity,
    val date: Long,
    val parentsHashes: List<String>,
    /** False when [message] only contains the subject of a commit with a longer body. */
    val isMessageComplete: Boolean = true,
) {
    val parentCount = parentsHashes.count()

    val shortHash: String
        get() = this.hash.orEmpty().take(7)

    val shortMessage: String
        get() = this.message
            .trimStart()
            .replace("\r\n", "\n")
            .takeWhile { it != '\n' }
}