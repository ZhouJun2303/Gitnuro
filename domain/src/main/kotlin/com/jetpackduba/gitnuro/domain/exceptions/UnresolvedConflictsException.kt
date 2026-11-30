package com.jetpackduba.gitnuro.domain.exceptions

/**
 * The index still contains unmerged paths, so a rebase cannot continue until the user resolves
 * (and stages) the conflicts.
 *
 * It is mapped to [com.jetpackduba.gitnuro.domain.errors.UnresolvedConflictsError] in the data
 * layer so the UI can list the conflicting files.
 */
class UnresolvedConflictsException(
    val paths: List<String> = emptyList(),
) : GitnuroException(
    if (paths.isEmpty()) {
        "The repository still contains unresolved conflicts"
    } else {
        "The repository still contains unresolved conflicts in: ${paths.joinToString()}"
    }
)
