package com.jetpackduba.gitnuro.data.git

import com.jetpackduba.gitnuro.domain.errors.AuthenticationFailedError
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.errors.LocalChangesOverwrittenError
import com.jetpackduba.gitnuro.domain.errors.RepositoryLockedError
import com.jetpackduba.gitnuro.domain.errors.UnresolvedConflictsError
import org.eclipse.jgit.api.errors.CheckoutConflictException
import org.eclipse.jgit.api.errors.JGitInternalException
import org.eclipse.jgit.api.errors.TransportException
import org.eclipse.jgit.api.errors.UnmergedPathsException
import org.eclipse.jgit.dircache.DirCacheEntry
import org.eclipse.jgit.errors.LockFailedException
import org.eclipse.jgit.errors.UnmergedPathException
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.io.File
import java.nio.file.FileAlreadyExistsException

class GitErrorMapperTest {
    @Test
    fun `index lock message maps to RepositoryLockedError`() {
        val ex = JGitInternalException(
            "Unable to create '/repo/.git/index.lock': File exists."
        )

        assertTrue(GitErrorMapper.map(ex) is RepositoryLockedError)
    }

    @Test
    fun `file already exists cause in JGitInternalException maps to RepositoryLockedError`() {
        val ex = JGitInternalException(
            "Could not lock the repository",
            FileAlreadyExistsException("/repo/.git/index.lock")
        )

        assertTrue(GitErrorMapper.map(ex) is RepositoryLockedError)
    }

    @Test
    fun `LockFailedException maps to RepositoryLockedError`() {
        val ex = LockFailedException(File("/repo/.git/index.lock"))

        assertTrue(GitErrorMapper.map(ex) is RepositoryLockedError)
    }

    @Test
    fun `checkout conflict maps to LocalChangesOverwrittenError with paths`() {
        val ex = CheckoutConflictException(
            listOf("a.txt", "dir/b.txt"),
            org.eclipse.jgit.errors.CheckoutConflictException(arrayOf("a.txt", "dir/b.txt")),
        )

        assertEquals(
            LocalChangesOverwrittenError(listOf("a.txt", "dir/b.txt")),
            GitErrorMapper.map(ex),
        )
    }

    @Test
    fun `unmerged paths maps to UnresolvedConflictsError with the conflicting path`() {
        val cause = UnmergedPathException(DirCacheEntry("conflicted.txt"))
        val ex = UnmergedPathsException(cause)

        assertEquals(
            UnresolvedConflictsError(listOf("conflicted.txt")),
            GitErrorMapper.map(ex),
        )
    }

    @Test
    fun `authentication transport error maps to AuthenticationFailedError`() {
        val ex = TransportException("not authorized")

        assertEquals(AuthenticationFailedError("not authorized"), GitErrorMapper.map(ex))
    }

    @Test
    fun `wrapped authentication transport error maps to AuthenticationFailedError`() {
        val ex = JGitInternalException(
            "Transport error",
            TransportException("Authentication is required but no CredentialsProvider has been registered"),
        )

        assertTrue(GitErrorMapper.map(ex) is AuthenticationFailedError)
    }

    @Test
    fun `non authentication transport error maps to GenericError`() {
        val ex = TransportException("Connection refused")

        assertTrue(GitErrorMapper.map(ex) is GenericError)
    }

    @Test
    fun `unrelated exception maps to GenericError with the original exception`() {
        val ex = IllegalStateException("Something broke")

        val error = GitErrorMapper.map(ex)

        assertEquals(GenericError("Something broke", ex), error)
    }
}
