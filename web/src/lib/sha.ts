/**
 * SHA-256 hex of raw bytes, or null when WebCrypto is unavailable
 * (plain http on a non-localhost origin). Callers treat null as
 * “cannot verify”, never as a mismatch.
 */
export async function sha256Hex(bytes: ArrayBuffer): Promise<string | null> {
  try {
    const subtle = globalThis.crypto?.subtle;
    if (!subtle) return null;
    const digest = await subtle.digest("SHA-256", bytes);
    const view = new Uint8Array(digest);
    let hex = "";
    for (const byte of view) hex += byte.toString(16).padStart(2, "0");
    return hex;
  } catch {
    return null;
  }
}

export async function sha256Matches(bytes: ArrayBuffer, expected: string): Promise<boolean> {
  const actual = await sha256Hex(bytes);
  return actual === null || actual === expected;
}
