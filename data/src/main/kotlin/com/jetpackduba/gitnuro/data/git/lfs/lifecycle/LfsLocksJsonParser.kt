package com.jetpackduba.gitnuro.data.git.lfs.lifecycle

import com.jetpackduba.gitnuro.domain.models.LfsLockInfo
import kotlinx.serialization.Serializable
import kotlinx.serialization.decodeFromString
import kotlinx.serialization.json.Json

/**
 * Parses the JSON emitted by `git lfs locks --json`, which is an array of objects shaped like:
 *
 * ```json
 * [{"id":"123","path":"image.png","locked_at":"2024-01-01T00:00:00Z","owner":{"name":"user"}}]
 * ```
 *
 * Unknown fields are ignored because the format has changed across Git LFS versions. A
 * `SerializationException` is thrown when the output is not valid JSON; callers should report it as
 * a command error.
 */
object LfsLocksJsonParser {
    private val json = Json {
        ignoreUnknownKeys = true
        isLenient = true
    }

    fun parse(output: String): List<LfsLockInfo> {
        val trimmed = output.trim().removePrefix("\uFEFF")

        if (trimmed.isEmpty()) {
            return emptyList()
        }

        return json.decodeFromString<List<LfsLockJson>>(trimmed)
            .mapNotNull { lock ->
                val path = lock.path?.takeIf { it.isNotBlank() } ?: return@mapNotNull null

                LfsLockInfo(
                    id = lock.id.orEmpty(),
                    path = path,
                    ownerName = lock.owner?.name?.takeIf { it.isNotBlank() },
                )
            }
    }

    @Serializable
    private data class LfsLockJson(
        val id: String? = null,
        val path: String? = null,
        val owner: LfsLockOwnerJson? = null,
    )

    @Serializable
    private data class LfsLockOwnerJson(
        val name: String? = null,
    )
}
