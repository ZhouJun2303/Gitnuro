package com.jetpackduba.gitnuro.data.mappers

import com.jetpackduba.gitnuro.domain.models.Commit
import org.eclipse.jgit.revwalk.RevCommit
import javax.inject.Inject

class JGitCommitMapper @Inject constructor(
    private val identityMapper: JGitIdentityMapper,
): DataMapper<Commit, RevCommit> {
    override fun toData(value: Commit): Nothing {
        TODO("Not yet implemented")
    }

    override fun toDomain(value: RevCommit): Commit {
        with (value) {
            // Read the message once: it can be large and RevCommit decodes it on every call.
            val rawMessage = fullMessage

            return Commit(
                hash = name,
                // Only the subject is kept in memory. GetCommitFullMessageUseCase loads the rest on demand.
                message = rawMessage.lineSequence().firstOrNull().orEmpty(),
                committer = identityMapper.toDomain(committerIdent),
                author = identityMapper.toDomain(authorIdent),
                date = committerIdent.whenAsInstant.epochSecond,
                parentsHashes = parents.map { it.name() },
                isMessageComplete = !rawMessage.contains('\n'),
            )
        }
    }

}