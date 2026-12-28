import { afterEach, describe, expect, it, vi } from "vitest";
import { agentPromptFor, cliCommandFor, siteOrigin } from "./config";

afterEach(() => vi.unstubAllGlobals());

describe("runtime site URL", () => {
  it("derives the site from the current page", () => {
    vi.stubGlobal("window", { location: { origin: "https://tkoc.saltworks.cn" } });
    expect(siteOrigin()).toBe("https://tkoc.saltworks.cn");
  });

  it("fails outside a browser instead of baking in a host", () => {
    expect(() => siteOrigin()).toThrow(/browser/);
  });

  it("builds a one-line CLI command for the given site", () => {
    const site = "https://tkoc.saltworks.cn";
    const webc = "/assets/tkoc-test.webc";
    const command = cliCommandFor(site, webc);
    expect(command).toBe(
      `wasmer run --net --env TKOC_SITE=${site} --volume .:/cwd ${site}${webc} -- --tokenizer interactive /cwd`
    );
    expect(command).not.toContain("\n");
    expect(command.startsWith("wasmer run ")).toBe(true);
    expect(command).not.toContain("curl");
    expect(command).not.toContain("/work");
    expect(command.endsWith("-- --tokenizer interactive /cwd")).toBe(true);
  });

  it("normalizes a trailing slash and works for a local origin", () => {
    const command = cliCommandFor("http://127.0.0.1:8788/", "/assets/tkoc-test.webc");
    expect(command).toContain("--env TKOC_SITE=http://127.0.0.1:8788 ");
    expect(command).toContain("http://127.0.0.1:8788/assets/tkoc-test.webc");
    expect(command).toContain("--volume .:/cwd ");
  });

  it("accepts a webc path without a leading slash", () => {
    expect(cliCommandFor("https://tkoc.saltworks.cn", "assets/tkoc-test.webc")).toContain(
      "https://tkoc.saltworks.cn/assets/tkoc-test.webc"
    );
  });

  it("builds the AI agent prompt with the current site", () => {
    const prompt = agentPromptFor("https://tkoc.saltworks.cn/");
    const lines = prompt.split("\n");
    expect(lines).toHaveLength(3);
    expect(lines[0]).toContain("安装 tkoc");
    expect(lines[1]).toContain('阅读 https://tkoc.saltworks.cn 上的 "在命令行中使用" 说明');
    expect(lines[1]).toContain("如果该页面无法打开, 向用户求助.");
    expect(lines[2]).toBe("说明: 该分词器使用 wasm 技术优化");
    expect(prompt).not.toContain("{{site_url}}");
    expect(prompt).not.toContain("https://tkoc.saltworks.cn//");
  });
});
