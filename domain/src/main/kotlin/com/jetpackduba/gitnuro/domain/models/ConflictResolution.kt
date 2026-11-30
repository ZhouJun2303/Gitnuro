package com.jetpackduba.gitnuro.domain.models

/**
 * How a conflicting file should be resolved by picking one side of the conflict.
 */
enum class ConflictResolution {
    /** Keep the version from the current branch (index stage 2). */
    OURS,

    /** Keep the version from the incoming branch (index stage 3). */
    THEIRS,

    /** Remove the file from the index and the working tree. */
    DELETE,
}
