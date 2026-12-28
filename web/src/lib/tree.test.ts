import { describe, expect, it } from "vitest";
import {
  collectCheckedFiles,
  countFiles,
  flattenVisible,
  setSubtreeChecked,
  uniqueName,
  type TreeNode
} from "./tree";
import { scanFileList, scanFiles } from "./scan";

function file(name: string, relativePath = ""): File {
  const f = new File([`// ${name}\n`], name, { type: "text/plain" });
  if (relativePath) {
    Object.defineProperty(f, "webkitRelativePath", { value: relativePath });
  }
  return f;
}

describe("uniqueName", () => {
  it("appends increasing suffixes", () => {
    const used = new Set(["a", "a (2)"]);
    expect(uniqueName("a", used)).toBe("a (3)");
    expect(uniqueName("b", used)).toBe("b");
  });
});

describe("flat files and the 未归类 bucket", () => {
  it("puts files without a path under 未归类", () => {
    const result = scanFiles([file("a.go"), file("b.go")]);
    expect(result.root.name).toBe("未归类");
    expect(result.root.rootKind).toBe("files");
    expect(result.root.children.map((n) => n.name).sort()).toEqual(["a.go", "b.go"]);
  });

  it("groups webkitRelativePath files by top-level directory and leaves flat files in 未归类", () => {
    const results = scanFileList([
      file("main.go", "proj/main.go"),
      file("util.go", "proj/src/util.go"),
      file("doc.md", "other/doc.md"),
      file("loose.go")
    ]);
    expect(results.map((r) => r.root.name)).toEqual(["proj", "other", "未归类"]);
    const proj = results[0].root;
    expect(proj.children.map((n) => n.name)).toEqual(["src", "main.go"]);
    expect(proj.children[0].children[0].path).toBe("src/util.go");
    const bucket = results[2].root;
    expect(bucket.rootKind).toBe("files");
    expect(bucket.children[0].name).toBe("loose.go");
  });
});

describe("multi-root tree helpers", () => {
  it("aggregates counts and visible rows across roots", () => {
    const a = scanFiles([file("a.go"), file("b.go")]).root;
    const b = scanFiles([file("c.go")]).root;
    expect(countFiles([a, b])).toBe(3);
    expect(collectCheckedFiles([a, b]).length).toBe(3);
    const rows = flattenVisible([a, b]);
    expect(rows.map((r) => r.node.name)).toEqual(["未归类", "a.go", "b.go", "未归类", "c.go"]);
  });

  it("respects tri-state check boxes per root", () => {
    const root: TreeNode = scanFileList([
      file("a.go", "proj/a.go"),
      file("b.go", "proj/b.go")
    ])[0].root;
    const [a, b] = root.children;
    a.checked = false;
    expect(root).toBeTruthy();
    expect(collectCheckedFiles(root).map((n) => n.name)).toEqual(["b.go"]);
    setSubtreeChecked(root, false);
    expect(collectCheckedFiles(root)).toEqual([]);
    expect(flattenVisible(root).map((r) => r.state)).toEqual(["none", "none", "none"]);
    setSubtreeChecked(root, true);
    expect(collectCheckedFiles(root).length).toBe(2);
  });
});
