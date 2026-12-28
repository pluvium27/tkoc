<script lang="ts">
  import { copyText } from "../clipboard";

  interface Props {
    text: string;
    label?: string;
    disabled?: boolean;
    title?: string;
    class?: string;
  }

  let { text, label = "Copy", disabled = false, title = "", class: className = "" }: Props = $props();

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

  <button
    type="button"
    class={["btn", "copy", className, copied && "copied"]}
    {disabled}
    {title}
    onclick={copy}
  >
    {copied ? "已复制" : label}
  </button>
