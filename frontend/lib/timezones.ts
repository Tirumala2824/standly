export const DEFAULT_TIMEZONE = "Asia/Kolkata";

export const CURATED_TIMEZONES: readonly string[] = [
  "UTC",
  "America/Los_Angeles",
  "America/Denver",
  "America/Chicago",
  "America/New_York",
  "America/Toronto",
  "America/Sao_Paulo",
  "Europe/London",
  "Europe/Dublin",
  "Europe/Berlin",
  "Europe/Paris",
  "Europe/Amsterdam",
  "Europe/Zurich",
  "Europe/Warsaw",
  "Asia/Dubai",
  "Asia/Kolkata",
  "Asia/Singapore",
  "Asia/Tokyo",
  "Asia/Seoul",
  "Asia/Shanghai",
  "Australia/Sydney",
  "Pacific/Auckland",
];

export const LANGUAGE_OPTIONS: readonly { code: string; label: string }[] = [
  { code: "en", label: "English (en)" },
  { code: "hi", label: "Hindi (hi)" },
  { code: "es", label: "Spanish (es)" },
  { code: "fr", label: "French (fr)" },
  { code: "de", label: "German (de)" },
  { code: "pt", label: "Portuguese (pt)" },
  { code: "ja", label: "Japanese (ja)" },
  { code: "zh", label: "Chinese (zh)" },
];

/** Detect the browser's IANA timezone, falling back to Asia/Kolkata when unavailable. */
export function detectBrowserTimezone(): string {
  try {
    const tz = Intl.DateTimeFormat().resolvedOptions().timeZone;
    if (tz && tz.trim()) return tz.trim();
  } catch {
    // Ignore environments without Intl timezone support
  }
  return DEFAULT_TIMEZONE;
}

/** Return sorted IANA timezone options, ensuring any extra values are included. */
export function getTimezoneOptions(extras: (string | null | undefined)[] = []): string[] {
  const set = new Set<string>(CURATED_TIMEZONES);
  try {
    const intl = Intl as unknown as { supportedValuesOf?: (key: string) => string[] };
    if (typeof intl.supportedValuesOf === "function") {
      for (const tz of intl.supportedValuesOf("timeZone")) {
        set.add(tz);
      }
    }
  } catch {
    // Fallback to curated list
  }
  for (const extra of extras) {
    if (extra && extra.trim()) set.add(extra.trim());
  }
  return Array.from(set).sort((a, b) => a.localeCompare(b));
}
