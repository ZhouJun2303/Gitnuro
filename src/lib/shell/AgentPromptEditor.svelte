<script lang="ts">
  import { getShell } from "./context";

  let { id, label, pages, disabled, onedit }: {
    id: string;
    label: string;
    pages: string[];
    disabled: boolean;
    onedit: (page: number, text: string) => void;
  } = $props();

  const shell = getShell();
  let page = $state(0);
</script>

<div class="agent-prompt-editor">
  <label for={id}>{label}</label>
  {#if pages.length > 1}
    <div class="agent-prompt-pages">
      <select aria-label={shell.tr("dialog.agentPromptPageLabel")} data-agent-prompt-page bind:value={page}>
        {#each pages as _, index}
          <option value={index}>{shell.tr("dialog.agentPromptPage", { page: String(index + 1), total: String(pages.length) })}</option>
        {/each}
      </select>
      <button class="text-button" type="button" data-agent-prompt-copy onclick={() => shell.copyText(pages.join(""))}>
        {shell.tr("dialog.agentCopyPrompt")}
      </button>
    </div>
  {/if}
  {#key page}
    <textarea {id} data-agent-prompt rows="8" spellcheck="false" value={pages[page]} {disabled} oninput={(event) => onedit(page, event.currentTarget.value)}></textarea>
  {/key}
</div>
