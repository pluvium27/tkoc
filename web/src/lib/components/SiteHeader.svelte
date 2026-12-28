<script lang="ts">
  import { files } from "../../state/files.svelte";
  import { run } from "../../state/run.svelte";
  import { tokenizers } from "../../state/tokenizers.svelte";
  import webcUrl from "../../../../build/tkoc.webc?url";
  import { SITE_TITLE, SITE_SUBTITLE, agentPromptFor, cliCommandFor, siteOrigin } from "../config";
  import AgentPrompt from "./AgentPrompt.svelte";
  import CodeCopyButton from "./CodeCopyButton.svelte";
  import HelpTip from "./HelpTip.svelte";
  import ThemeToggle from "./ThemeToggle.svelte";

  const site = siteOrigin();
  const cliCommand = cliCommandFor(site, webcUrl);
  const agentPrompt = agentPromptFor(site);
  const running = $derived(run.status === "running");

  /** Files a run would count; `rev`/`stats` are what make this re-run. */
  const effectiveCount = $derived.by(() => {
    void files.rev;
    void files.stats;
    return files.effectiveFiles().length;
  });

  const checkedCount = $derived(tokenizers.checkedCount);

  /** File picking and the run must not overlap. */
  const controlsLocked = $derived(running || files.busy);

  const startDisabled = $derived(
    running || files.busy || checkedCount === 0 || effectiveCount === 0
  );

  /** One short line: why the run can or cannot start right now. */
  const hint = $derived.by(() => {
    if (running) return "";
    if (run.status === "error" && run.error) return run.error;
    if (run.status === "cancelled") return "已中止，可重新开始";
    if (files.scanError) return files.scanError;
    if (files.scanning) return files.scanMessage || "正在读取…";
    if (files.langStatus === "wasm") return "正在加载 wasm…";
    if (files.langStatus === "detecting") {
      return `正在检测语言… ${files.langProgress.done}/${files.langProgress.total}`;
    }
    if (tokenizers.status === "loading") return "正在加载分词预设列表…";
    if (checkedCount === 0) return "请至少勾选一个分词预设";
    if (!files.hasTree) return "";
    if (effectiveCount === 0) return "没有可统计的文件，请检查文件树或筛选";
    const ready = `已选 ${checkedCount} 个分词预设 · ${effectiveCount} 个文件`;
    return run.status === "done" ? `计算完成 · ${ready}` : ready;
  });

  const hintIsError = $derived(
    !running &&
      ((run.status === "error" && run.error !== "") ||
        (files.scanError !== "" && !files.scanning))
  );

  const percent = $derived(Math.floor(run.percent));

  /** Rate line under the progress bar (the bar itself says “click to abort”). */
  const runningDetail = $derived(
    run.progressDetail.replace(/\s*·\s*点击中止$/, "") || "点击进度条可中止"
  );

  function onRunClick(): void {
    if (running) run.cancel();
    else void run.start();
  }
</script>

<!-- NexT: header > header-inner > headband + site-meta (brand) + menu -->
<header class="header">
  <div class="header-inner">
    <div class="headband"></div>

    <div class="site-meta">
      <div class="brand">
        <h1 class="site-title">{SITE_TITLE}</h1>
        <span class="site-subtitle">{SITE_SUBTITLE}</span>
      </div>
      <ThemeToggle />
    </div>

    <ul class="menu pick-links" aria-label="选择文件或目录">
      <li class="menu-item">
        <button
          type="button"
          disabled={controlsLocked}
          onclick={() => void files.pick("files")}
        >
          <svg class="menu-icon" viewBox="0 0 16 16" aria-hidden="true">
            <path fill-rule="evenodd" d="M3.5 1.5h5.7l3.3 3.3v9.7h-9zM9.7 2.2v2.1h2.1z" />
          </svg>
          <span>选择文件</span>
        </button>
      </li>
      <li class="menu-item">
        <button
          type="button"
          disabled={controlsLocked}
          onclick={() => void files.pick("dir")}
        >
          <svg class="menu-icon" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M1.5 3h4.6l1.4 1.6h7V13h-13z" />
          </svg>
          <span>选择目录</span>
        </button>
      </li>
    </ul>

    <div class="run-wrap">
      <button
        type="button"
        class={["btn", "run-btn", running && "running"]}
        disabled={!running && startDisabled}
        title={running ? run.progressDetail : startDisabled ? hint : "开始统计已选文件"}
        aria-label={running
          ? `正在计算：${run.progressLabel}，${percent}%，点击中止`
          : "开始计算"}
        onclick={onRunClick}
      >
        {#if running}
          <span class="fill" style:width={`${run.percent}%`} aria-hidden="true"></span>
          <span class="live" aria-hidden="true"></span>
          <span class="ptext">
            <span class="plabel">{run.progressLabel}</span>
            <span class="pct">{percent}%</span>
          </span>
        {:else}
          开始计算
        {/if}
      </button>
      {#if running}
        <p class="hint nowrap">{runningDetail}</p>
      {:else if hint}
        <p class={["hint", hintIsError && "err"]} aria-live="polite">{hint}</p>
      {/if}
    </div>

    <div class="cli-wrap">
      <div class="cli-label-row">
        <span class="cli-label">在命令行使用：</span>
        <HelpTip
          before="您需要先安装 "
          linkLabel="wasmer"
          linkHref="https://docs.wasmer.io/install/"
        />
      </div>
      <div class="cli-box">
        <pre class="cli" title={cliCommand}><code>{cliCommand}</code></pre>
        <CodeCopyButton text={cliCommand} title="复制命令" />
      </div>
      <AgentPrompt prompt={agentPrompt} />
    </div>
  </div>
</header>
