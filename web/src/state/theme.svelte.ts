export type ThemePreference = "auto" | "dark" | "light";

const STORAGE_KEY = "tkoc-theme";
const NEXT: Record<ThemePreference, ThemePreference> = {
  auto: "dark",
  dark: "light",
  light: "auto"
};

function isPreference(value: string | null): value is ThemePreference {
  return value === "auto" || value === "dark" || value === "light";
}

function readPreference(): ThemePreference {
  if (typeof localStorage === "undefined") return "auto";
  try {
    const value = localStorage.getItem(STORAGE_KEY);
    return isPreference(value) ? value : "auto";
  } catch {
    return "auto";
  }
}

function systemPrefersDark(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-color-scheme: dark)").matches
  );
}

class ThemeStore {
  preference = $state<ThemePreference>(readPreference());
  systemDark = $state(systemPrefersDark());

  constructor() {
    if (typeof window !== "undefined" && typeof window.matchMedia === "function") {
      window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", (event) => {
        this.systemDark = event.matches;
        this.apply();
      });
    }
    this.apply();
  }

  get resolved(): "light" | "dark" {
    if (this.preference === "auto") return this.systemDark ? "dark" : "light";
    return this.preference;
  }

  apply(): void {
    if (typeof document !== "undefined") {
      document.documentElement.dataset.theme = this.resolved;
    }
  }

  cycle(): void {
    this.preference = NEXT[this.preference];
    try {
      localStorage.setItem(STORAGE_KEY, this.preference);
    } catch {
      // Storage can be unavailable (file://, privacy mode); theme still applies.
    }
    this.apply();
  }
}

export const theme = new ThemeStore();
