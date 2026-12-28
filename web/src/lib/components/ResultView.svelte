<script lang="ts">
  import { files } from "../../state/files.svelte";
  import { run } from "../../state/run.svelte";
  import { formatSource, renderTableHtml, summaryLines } from "../format";
</script>

<!-- NexT tabs：.tab-content > .tab-pane.active（tkoc 只有一个面板，格式切换改的是内容） -->
<div class="tab-content">
  <section
    class={["result", "tab-pane", "active", run.summary && run.style !== "html" && "has-code"]}
    aria-live="polite"
    aria-busy={run.status === "running"}
  >
    {#if run.error}
      <div class="note danger">{run.error}</div>
    {/if}
    {#if run.warnings.length > 0}
      <div class="note default">
        <ul>
          {#each run.warnings as warning}<li>{warning}</li>{/each}
        </ul>
      </div>
    {/if}
    {#if run.summary}
      <!-- 格式切换也重建这一块：新内容淡入 + 轻微上移，旧内容立即让位（不闪白、不叠字） -->
      {#key run.style}
        <div class="result-body">
          {#if run.style === "html"}
            <div class="summary">
              {#each summaryLines(run.summary) as line}<p>{line}</p>{/each}
            </div>
            <div class="table-container">{@html renderTableHtml(run.summary)}</div>
          {:else}
            <!-- cloc and markdown are both shown as the source in a code block -->
            <pre class="cloc">{formatSource(run.summary, run.style)}</pre>
          {/if}
        </div>
      {/key}
    {:else if run.status === "running"}
      <p class="empty">正在计算…</p>
    {:else if !files.hasTree}
      <p class="empty">
        <button
          type="button"
          class="empty-action"
          disabled={files.busy}
          onclick={() => void files.pick("files")}
        >
          选择待统计<span class="empty-link">文件或目录</span>，或将它们拖至此处
        </button>
      </p>
    {:else}
      <p class="empty">勾选分词预设，然后点击“开始计算”。</p>
    {/if}
  </section>
</div>
