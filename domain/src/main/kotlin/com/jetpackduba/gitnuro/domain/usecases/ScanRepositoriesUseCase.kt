package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.errors.AppError
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.interfaces.IRepositoryScanner
import com.jetpackduba.gitnuro.domain.models.RepositoryIndexEntry
import java.io.File
import javax.inject.Inject
import kotlin.coroutines.cancellation.CancellationException

/**
 * Scans [root] for Git repositories up to [maxDepth] levels deep. Returns at most [maxResults]
 * entries, sorted by name. Cancellation exceptions are always rethrown so callers can cancel the
 * scan; other failures are reported as [Either.Err].
 */
class ScanRepositoriesUseCase @Inject constructor(
    private val repositoryScanner: IRepositoryScanner,
) {
    suspend operator fun invoke(
        root: File,
        maxDepth: Int = IRepositoryScanner.DEFAULT_MAX_DEPTH,
        maxResults: Int = IRepositoryScanner.DEFAULT_MAX_RESULTS,
    ): Either<List<RepositoryIndexEntry>, AppError> {
        return try {
            if (!root.isDirectory) {
                Either.Err(GenericError("The selected path is not a directory: ${root.path}"))
            } else {
                val repositories = repositoryScanner
                    .scan(root, maxDepth, maxResults)
                    .sortedWith(compareBy(String.CASE_INSENSITIVE_ORDER) { it.name })

                Either.Ok(repositories)
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Either.Err(GenericError(e.message ?: "Could not scan ${root.path}", e))
        }
    }
}
