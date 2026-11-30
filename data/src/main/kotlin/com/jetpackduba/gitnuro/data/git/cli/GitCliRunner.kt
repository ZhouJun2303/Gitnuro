package com.jetpackduba.gitnuro.data.git.cli

import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.errors.GitError
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import java.io.File
import java.io.InputStream
import java.util.concurrent.TimeUnit
import javax.inject.Inject

/**
 * Result of running an external command. Unlike [com.jetpackduba.gitnuro.domain.ShellManager],
 * the exit code is preserved so callers can tell a successful command from a failed one.
 */
data class CliResult(
    val stdout: String,
    val stderr: String,
    val exitCode: Int,
) {
    val isSuccess: Boolean
        get() = exitCode == 0

    fun failureMessage(commandDescription: String): String {
        val details = stderr.trim().ifBlank { stdout.trim() }

        return buildString {
            append(commandDescription)
            append(" failed with exit code ")
            append(exitCode)

            if (details.isNotEmpty()) {
                append(": ")
                append(details)
            }
        }
    }
}

/**
 * Maps a [CliResult] to [Either.Ok] when the command succeeded or to a [GenericError] containing the
 * command output otherwise. The command description is used to build a readable error message.
 */
fun Either<CliResult, GitError>.toCommandResult(commandDescription: String): Either<Unit, GitError> =
    when (this) {
        is Either.Err -> Either.Err(error)
        is Either.Ok -> if (value.isSuccess) {
            Either.Ok(Unit)
        } else {
            Either.Err(GenericError(value.failureMessage(commandDescription)))
        }
    }

/**
 * Runs `git` (and `git lfs`) commands as external processes.
 *
 * JGit does not implement worktrees or the LFS lifecycle commands, so those features are delegated
 * to the Git CLI. Commands are passed as an argument list (never as a single shell string), so paths
 * containing spaces or quotes are not interpreted by a shell.
 */
class GitCliRunner @Inject constructor() {
    /**
     * Runs [command] in [workingDir] and waits for it to finish.
     *
     * Both output streams are read concurrently while the process runs, otherwise a child writing
     * more than the OS pipe buffer would block forever waiting for its stdout/stderr to be drained.
     * When [timeoutMs] elapses, or the calling coroutine is cancelled, the process tree is destroyed
     * and the streams are closed.
     */
    suspend fun run(
        command: List<String>,
        workingDir: File,
        timeoutMs: Long = DEFAULT_TIMEOUT_MS,
    ): Either<CliResult, GitError> = withContext(Dispatchers.IO) {
        require(command.isNotEmpty()) { "The command cannot be empty" }

        val commandDescription = command.joinToString(" ")

        val process = try {
            ProcessBuilder(command)
                .directory(workingDir)
                // There is no terminal attached to this process, so an interactive credential
                // prompt would hang forever. Fail fast instead.
                .apply { environment()["GIT_TERMINAL_PROMPT"] = "0" }
                .start()
        } catch (e: Exception) {
            return@withContext Either.Err(
                GenericError(
                    "Could not start '$commandDescription'. " +
                            "Make sure Git is installed and available in PATH. " +
                            (e.message ?: ""),
                    e,
                )
            )
        }

        try {
            coroutineScope<Either<CliResult, GitError>> {
                val stdoutDeferred = async { process.inputStream.readFully() }
                val stderrDeferred = async { process.errorStream.readFully() }

                val finished = withTimeoutOrNull(timeoutMs) {
                    while (process.isAlive) {
                        // Poll instead of blocking in waitFor(): a blocking wait cannot observe
                        // coroutine cancellation, so a cancelled task could not kill the process.
                        delay(PROCESS_POLL_INTERVAL_MS)
                    }

                    true
                } ?: false

                if (!finished) {
                    destroyProcess(process)
                    stdoutDeferred.cancel()
                    stderrDeferred.cancel()

                    Either.Err(
                        GenericError("'$commandDescription' timed out after $timeoutMs ms")
                    )
                } else {
                    Either.Ok(
                        CliResult(
                            stdout = stdoutDeferred.await(),
                            stderr = stderrDeferred.await(),
                            exitCode = process.exitValue(),
                        )
                    )
                }
            }
        } catch (e: CancellationException) {
            destroyProcess(process)
            throw e
        } catch (e: Exception) {
            destroyProcess(process)
            Either.Err(GenericError("Could not run '$commandDescription': ${e.message}", e))
        }
    }

    private fun destroyProcess(process: Process) {
        // `git lfs` may spawn child processes; terminate them as well before killing the parent.
        runCatching {
            process.toHandle().descendants().toList().forEach { descendant ->
                runCatching { descendant.destroy() }
            }
        }

        runCatching { process.destroy() }

        try {
            if (!process.waitFor(DESTROY_GRACE_PERIOD_SECONDS, TimeUnit.SECONDS)) {
                runCatching { process.destroyForcibly() }
            }
        } catch (_: InterruptedException) {
            runCatching { process.destroyForcibly() }
            Thread.currentThread().interrupt()
        }

        // Unblock the stream readers as soon as possible
        runCatching { process.inputStream.close() }
        runCatching { process.errorStream.close() }
    }

    private fun InputStream.readFully(): String =
        try {
            bufferedReader(Charsets.UTF_8).use { it.readText() }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            // The stream can be closed while the process is being destroyed (timeout or
            // cancellation). The caller discards the output in those cases.
            ""
        }

    companion object {
        const val DEFAULT_TIMEOUT_MS = 30_000L

        private const val PROCESS_POLL_INTERVAL_MS = 50L
        private const val DESTROY_GRACE_PERIOD_SECONDS = 2L
    }
}
