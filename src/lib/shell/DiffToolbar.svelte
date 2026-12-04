<script lang="ts">
  import { getShell } from "./context";
  import "./DiffToolbar.css";

  const shell = getShell();
</script>

<div class="diff-toolbar" data-diff-toolbar role="toolbar" aria-label={shell.tr("chrome.diffToolbar")}>
  <div class="diff-toolbar-group diff-toolbar-view" role="group" aria-label={shell.tr("chrome.diffView")}>
    <button class:active={shell.settings.diffStyle === "split"} type="button" title={shell.tr("dialog.diffSplit")} aria-label={shell.tr("dialog.diffSplit")} onclick={() => shell.setDiffStyle("split")}>↔</button>
    <button class:active={shell.settings.diffStyle !== "split"} type="button" title={shell.tr("dialog.diffUnified")} aria-label={shell.tr("dialog.diffUnified")} onclick={() => shell.setDiffStyle("unified")}>≡</button>
  </div>
  <div class="diff-toolbar-group diff-toolbar-context" role="group" aria-label={shell.tr("dialog.diffContext")}>
    {#if !shell.settings.showEntireFile}
      <span class="diff-toolbar-label">{shell.tr("dialog.diffContext")}</span>
      <button type="button" aria-label={shell.tr("chrome.diffContextDecrease")} title={shell.tr("chrome.diffContextDecrease")} onclick={() => shell.setDiffContext(shell.settings.diffContext - 1)}>−</button>
      <span class="diff-toolbar-value">{shell.settings.diffContext}</span>
      <button type="button" aria-label={shell.tr("chrome.diffContextIncrease")} title={shell.tr("chrome.diffContextIncrease")} onclick={() => shell.setDiffContext(shell.settings.diffContext + 1)}>+</button>
    {/if}
    <button class:active={shell.settings.showEntireFile} type="button" title={shell.tr("chrome.diffShowWhole")} aria-pressed={shell.settings.showEntireFile} onclick={() => shell.toggleShowEntireFile()}>{shell.tr("chrome.diffShowWhole")}</button>
  </div>
  <button class:active={shell.settings.diffWordWrap} type="button" title={shell.tr("dialog.wordWrap")} aria-pressed={shell.settings.diffWordWrap} onclick={() => shell.toggleDiffWordWrap()}>{shell.tr("dialog.wordWrap")}</button>
  <button class:active={shell.settings.ignoreSpace} type="button" title={shell.tr("dialog.ignoreSpace")} aria-pressed={shell.settings.ignoreSpace} onclick={() => shell.toggleIgnoreSpace()}>{shell.tr("dialog.ignoreSpace")}</button>
</div>
