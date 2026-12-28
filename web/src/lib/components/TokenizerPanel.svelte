<script lang="ts">
  import { onMount } from "svelte";
  import { run } from "../../state/run.svelte";
  import { fold } from "../motion";
  import { providerLogo } from "../providerLogos";
  import {
    tokenizers,
    type TokenizerEntry,
    type TokenizerGroup
  } from "../../state/tokenizers.svelte";

  /** Group id of the “本地” section (see state/tokenizers.svelte.ts). */
  const LOCAL_GROUP = "local";

  const running = $derived(run.status === "running");

  const MOBILE_QUERY = "(max-width: 767px)";
  let mobile = $state(
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia(MOBILE_QUERY).matches
      : false
  );
  /** The whole tokenizer card can be folded on mobile only. */
  let panelCollapsed = $state(false);

  /** Search filters model names without touching the persisted group state. */
  let query = $state("");
  /** Groups folded while a search is active; cleared whenever the query changes. */
  let searchCollapsed = $state<Record<string, boolean>>({});
  const searching = $derived(query.trim().length > 0);
  const visibleGroups = $derived.by(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return tokenizers.groups;
    return tokenizers.groups.flatMap((group) => {
      const entries = group.entries.filter((entry) =>
        entry.name.toLowerCase().includes(needle)
      );
      return entries.length > 0
        ? [{ ...group, entries, expanded: searchCollapsed[group.id] !== true }]
        : [];
    });
  });
  const allExpanded = $derived(
    visibleGroups.length > 0 && visibleGroups.every((group) => group.expanded)
  );

  onMount(() => {
    const query = window.matchMedia(MOBILE_QUERY);
    const sync = () => {
      mobile = query.matches;
    };
    sync();
    query.addEventListener("change", sync);
    return () => query.removeEventListener("change", sync);
  });

  /**
   * Groups the user folded or unfolded. Only those animate: the list's first
   * appearance (catalog loaded, groups restored) must not move on its own.
   */
  const folded = new Set<string>();

  function setSearch(value: string): void {
    query = value;
    searchCollapsed = {};
  }

  function toggleGroup(id: string): void {
    folded.add(id);
    if (searching) {
      searchCollapsed = {
        ...searchCollapsed,
        [id]: searchCollapsed[id] !== true
      };
      return;
    }
    tokenizers.toggleGroup(id);
  }

  function toggleAllGroups(): void {
    const expand = !allExpanded;
    if (searching) {
      const next = { ...searchCollapsed };
      for (const group of visibleGroups) {
        folded.add(group.id);
        next[group.id] = !expand;
      }
      searchCollapsed = next;
      if (expand && mobile) panelCollapsed = false;
      return;
    }
    for (const group of tokenizers.groups) folded.add(group.id);
    if (expand && mobile) panelCollapsed = false;
    tokenizers.setAllExpanded(expand);
  }

  function badge(group: TokenizerGroup): string {
    if (group.id === LOCAL_GROUP) return "本";
    return (group.name.trim().charAt(0) || "?").toUpperCase();
  }

  function checkedIn(group: TokenizerGroup): number {
    const source = tokenizers.groups.find((candidate) => candidate.id === group.id) ?? group;
    return source.entries.filter((entry) => entry.checked).length;
  }

  function formatSize(bytes: number): string {
    if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
    return `${bytes} B`;
  }

  function entryTitle(entry: TokenizerEntry): string {
    const parts = [entry.name];
    if (entry.size) {
      if (entry.source === "builtin" && entry.downloadSize) {
        parts.push(`下载 ${formatSize(entry.downloadSize)}（解压后 ${formatSize(entry.size)}）`);
      } else {
        parts.push(formatSize(entry.size));
      }
    }
    if (entry.status === "error" && entry.error) parts.push(`加载失败：${entry.error}`);
    else if (entry.status === "loading") parts.push("正在加载…");
    return parts.join(" · ");
  }

  const MIB = 1024 * 1024;

  function formatMiB(bytes: number): string {
    return `${Math.round(bytes / MIB)}MiB`;
  }

  function formatSpeed(bytesPerSecond: number): string {
    return `${Math.max(0, Math.round(bytesPerSecond / 1024))} kB/S`;
  }

  function formatProgress(entry: TokenizerEntry): string {
    const progress = entry.progress;
    if (!progress) return "";
    const total = progress.total ?? entry.downloadSize ?? entry.size;
    const speed = formatSpeed(progress.bytesPerSecond);
    const loadedMiB = Math.floor(progress.loaded / MIB);
    if (total && total > 0) return `${loadedMiB}MiB/${formatMiB(total)} (${speed})`;
    return `${loadedMiB}MiB (${speed})`;
  }

  function formatCachedSize(entry: TokenizerEntry): string {
    const bytes = entry.downloadSize ?? entry.bytes?.byteLength ?? entry.size;
    return bytes == null ? "" : formatMiB(bytes);
  }
</script>

