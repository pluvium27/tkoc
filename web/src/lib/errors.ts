/** Best-effort message for anything that was thrown. */
export function errorText(err: unknown): string {
  if (err instanceof Error && err.message) return err.message;
  if (typeof err === "string" && err) return err;
  try {
    const text = String(err);
    return text || "未知错误";
  } catch {
    return "未知错误";
  }
}
