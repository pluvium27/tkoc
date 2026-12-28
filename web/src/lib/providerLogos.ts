import deepseek from "../assets/provider-logos/deepseek.svg";
import gemma from "../assets/provider-logos/gemma.svg";
import kimi from "../assets/provider-logos/kimi.svg";
import minicpm from "../assets/provider-logos/minicpm.png";
import minimax from "../assets/provider-logos/minimax.svg";
import qwen from "../assets/provider-logos/qwen.svg";

/** Built-in provider id → its SVG logo (see assets/provider-logos/NOTICE.md). */
const PROVIDER_LOGOS: Record<string, string> = { deepseek, qwen, gemma, kimi, minicpm, minimax };

export function providerLogo(id: string): string | null {
  return PROVIDER_LOGOS[id] ?? null;
}
