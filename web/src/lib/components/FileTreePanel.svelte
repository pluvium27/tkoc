<script lang="ts">
  import { tick } from "svelte";
  import { files } from "../../state/files.svelte";
  import { run, type FileResultEntry } from "../../state/run.svelte";
  import { indeterminate } from "../indeterminate";
  import { flattenVisible, type TreeNode } from "../tree";

  type MenuState = { node: TreeNode; x: number; y: number };

  // `raw` keeps the tree node unproxied so removeNode() gets the real object.
  let menu = $state.raw<MenuState | null>(null);
  let menuEl = $state<HTMLDivElement | null>(null);

  // The tree nodes are plain objects; `rev` is what makes this re-run.
  const rows = $derived.by(() => {
    void files.rev;
    return files.hasTree ? flattenVisible(files.getRoots()) : [];
  });

  function nodeTitle(node: TreeNode): string {
    if (node.parent === null && node.originalName && node.originalName !== node.name) {
      return `${node.originalName}（列表中显示为 ${node.name}）`;
    }
    return node.path || node.name;
  }

  function outcomeLabel(entry: FileResultEntry): string {
    const outcome = entry.outcome;
    switch (outcome.kind) {
      case "counted":
        return outcome.tokens.toLocaleString("en-US");
      case "binary":
        return "二进制";
      case "oversize":
        return "过大";
      case "error":
        return "失败";
    }
  }

  function entryTitle(entry: FileResultEntry): string {
    const outcome = entry.outcome;
    if (outcome.kind === "counted") {
      return `${entry.tokenizer}: ${outcome.tokens.toLocaleString("en-US")} tokens`;
    }
    if (outcome.kind === "oversize") return `${entry.tokenizer}: 超过大小限制`;
    if (outcome.kind === "error") return `${entry.tokenizer}: 失败（${outcome.message}）`;
    return `${entry.tokenizer}: 二进制`;
  }

  function resultFor(node: TreeNode): { text: string; title: string; isStatus: boolean } | null {
    if (node.kind === "dir") {
      const totals = run.directoryResults.get(node.id);
      if (!totals || totals.length === 0) return null;
      return {
        text: totals.map((item) => item.tokens.toLocaleString("en-US")).join(" · "),
        title: totals
          .map((item) => `${item.tokenizer}: ${item.tokens.toLocaleString("en-US")} tokens`)
          .join("\n"),
        isStatus: false
      };
    }
    const entries = run.fileResults.get(node.id);
    if (!entries || entries.length === 0) return null;
    const allCounted = entries.every((entry) => entry.outcome.kind === "counted");
    const firstStatus = entries.find((entry) => entry.outcome.kind !== "counted");
    return {
      text: allCounted
        ? entries.map((entry) => outcomeLabel(entry)).join(" · ")
        : outcomeLabel(firstStatus ?? entries[0]),
      title: entries.map(entryTitle).join("\n"),
      isStatus: !allCounted
    };
  }

  function openMenu(event: MouseEvent, node: TreeNode): void {
    event.preventDefault();
    event.stopPropagation();
    menu = { node, x: event.clientX, y: event.clientY };
    void tick().then(() => {
      menuEl?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus();
    });
  }

  function closeMenu(): void {
    menu = null;
  }

  function removeMenuItem(): void {
    if (!menu) return;
    const node = menu.node;
    menu = null;
    files.removeNode(node);
  }

  // Keep the menu inside the viewport after it has been laid out.
  $effect(() => {
    const current = menu;
    const el = menuEl;
    if (!current || !el) return;
    const margin = 8;
    // Layout size, not getBoundingClientRect(): the open animation scales the menu.
    const width = el.offsetWidth;
    const height = el.offsetHeight;
    const maxX = Math.max(margin, window.innerWidth - width - margin);
    const maxY = Math.max(margin, window.innerHeight - height - margin);
    const x = Math.min(Math.max(margin, current.x), maxX);
    const y = Math.min(Math.max(margin, current.y), maxY);
    if (x !== current.x || y !== current.y) menu = { ...current, x, y };
  });

  // Close on a click elsewhere, Escape, scrolling, resize or another right-click.
  $effect(() => {
    if (!menu) return;
    const onPointerDown = (event: PointerEvent): void => {
      const target = event.target;
      if (target instanceof Element && target.closest(".ctx-menu")) return;
      closeMenu();
    };
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      closeMenu();
    };
    const onScroll = (): void => closeMenu();
    const onResize = (): void => closeMenu();
    const onContextMenu = (event: MouseEvent): void => {
      const target = event.target;
      if (target instanceof Element && target.closest(".ctx-menu")) return;
      closeMenu();
    };
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("scroll", onScroll, true);
    window.addEventListener("resize", onResize);
    window.addEventListener("contextmenu", onContextMenu, true);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("resize", onResize);
      window.removeEventListener("contextmenu", onContextMenu, true);
    };
  });
