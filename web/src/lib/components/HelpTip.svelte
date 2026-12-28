<script lang="ts">
  let {
    before = "",
    linkLabel = "",
    linkHref = ""
  }: { before?: string; linkLabel?: string; linkHref?: string } = $props();

  let open = $state(false);
  let root: HTMLElement | undefined = $state();

  function onPointerDown(event: PointerEvent): void {
    if (!open) return;
    const target = event.target;
    if (root && target instanceof Node && !root.contains(target)) open = false;
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape") return;
    open = false;
    const active = document.activeElement;
    if (active instanceof HTMLElement && root?.contains(active)) active.blur();
  }
</script>

<svelte:window onpointerdown={onPointerDown} onkeydown={onKeydown} />

<span class={["help", open && "open"]} bind:this={root}>
  <button
    type="button"
    class="help-icon"
    aria-label="帮助"
    aria-describedby="site-help-tip"
    onclick={() => (open = !open)}
  >
    <svg class="help-glyph" viewBox="0 0 512 512" aria-hidden="true" focusable="false">
      <path d="M256 512a256 256 0 1 0 0-512 256 256 0 1 0 0 512zm0-336c-17.7 0-32 14.3-32 32 0 13.3-10.7 24-24 24s-24-10.7-24-24c0-44.2 35.8-80 80-80s80 35.8 80 80c0 47.2-36 67.2-56 74.5l0 3.8c0 13.3-10.7 24-24 24s-24-10.7-24-24l0-8.1c0-20.5 14.8-35.2 30.1-40.2 6.4-2.1 13.2-5.5 18.2-10.3 4.3-4.2 7.7-10 7.7-19.6 0-17.7-14.3-32-32-32zM224 368a32 32 0 1 1 64 0 32 32 0 1 1 -64 0z" />
    </svg>
  </button>
  <span id="site-help-tip" class="help-tip" role="tooltip">
    {before}{#if linkLabel && linkHref}<a
        class="help-link"
        href={linkHref}
        target="_blank"
        rel="noopener noreferrer">{linkLabel}</a
      >{/if}
  </span>
</span>

<style>
  .help {
    position: relative;
    z-index: 30;
    display: inline-flex;
    align-items: center;
    margin-left: 4px;
  }

  .help-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: transparent;
    color: var(--grey-dark);
    cursor: pointer;
    transition: color 0.15s ease, background-color 0.15s ease;
  }

  .help-glyph {
    display: block;
    width: 16px;
    height: 16px;
    fill: currentColor;
  }

  .help-icon:focus-visible {
    outline: 2px solid var(--link-decoration-color);
    outline-offset: 2px;
  }

  .help.open .help-icon {
    color: var(--black-deep);
    background: var(--menu-item-bg-color);
  }

  .help-tip {
    position: absolute;
    top: calc(100% + 8px);
    right: 0;
    padding: 6px 10px;
    border: 1px solid var(--border-color);
    border-radius: 3px;
    background: var(--content-bg-color);
    box-shadow: var(--box-shadow);
    color: var(--text-color);
    font-size: 12px;
    line-height: 1.5;
    white-space: nowrap;
    opacity: 0;
    visibility: hidden;
    transform: translateY(-2px);
    transition:
      opacity 140ms ease,
      transform 140ms ease,
      visibility 0s linear 140ms;
  }

  /* 按钮和气泡之间的透明桥：鼠标移向链接时 hover 不会中断 */
  .help-tip::before {
    content: "";
    position: absolute;
    top: -10px;
    right: 0;
    left: 0;
    height: 10px;
  }

  .help-link {
    color: var(--link-color);
    border-bottom: 1px solid var(--link-decoration-color);
    text-decoration: none;
    outline: none;
  }

  .help-link:hover {
    color: var(--link-hover-color);
    border-bottom-color: var(--link-decoration-hover-color);
  }

  .help-link:focus-visible {
    outline: 2px solid var(--link-decoration-color);
    outline-offset: 2px;
  }

  .help.open .help-tip,
  .help:has(:focus-visible) .help-tip,
  .help-icon:focus-visible + .help-tip {
    opacity: 1;
    visibility: visible;
    transform: translateY(0);
    transition-delay: 0s;
  }

  /* 手机端卡片从页面左缘开始，气泡左对齐避免超出屏幕 */
  @media (max-width: 767px) {
    .help-tip {
      right: auto;
      left: 0;
    }
  }

  @media (hover: hover) {
    .help:hover .help-tip {
      opacity: 1;
      visibility: visible;
      transform: translateY(0);
      transition-delay: 0s;
    }

    .help-icon:hover {
      color: var(--black-deep);
      background: var(--menu-item-bg-color);
    }
  }
</style>
