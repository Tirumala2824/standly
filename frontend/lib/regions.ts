export type RegionOption = {
  code: string;
  label: string;
};

/**
 * Common ISO 3166-1 alpha-2 country codes and controlled office region codes
 * surfaced as datalist suggestions in admin and engineer preference forms.
 */
export const COMMON_REGION_OPTIONS: RegionOption[] = [
  { code: "IN", label: "India" },
  { code: "IN-BLR", label: "Bengaluru, India" },
  { code: "IN-HYD", label: "Hyderabad, India" },
  { code: "IN-MUM", label: "Mumbai, India" },
  { code: "IN-DEL", label: "Delhi NCR, India" },
  { code: "US", label: "United States" },
  { code: "US-SFO", label: "San Francisco, US" },
  { code: "US-NYC", label: "New York, US" },
  { code: "US-SEA", label: "Seattle, US" },
  { code: "GB", label: "United Kingdom" },
  { code: "GB-LON", label: "London, UK" },
  { code: "DE", label: "Germany" },
  { code: "DE-BER", label: "Berlin, Germany" },
  { code: "SG", label: "Singapore" },
  { code: "SG-SIN", label: "Singapore Office" },
  { code: "CA", label: "Canada" },
  { code: "CA-TOR", label: "Toronto, Canada" },
  { code: "AU", label: "Australia" },
  { code: "AU-SYD", label: "Sydney, Australia" },
  { code: "JP", label: "Japan" },
  { code: "JP-TYO", label: "Tokyo, Japan" },
  { code: "IE", label: "Ireland" },
  { code: "NL", label: "Netherlands" },
  { code: "FR", label: "France" },
];

const OPTION_BY_CODE = new Map(COMMON_REGION_OPTIONS.map((opt) => [opt.code, opt.label]));

let regionDisplayNames: Intl.DisplayNames | null = null;
function getRegionDisplayNames(): Intl.DisplayNames | null {
  if (regionDisplayNames) return regionDisplayNames;
  try {
    if (typeof Intl !== "undefined" && typeof Intl.DisplayNames === "function") {
      regionDisplayNames = new Intl.DisplayNames(["en"], { type: "region" });
      return regionDisplayNames;
    }
  } catch {
    return null;
  }
  return null;
}

/** Resolve a human-readable label for a validated ISO 3166-1 alpha-2 or <ISO2>-<OFFICE> code. */
export function formatRegionLabel(code: string): string {
  const upper = code.trim().toUpperCase();
  const known = OPTION_BY_CODE.get(upper);
  if (known) return known;

  const display = getRegionDisplayNames();
  if (upper.includes("-")) {
    const [country, office] = upper.split("-", 2);
    const countryName = display?.of(country) ?? country;
    return `${office} (${countryName})`;
  }
  return display?.of(upper) ?? upper;
}
