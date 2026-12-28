<script lang="ts">
  import { copyText } from "../clipboard";

  interface Props {
    prompt: string;
  }

  let { prompt }: Props = $props();

  let copied = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function copy(): Promise<void> {
    if (!(await copyText(prompt))) return;
    copied = true;
    clearTimeout(timer);
    timer = setTimeout(() => (copied = false), 1500);
  }

  /** Copy stays inline in the summary row; the click must not toggle the prompt. */
  function copyInline(event: MouseEvent): void {
    event.preventDefault();
    event.stopPropagation();
    void copy();
  }

  $effect(() => () => clearTimeout(timer));
</script>

<!-- Prompt for handing the task to an AI agent. The text block stays
     collapsed by default; copying works without opening it. -->
<div class="agent-wrap">
  <details class="agent-details">
    <summary>
      <span class="agent-title">在 AI Agent 中使用</span>
      <button
        type="button"
        class="link-btn agent-copy"
        title="复制 prompt"
        aria-label="复制 AI Agent prompt"
        onclick={copyInline}>{copied ? "已复制" : "复制 prompt"}</button
      >
    </summary>
    <pre class="agent-prompt"><code>{prompt}</code></pre>
  </details>
</div>
