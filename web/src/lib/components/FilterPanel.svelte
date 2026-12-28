<script lang="ts">
  import { files } from "../../state/files.svelte";
</script>

<section class="filter-panel" aria-label="筛选">
  <label class="opt">
    <input
      type="checkbox"
      checked={files.excludeGit}
      onchange={(event) => files.setExcludeGit(event.currentTarget.checked)}
    />
    <span>排除 .git</span>
    {#if files.stats.git > 0}<span class="count">{files.stats.git}</span>{/if}
  </label>
  <label class="opt">
    <input
      type="checkbox"
      checked={files.useGitignore}
      onchange={(event) => files.setUseGitignore(event.currentTarget.checked)}
    />
    <span>.gitignore</span>
    {#if files.stats.gitignore > 0}<span class="count">{files.stats.gitignore}</span>{/if}
  </label>
  <label class="opt opt-stack" title="保留多次选择的文件或目录">
    <input
      type="checkbox"
      checked={files.multiRoot}
      onchange={(event) => files.setMultiRoot(event.currentTarget.checked)}
    />
    <span class="opt-text">
      <span>多根模式</span>
      <span class="opt-desc">保留多次选择的文件或目录</span>
    </span>
  </label>

  <h3>编程语言</h3>
  {#if files.langStatus === "error"}
    <p class="muted">{files.langMessage || "语言检测不可用"}</p>
  {:else if files.langStatus === "wasm" || files.langStatus === "detecting"}
    <p class="muted">正在检测语言… {files.langProgress.done}/{files.langProgress.total}</p>
  {:else if files.languages.length === 0}
    <p class="muted">选择文件后显示</p>
  {:else}
    {#each files.languages as language (language.name)}
      <label class="opt">
        <input
          type="checkbox"
          checked={language.checked}
          onchange={(event) =>
            files.setLanguageChecked(language.name, event.currentTarget.checked)}
        />
        <span>{language.name}</span>
        <span class="count">{language.count}</span>
      </label>
    {/each}
  {/if}
</section>
