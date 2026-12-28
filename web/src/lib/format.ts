import type { CountSummary } from "./aggregate";
import { MAX_FILE_LABEL } from "./config";
import type { Style } from "./types";

/** Output styles of the result toolbar. */
export const STYLES: { id: Style; label: string }[] = [
  { id: "cloc", label: "cloc" },
  { id: "markdown", label: "markdown" },
  { id: "html", label: "HTML" }
];

/** Summary shown above the table and included in every copied source. */
export function summaryLines(summary: CountSummary): string[] {
  const { ignored } = summary;
  const parts: string[] = [];
  if (ignored.binary) parts.push(`${ignored.binary} binary`);
  if (ignored.oversize) parts.push(`${ignored.oversize} over ${MAX_FILE_LABEL}`);
  if (ignored.failed) parts.push(`${ignored.failed} unreadable`);
  const detail = parts.length > 0 ? ` (${parts.join(", ")})` : "";
  return [
    `${summary.textFiles} text files`,
    `${ignored.total} files ignored${detail}`,
    `tokenizers: ${summary.tokenizers.join(", ")}`
  ];
}

function headers(summary: CountSummary): string[] {
  return ["Language", "files", ...summary.tokenizers.map((name) => `tokens(${name})`)];
}

function cells(summary: CountSummary): string[][] {
  return summary.rows.map((row) => [
    row.language,
    String(row.files),
    ...row.tokens.map(String)
  ]);
}

function sumCells(summary: CountSummary): string[] {
  return ["SUM", String(summary.sum.files), ...summary.sum.tokens.map(String)];
}

/** cloc-style plain text: summary lines plus an aligned monospace table. */
export function formatCloc(summary: CountSummary): string {
  const head = headers(summary);
  const body = cells(summary);
  const foot = sumCells(summary);
  const widths = head.map((title, column) =>
    Math.max(title.length, foot[column].length, ...body.map((row) => row[column].length))
  );
  const line = (row: string[]): string =>
    row
      .map((cell, column) => (column === 0 ? cell.padEnd(widths[column]) : cell.padStart(widths[column])))
      .join("  ")
      .trimEnd();
  const rule = widths.map((width) => "-".repeat(width)).join("  ");
  const lead = summaryLines(summary).map((text) => {
    const match = /^(\d+)(.*)$/.exec(text);
    return match ? `${match[1].padStart(6)}${match[2]}` : text;
  });
  return [...lead, "", line(head), rule, ...body.map(line), rule, line(foot)].join("\n") + "\n";
}

/** Markdown source (a pipe table); the UI shows this source in a code block. */
export function formatMarkdown(summary: CountSummary): string {
  const head = headers(summary);
  const row = (cells: string[]): string => `| ${cells.join(" | ")} |`;
  const lines = [
    ...summaryLines(summary).map((text) => `${text}  `),
    "",
    row(head),
    row(head.map((_, column) => (column === 0 ? "---" : "---:"))),
    ...cells(summary).map(row),
    row(sumCells(summary).map((cell) => `**${cell}**`))
  ];
  return lines.join("\n") + "\n";
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/** HTML source: a bare <table> that can be pasted into any page (rendered by the UI). */
export function formatHtml(summary: CountSummary): string {
  const head = headers(summary)
    .map((title) => `<th>${escapeHtml(title)}</th>`)
    .join("");
  const body = cells(summary).map(
    (row) =>
      `<tr>${row.map((cell, column) => (column === 0 ? `<td>${escapeHtml(cell)}</td>` : `<td>${cell}</td>`)).join("")}</tr>`
  );
  const foot = sumCells(summary)
    .map((cell) => `<td>${cell}</td>`)
    .join("");
  return [
    ...summaryLines(summary).map((text) => `<p>${escapeHtml(text)}</p>`),
    "<table>",
    `<thead><tr>${head}</tr></thead>`,
    "<tbody>",
    ...body,
    "</tbody>",
    `<tfoot><tr>${foot}</tr></tfoot>`,
    "</table>"
  ].join("\n") + "\n";
}

/** Source text copied by the Copy button for the given style. */
export function formatSource(summary: CountSummary, style: Style): string {
  switch (style) {
    case "markdown":
      return formatMarkdown(summary);
    case "html":
      return formatHtml(summary);
    case "cloc":
    default:
      return formatCloc(summary);
  }
}

function groupDigits(value: number): string {
  return String(value).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
}

/**
 * Table markup for the rendered HTML view. Numbers carry thousands
 * separators here; the copied sources stay plain.
 */
export function renderTableHtml(summary: CountSummary): string {
  const head = headers(summary)
    .map((title, column) => `<th${column === 0 ? "" : ' class="num"'}>${escapeHtml(title)}</th>`)
    .join("");
  const body = summary.rows
    .map(
      (row) =>
        `<tr><td>${escapeHtml(row.language)}</td><td class="num">${groupDigits(row.files)}</td>${row.tokens
          .map((tokens) => `<td class="num">${groupDigits(tokens)}</td>`)
          .join("")}</tr>`
    )
    .join("");
  const foot = `<tr><td>SUM</td><td class="num">${groupDigits(summary.sum.files)}</td>${summary.sum.tokens
    .map((tokens) => `<td class="num">${groupDigits(tokens)}</td>`)
    .join("")}</tr>`;
  return (
    `<table class="result-table"><thead><tr>${head}</tr></thead>` +
    `<tbody>${body}</tbody>` +
    `<tfoot>${foot}</tfoot></table>`
  );
}
