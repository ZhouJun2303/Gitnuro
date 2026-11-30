package com.jetpackduba.gitnuro.ui.dialogs

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.hoverable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.jetpackduba.gitnuro.app.generated.resources.Res
import com.jetpackduba.gitnuro.app.generated.resources.close
import com.jetpackduba.gitnuro.app.generated.resources.folder_open
import com.jetpackduba.gitnuro.domain.models.RepositoryIndexEntry
import com.jetpackduba.gitnuro.extensions.backgroundIf
import com.jetpackduba.gitnuro.extensions.handMouseClickable
import com.jetpackduba.gitnuro.extensions.handOnHover
import com.jetpackduba.gitnuro.theme.backgroundSelected
import com.jetpackduba.gitnuro.theme.onBackgroundSecondary
import com.jetpackduba.gitnuro.ui.components.AdjustableOutlinedTextField
import com.jetpackduba.gitnuro.ui.dialogs.base.MaterialDialog
import org.jetbrains.compose.resources.painterResource

/**
 * State of the repository index dialog shown on the welcome page.
 */
sealed interface RepositoryIndexState {
    data object Idle : RepositoryIndexState
    data class Scanning(val rootPath: String) : RepositoryIndexState
    data class Found(val rootPath: String, val repositories: List<RepositoryIndexEntry>) : RepositoryIndexState
    data class Failed(val rootPath: String, val message: String) : RepositoryIndexState
}

/**
 * Lists the Git repositories found under a folder. Rows open the repository in a new tab.
 * Scanning shows a spinner, an empty result shows a hint and failures show a short message.
 */
@Composable
fun RepositoryIndexDialog(
    state: RepositoryIndexState,
    onOpenRepository: (RepositoryIndexEntry) -> Unit,
    onDismiss: () -> Unit,
) {
    if (state is RepositoryIndexState.Idle) return

    val scrimInteractionSource = remember { MutableInteractionSource() }
    val rootPath = when (state) {
        is RepositoryIndexState.Scanning -> state.rootPath
        is RepositoryIndexState.Found -> state.rootPath
        is RepositoryIndexState.Failed -> state.rootPath
        RepositoryIndexState.Idle -> ""
    }

    // Blocks interactions with the welcome page while the dialog is open.
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color.Black.copy(alpha = 0.4f))
            .clickable(
                interactionSource = scrimInteractionSource,
                indication = null,
                onClick = {},
            ),
        contentAlignment = Alignment.Center,
    ) {
        MaterialDialog(onCloseRequested = onDismiss) {
            Column(
                modifier = Modifier
                    .width(720.dp)
                    .height(520.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(
                        painterResource(Res.drawable.folder_open),
                        contentDescription = null,
                        tint = MaterialTheme.colors.primaryVariant,
                        modifier = Modifier
                            .padding(end = 12.dp)
                            .size(28.dp),
                    )

                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            "Repository index",
                            style = MaterialTheme.typography.h2,
                        )

                        Text(
                            rootPath,
                            style = MaterialTheme.typography.body2,
                            color = MaterialTheme.colors.onBackgroundSecondary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }

                    IconButton(
                        onClick = onDismiss,
                        modifier = Modifier
                            .size(24.dp)
                            .handOnHover(),
                    ) {
                        Icon(
                            painterResource(Res.drawable.close),
                            contentDescription = "Close",
                            tint = MaterialTheme.colors.onBackgroundSecondary,
                        )
                    }
                }

                Spacer(modifier = Modifier.height(16.dp))

                when (state) {
                    RepositoryIndexState.Idle -> Unit

                    is RepositoryIndexState.Scanning -> Box(
                        modifier = Modifier.fillMaxSize(),
                        contentAlignment = Alignment.Center,
                    ) {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            CircularProgressIndicator(color = MaterialTheme.colors.primaryVariant)

                            Text(
                                "Scanning for Git repositories…",
                                style = MaterialTheme.typography.body1,
                                color = MaterialTheme.colors.onBackgroundSecondary,
                            )
                        }
                    }

                    is RepositoryIndexState.Failed -> Box(
                        modifier = Modifier.fillMaxSize(),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            "Could not scan this folder: ${state.message}",
                            style = MaterialTheme.typography.body1,
                            color = MaterialTheme.colors.error,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.padding(24.dp),
                        )
                    }

                    is RepositoryIndexState.Found -> RepositoryIndexResults(
                        state = state,
                        onOpenRepository = onOpenRepository,
                    )
                }
            }
        }
    }
}

@Composable
private fun RepositoryIndexResults(
    state: RepositoryIndexState.Found,
    onOpenRepository: (RepositoryIndexEntry) -> Unit,
) {
    var filter by remember(state) { mutableStateOf("") }

    val filteredRepositories = remember(filter, state.repositories) {
        if (filter.isBlank()) {
            state.repositories
        } else {
            state.repositories.filter {
                it.name.contains(filter, ignoreCase = true) || it.path.contains(filter, ignoreCase = true)
            }
        }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        AdjustableOutlinedTextField(
            value = filter,
            onValueChange = { filter = it },
            singleLine = true,
            hint = "Filter by name or path",
            modifier = Modifier.fillMaxWidth(),
        )

        Spacer(modifier = Modifier.height(8.dp))

        when {
            state.repositories.isEmpty() -> Box(
                modifier = Modifier.fillMaxSize(),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    "No Git repositories found under ${state.rootPath}",
                    style = MaterialTheme.typography.body1,
                    color = MaterialTheme.colors.onBackgroundSecondary,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.padding(24.dp),
                )
            }

            filteredRepositories.isEmpty() -> Box(
                modifier = Modifier.fillMaxSize(),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    "No repositories match \"$filter\"",
                    style = MaterialTheme.typography.body1,
                    color = MaterialTheme.colors.onBackgroundSecondary,
                )
            }

            else -> {
                Text(
                    "${filteredRepositories.size} of ${state.repositories.size} repositories",
                    style = MaterialTheme.typography.body2,
                    color = MaterialTheme.colors.onBackgroundSecondary,
                    modifier = Modifier.padding(bottom = 8.dp),
                )

                LazyColumn(modifier = Modifier.fillMaxSize()) {
                    items(filteredRepositories, key = { it.path }) { entry ->
                        RepositoryIndexRow(
                            entry = entry,
                            onOpen = { onOpenRepository(entry) },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun RepositoryIndexRow(
    entry: RepositoryIndexEntry,
    onOpen: () -> Unit,
) {
    val hoverInteraction = remember { MutableInteractionSource() }
    val isHovered by hoverInteraction.collectIsHoveredAsState()

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(4.dp))
            .hoverable(hoverInteraction)
            .backgroundIf(isHovered, MaterialTheme.colors.backgroundSelected)
            .handMouseClickable { onOpen() }
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            painterResource(Res.drawable.folder_open),
            contentDescription = null,
            tint = MaterialTheme.colors.primaryVariant,
            modifier = Modifier
                .padding(end = 12.dp)
                .size(20.dp),
        )

        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = entry.name,
                style = MaterialTheme.typography.body2,
                fontWeight = FontWeight.Medium,
                color = MaterialTheme.colors.primaryVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )

            Text(
                text = entry.path,
                style = MaterialTheme.typography.body2,
                color = MaterialTheme.colors.onBackgroundSecondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
