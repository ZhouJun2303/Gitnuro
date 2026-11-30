package com.jetpackduba.gitnuro.domain.models.ui

/**
 * Window placement as persisted in the settings.
 *
 * The [value] must stay stable because it is written to disk and it is also the value used by the legacy
 * `java.util.prefs` key, which stored it as an Int.
 */
enum class AppWindowPlacement(val value: Int) {
    FLOATING(0),
    MAXIMIZED(1),
    FULLSCREEN(2);

    companion object {
        fun fromValue(value: Int): AppWindowPlacement = entries.firstOrNull { it.value == value } ?: MAXIMIZED
    }
}
