<script lang="ts">
  import { run } from "../../state/run.svelte";
  import { STYLES } from "../format";
  import CopyButton from "./CopyButton.svelte";
</script>

<!-- NexT tabs：.tabs > ul.nav-tabs > li.tab(.active) > button；.tab-content 在 ResultView -->
<div class="toolbar tabs">
  <div class="toolbar-row">
    <ul class="nav-tabs" role="radiogroup" aria-label="结果格式">
      {#each STYLES as style (style.id)}
        <li class={["tab", run.style === style.id && "active"]} role="presentation">
          <button
            type="button"
            role="radio"
            aria-checked={run.style === style.id}
            onclick={() => (run.style = style.id)}>{style.label}</button
          >
        </li>
      {/each}
    </ul>
    <span class="toolbar-fill" aria-hidden="true"></span>
    <CopyButton
      class="btn-quiet"
      text={run.copyText()}
      disabled={!run.hasResult}
      title={run.hasResult ? "复制当前格式的源码文本" : ""}
    />
  </div>
</div>
