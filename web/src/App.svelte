<script lang="ts">
  import FileTreePanel from "./lib/components/FileTreePanel.svelte";
  import FilterPanel from "./lib/components/FilterPanel.svelte";
  import Footer from "./lib/components/Footer.svelte";
  import GithubCorner from "./lib/components/GithubCorner.svelte";
  import ResultView from "./lib/components/ResultView.svelte";
  import SiteHeader from "./lib/components/SiteHeader.svelte";
  import TokenizerPanel from "./lib/components/TokenizerPanel.svelte";
  import Toolbar from "./lib/components/Toolbar.svelte";
  import { files } from "./state/files.svelte";
  import { run } from "./state/run.svelte";

  /** Drag depth counter: entering a child fires dragenter again. */
  let dragDepth = $state(0);
  const dragActive = $derived(dragDepth > 0);
  /** Do not accept drops while a scan, detection or counting run is going on. */
  const canDrop = $derived(!files.busy && run.status !== "running");

  function hasFiles(transfer: DataTransfer | null): boolean {
    return !!transfer && Array.from(transfer.types).includes("Files");
  }

  function onDragEnter(event: DragEvent): void {
    if (!hasFiles(event.dataTransfer)) return;
    event.preventDefault();
    dragDepth++;
  }

  function onDragOver(event: DragEvent): void {
    if (!hasFiles(event.dataTransfer)) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = canDrop ? "copy" : "none";
  }

  function onDragLeave(): void {
    dragDepth = Math.max(0, dragDepth - 1);
  }

  function onDrop(event: DragEvent): void {
    if (!hasFiles(event.dataTransfer)) return;
    // Always stop the browser from navigating to the dropped file.
    event.preventDefault();
    dragDepth = 0;
    if (!canDrop || !event.dataTransfer) return;
    void files.importDrop(event.dataTransfer);
  }
</script>

<svelte:window
  ondragenter={onDragEnter}
  ondragover={onDragOver}
  ondragleave={onDragLeave}
  ondrop={onDrop}
/>

<!-- NexT (Pisces) 的骨架：container > main-inner > [header + sidebar | content-wrap] + footer。
     分栏由 app.css 的 .side-column / .main 决定（手绘稿 docs/images/draftv1.jpg）。 -->
<div class="container">
  <GithubCorner />

  <div class="main-inner">
    <div class="side-column">
      <SiteHeader />
      <TokenizerPanel />
    </div>

    <main class="main">
      <div class="content-wrap">
        <Toolbar />
        <ResultView />
        <div class="lower">
          <FileTreePanel />
          <FilterPanel />
        </div>
      </div>
    </main>
  </div>

  <Footer />

  <!-- 拖放提示：始终渲染，用 CSS transition 淡入淡出，避免闪烁 -->
  <div
    class={["drop-overlay", dragActive && "active", dragActive && !canDrop && "blocked"]}
    aria-hidden={!dragActive}
  >
    <div class="drop-box">
      {#if canDrop}
        <span>松开以添加文件或目录</span>
        <span class="drop-sub">文件会放进「未归类」，目录会成为新的根</span>
      {:else}
        <span>正在处理，暂时无法添加</span>
        <span class="drop-sub">请等待当前读取或计算结束</span>
      {/if}
    </div>
  </div>
</div>
