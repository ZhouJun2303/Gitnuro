package com.jetpackduba.gitnuro.data.git

import com.jetpackduba.gitnuro.domain.errors.AuthenticationFailedError
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.errors.LocalChangesOverwrittenError
import com.jetpackduba.gitnuro.domain.errors.RepositoryLockedError
import com.jetpackduba.gitnuro.domain.errors.UnresolvedConflictsError
import com.jetpackduba.gitnuro.domain.exceptions.UnresolvedConflictsException
import org.eclipse.jgit.api.errors.CheckoutConflictException
import org.eclipse.jgit.api.errors.JGitInternalException
import org.eclipse.jgit.api.errors.TransportException
import org.eclipse.jgit.api.errors.UnmergedPathsException
import org.eclipse.jgit.errors.LockFailedException
import org.eclipse.jgit.errors.UnmergedPathException
import java.nio.file.FileAlreadyExistsException

/**
 * Maps exceptions thrown by JGit to errors that tell the user what to do next.
 *
 * JGit wraps lower level failures in different ways depending on the command, so the whole cause
 * chain is inspected instead of only the top level exception.
 */
object GitErrorMapper {
    private val LOCK_MESSAGE_MARKERS = listOf(
        "index.lock",
        "cannot lock",
        "could not lock",
        "unable to lock",
        "lock failed",
    )

    /** Matches messages such as "fatal: Unable to create '/repo/.git/index.lock': File exists.". */
    private val LOCK_CREATION_PATTERN = Regex("unable to create.*?\\.lock", RegexOption.IGNORE_CASE)

    private val AUTHENTICATION_MESSAGE_MARKERS = listOf(
        "not authorized",
        "authentication is required",
        "authentication failed",
        "auth fail",
        "unauthorized",
        "invalid credentials",
        "401",
        "permission denied (publickey)",
    )

    fun map(ex: Exception): GitError {
        val chain = ex.causeChain()

        val checkoutConflict = chain.filterIsInstance<CheckoutConflictException>().firstOrNull()
        if (checkoutConflict != null) {
            return LocalChangesOverwrittenError(checkoutConflict.conflictingPaths.orEmpty())
        }

        val unmergedPaths = chain.filterIsInstance<UnmergedPathsException>().firstOrNull()
        if (unmergedPaths != null) {
            return UnresolvedConflictsError(unmergedPaths.unmergedPaths())
        }

        val unresolvedConflicts = chain.filterIsInstance<UnresolvedConflictsException>().firstOrNull()
        if (unresolvedConflicts != null) {
            return UnresolvedConflictsError(unresolvedConflicts.paths)
        }

        if (chain.any { it is LockFailedException } || isLockFailure(chain)) {
            return RepositoryLockedError
        }

        val transportError = chain.firstOrNull {
            it is TransportException || it is org.eclipse.jgit.errors.TransportException
        }

        if (transportError != null) {
            return if (isAuthenticationFailure(chain)) {
                AuthenticationFailedError(ex.message.orEmpty().ifBlank { transportError.message.orEmpty() })
            } else {
                GenericError(ex.message.orEmpty(), ex)
            }
        }

        return GenericError(ex.message.orEmpty(), ex)
    }

    private fun Exception.causeChain(): List<Throwable> =
        generateSequence<Throwable>(this) { it.cause }.toList()

    private fun isLockFailure(chain: List<Throwable>): Boolean {
        val messages = chain.joinedMessages()

        if (LOCK_MESSAGE_MARKERS.any { messages.contains(it) }) {
            return true
        }

        if (LOCK_CREATION_PATTERN.containsMatchIn(messages)) {
            return true
        }

        // A JGit command that fails to create a lock file on Windows surfaces the NIO exception.
        return chain.any { it is JGitInternalException } && chain.any { it is FileAlreadyExistsException }
    }

    private fun isAuthenticationFailure(chain: List<Throwable>): Boolean {
        val messages = chain.joinedMessages()
        return AUTHENTICATION_MESSAGE_MARKERS.any { messages.contains(it) }
    }

    private fun List<Throwable>.joinedMessages(): String =
        mapNotNull { it.message }.joinToString(" ").lowercase()

    private fun UnmergedPathsException.unmergedPaths(): List<String> {
        return when (val cause = cause) {
            is UnmergedPathException -> listOfNotNull(cause.dirCacheEntry?.pathString)
            else -> emptyList()
        }
    }
}
