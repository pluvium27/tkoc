<script lang="ts">
  import { copyText } from "../clipboard";

  interface Props {
    text: string;
    title?: string;
  }

  let { text, title = "复制命令" }: Props = $props();

  let copied = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function copy(): Promise<void> {
    if (!(await copyText(text))) return;
    copied = true;
    clearTimeout(timer);
    timer = setTimeout(() => (copied = false), 1500);
  }

  $effect(() => () => clearTimeout(timer));
</script>

<!-- Design reference: NexT's code-block copy button (hover/focus reveal,
     clipboard icon, check mark after copying). NexT v7 is AGPL-3.0, so no
     code is copied; this is an independent implementation of that interaction. -->
<button
  type="button"
  class={["code-copy", copied && "copied"]}
  title={copied ? "已复制" : title}
  aria-label={copied ? "已复制" : title}
  onclick={copy}
>
  {#if copied}
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d="M3 8.5 6.2 11.7 13 4.8" />
    </svg>
  {:else}
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d="M5.5 3.5H4A1.5 1.5 0 0 0 2.5 5v8A1.5 1.5 0 0 0 4 14.5h8a1.5 1.5 0 0 0 1.5-1.5V5A1.5 1.5 0 0 0 12 3.5h-1.5" />
      <rect x="5.5" y="1.5" width="5" height="3" rx="1" />
    </svg>
  {/if}
</button>
