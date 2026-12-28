<script lang="ts">
  import { theme, type ThemePreference } from "../../state/theme.svelte";

  const labels: Record<ThemePreference, string> = {
    auto: "自动",
    dark: "暗色",
    light: "亮色"
  };

  const label = $derived(labels[theme.preference]);
</script>

<button
  type="button"
  class="theme-toggle"
  data-mode={theme.preference}
  title={`主题：${label}（点击切换）`}
  aria-label={`切换主题，当前${label}`}
  onclick={() => theme.cycle()}
>
  {#if theme.preference === "auto"}
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <circle cx="12" cy="12" r="8.25" />
      <path d="M12 3.75a8.25 8.25 0 0 1 0 16.5z" fill="currentColor" stroke="none" />
    </svg>
  {:else if theme.preference === "dark"}
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d="M20.5 14.5A8.5 8.5 0 0 1 9.5 3.5 8.5 8.5 0 1 0 20.5 14.5Z" />
    </svg>
  {:else}
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2.5v2.2M12 19.3v2.2M4.9 4.9l1.6 1.6M17.5 17.5l1.6 1.6M2.5 12h2.2M19.3 12h2.2M4.9 19.1l1.6-1.6M17.5 6.5l1.6-1.6" />
    </svg>
  {/if}
</button>
