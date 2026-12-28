<script lang="ts">
  import {
    GITHUB_REPO_LABEL,
    GITHUB_URL,
    LICENSE_LABEL,
    LICENSE_PATH,
    LICENSE_PREFIX
  } from "../config";
</script>

<!-- NexT: footer.footer > .footer-inner -->
<footer class="footer">
  <div class="footer-inner">
    <div class="footer-meta">
      <a
        class="footer-repo"
        href={GITHUB_URL}
        target="_blank"
        rel="noopener noreferrer"
        title={`在 GitHub 查看仓库：${GITHUB_URL}`}
      >
        <i class="footer-github" aria-hidden="true"></i>
        <span class="footer-repo-label">{GITHUB_REPO_LABEL}</span>
      </a>
      <span class="footer-license">
        {LICENSE_PREFIX}<a href={LICENSE_PATH} target="_blank" rel="noreferrer">{LICENSE_LABEL}</a>
      </span>
    </div>
  </div>
</footer>