</script>

<section class="tree-panel" aria-label="文件树">
  <div class="tree-meta">
    <span>文件</span>
    {#if files.hasTree}
      <span class="muted">已选 {files.stats.checked} / {files.stats.total}</span>
      <button type="button" class="link-btn" onclick={() => files.setAll(true)}>全选</button>
      <button type="button" class="link-btn" onclick={() => files.setAll(false)}>全不选</button>
    {/if}
  </div>
  <div
    class="tree"
    role="tree"
    tabindex="-1"
    aria-label="文件树"
    onscroll={() => closeMenu()}
    oncontextmenu={(event) => { event.preventDefault(); closeMenu(); }}
  >
    {#if !files.hasTree}
      <p class="muted pad">尚未选择文件或目录。</p>
    {:else}
      {#each rows as row (row.key)}
        {const result = $derived(resultFor(row.node))}
        {#if row.more > 0}
          <div class="row" style:padding-left={`${8 + row.depth * 14}px`}>
            <button
              type="button"
              class="link-btn"
              onclick={() => files.showMore(row.node)}>… 还有 {row.more} 项</button
            >
          </div>
        {:else}
          <div
            class="row"
            role="treeitem"
            tabindex="-1"
            aria-selected={row.state === "all"}
            aria-level={row.depth + 1}
            style:padding-left={`${8 + row.depth * 14}px`}
            data-node-name={row.node.name}
            oncontextmenu={(event) => openMenu(event, row.node)}
          >
            {#if row.node.kind === "dir"}
              <button
                type="button"
                class="twisty"
                aria-expanded={row.node.expanded}
                aria-label={row.node.expanded ? `折叠 ${row.node.name}` : `展开 ${row.node.name}`}
                onclick={() => files.toggleExpand(row.node)}
              >
                <svg
                  viewBox="0 0 10 10"
                  aria-hidden="true"
                  style:transform={row.node.expanded ? undefined : "rotate(-90deg)"}
                >
                  <path d="M1.5 3.5 5 7l3.5-3.5z" />
                </svg>
              </button>
            {:else}
              <span class="twisty-gap" aria-hidden="true"></span>
            {/if}
            <label title={nodeTitle(row.node)}>
              <input
                type="checkbox"
                checked={row.state === "all"}
                use:indeterminate={row.state === "some"}
                aria-checked={row.state === "some" ? "mixed" : undefined}
                onchange={(event) => files.toggleNode(row.node, event.currentTarget.checked)}
              />
              <span class="name">{row.node.name}</span>
            </label>
            {#if result}
              <span class={["row-results", result.isStatus && "status"]} title={result.title}>{result.text}</span>
            {/if}
            {#if row.node.note}
              <span class="row-note">{row.node.note}</span>
            {/if}
          </div>
        {/if}
      {/each}
    {/if}
  </div>
  {#if files.notes.length > 0}
    <div class="tree-foot">
      {#each files.notes.slice(0, 3) as note}<div>{note}</div>{/each}
    </div>
  {/if}
  {#if menu}
    <div
      class="ctx-menu"
      role="menu"
      tabindex="-1"
      aria-label={`${menu.node.name} 的操作`}
      oncontextmenu={(event) => event.preventDefault()}
      style:left={`${menu.x}px`}
      style:top={`${menu.y}px`}
      bind:this={menuEl}
    >
      <button
        type="button"
        class="ctx-item"
        role="menuitem"
        title="从当前列表移除，不会删除磁盘上的文件"
        onclick={removeMenuItem}
      >
        <span>删除</span>
        <span class="ctx-hint">仅从列表移除</span>
      </button>
    </div>
  {/if}
</section>