<!-- NexT: sidebar > sidebar-inner > site-overview -->
<section class="sidebar-inner" aria-label="分词预设">
  <div class="site-overview">
    <h2 class="tok-title">
      {#if mobile}
        <button
          type="button"
          class="tok-title-toggle"
          aria-expanded={!panelCollapsed}
          aria-controls="tok-panel-body"
          title={panelCollapsed ? "展开分词预设" : "折叠分词预设"}
          onclick={() => (panelCollapsed = !panelCollapsed)}
        >
          <span>分词预设</span>
          <span class="tok-title-tail">
            {#if panelCollapsed}
              <span class="tok-title-count">已选 {tokenizers.checkedCount}</span>
            {/if}
            <svg
              class="caret"
              viewBox="0 0 10 10"
              aria-hidden="true"
              style:transform={panelCollapsed ? "rotate(-90deg)" : undefined}
            >
              <path d="M1.5 3.5 5 7l3.5-3.5z" />
            </svg>
          </span>
        </button>
      {:else}
        <span class="tok-title-label">分词预设</span>
      {/if}
      <span class="tok-title-actions">
        <button
          type="button"
          class="link-btn tok-title-action"
          disabled={visibleGroups.length === 0}
          title={allExpanded ? "折叠全部分组" : "展开全部分组"}
          onclick={toggleAllGroups}>{allExpanded ? "全部折叠" : "全部展开"}</button
        >
        <button
          type="button"
          class="link-btn tok-title-action"
          disabled={running || tokenizers.checkedCount === 0}
          title="取消勾选所有分词预设"
          onclick={() => tokenizers.clearChecked()}>清空选中</button
        >
      </span>
    </h2>

    <div id="tok-panel-body" class="tok-body" hidden={mobile && panelCollapsed}>

    {#if tokenizers.status === "loading"}
      <p class="tok-status">正在加载分词预设列表…</p>
    {:else if tokenizers.status === "error"}
      <p class="tok-status err">无法加载分词预设列表：{tokenizers.error}</p>
    {/if}

    {#if tokenizers.groups.length > 0}
      <div class="tok-search">
        <input
          type="search"
          class="tok-search-input"
          placeholder="搜索模型…"
          aria-label="按模型名搜索分词预设"
          autocomplete="off"
          spellcheck="false"
          value={query}
          oninput={(event) => setSearch(event.currentTarget.value)}
        />
      </div>
      {#if visibleGroups.length > 0}
        <ul class="menu tok-groups">
          {#each visibleGroups as group (group.id)}
            <li class="menu-item tok-group">
              <button
                type="button"
                class="tok-group-h"
                aria-expanded={group.expanded}
                onclick={() => toggleGroup(group.id)}
              >
                <span class="tok-logo-slot">
                  {#if providerLogo(group.id)}
                    <img
                      class="provider-logo"
                      src={providerLogo(group.id)}
                      alt=""
                      aria-hidden="true"
                      width="28"
                      height="28"
                    />
                  {:else}
                    <span class="tok-badge" aria-hidden="true">{badge(group)}</span>
                  {/if}
                </span>
                <span class="tok-name">{group.name}</span>
                {#if checkedIn(group) > 0}
                  <span class="badge" title={`已勾选 ${checkedIn(group)} 个`}>{checkedIn(group)}</span>
                {/if}
                <svg
                  class="caret"
                  viewBox="0 0 10 10"
                  aria-hidden="true"
                  style:transform={group.expanded ? undefined : "rotate(-90deg)"}
                >
                  <path d="M1.5 3.5 5 7l3.5-3.5z" />
                </svg>
              </button>

              {#if group.expanded}
                <ul class="tok-models" transition:fold={{ animate: folded.has(group.id) }}>
                  {#each group.entries as entry (entry.key)}
                    <li class={["tok-model", ((entry.status === "loading" && entry.progress !== null) || (entry.status === "ready" && entry.source === "builtin")) && "stacked"]}>
                      <label title={entryTitle(entry)}>
                        <input
                          type="checkbox"
                          checked={entry.checked}
                          disabled={running}
                          onchange={(event) =>
                            tokenizers.setChecked(entry.key, event.currentTarget.checked)}
                        />
                        <span class="mname">{entry.name}</span>
                      </label>
                      {#if entry.status === "loading" && entry.progress}
                        <span class="mstat progress">{formatProgress(entry)}</span>
                      {:else if entry.status === "loading"}
                        <span class="mstat">加载中…</span>
                      {:else if entry.status === "error"}
                        <span class="mstat err" title={entry.error}>加载失败</span>
                      {:else if entry.status === "ready" && entry.source === "builtin"}
                        <span
                          class="mstat done"
                          title={entry.size
                            ? `已下载并缓存；解压后 ${formatSize(entry.size)}`
                            : "已下载并缓存"}
                        >
                          <span class="check" aria-hidden="true">✓</span>
                          <span>{formatCachedSize(entry)}</span>
                        </span>
                      {/if}
                      {#if group.id === LOCAL_GROUP}
                        <button
                          type="button"
                          class="remove"
                          disabled={running}
                          title="移除"
                          aria-label={`移除 ${entry.name}`}
                          onclick={() => tokenizers.removeLocal(entry.key)}>×</button
                        >
                      {/if}
                    </li>
                  {/each}
                </ul>
              {/if}
            </li>
          {/each}
        </ul>
      {:else if searching}
        <p class="tok-status tok-search-empty">没有匹配的模型</p>
      {/if}
    {/if}

    {#if tokenizers.localError}
      <p class="tok-status err">{tokenizers.localError}</p>
    {/if}
    {#if tokenizers.localNotice}
      <p class="tok-status">{tokenizers.localNotice}</p>
    {/if}

    <ul class="menu tok-add">
      <li class="menu-item">
        <button
          type="button"
          disabled={running}
          title="添加 tokenizer.json（无需 tokenizer_config.json）"
          onclick={() => void tokenizers.addLocal()}>从本地新增</button
        >
      </li>
    </ul>
    </div>
  </div>
</section>

<style>
  /* Provider logos (real SVG marks, see assets/provider-logos/NOTICE.md).
     One fixed 28px slot keeps every group name on the same x; each mark is
     optically sized and centred inside it by its own viewBox (optical height,
     weight and visual centre, not raw ink area). The local/unknown badge
     shares the slot. */
  .tok-logo-slot {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
  }

  .provider-logo {
    display: block;
    width: 28px;
    height: 28px;
    object-fit: contain;
  }
</style>
