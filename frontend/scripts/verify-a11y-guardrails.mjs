/**
 * Static WCAG 2.2 accessibility & reduced-motion guardrail verifier.
 * Fails CI if:
 *   1. Any semantic .tag::before dot token falls below 3.0:1 contrast on --raised or --surface.
 *   2. .callout-warn is missing or fails >= 4.5:1 text contrast or >= 3.0:1 border contrast.
 *   3. Any callout-* class referenced in TSX has no CSS rule in globals.css or product.css.
 *   4. Any non-hidden form control or icon-only <button> lacks an accessible name.
 *   5. Reduced-motion delay resets or prefers-reduced-motion voice guards regress.
 */
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const FRONTEND_DIR = path.resolve(__dirname, "..");
const GLOBALS_CSS_PATH = path.join(FRONTEND_DIR, "app", "globals.css");
const PRODUCT_CSS_PATH = path.join(FRONTEND_DIR, "app", "product.css");

function parseColor(raw) {
  const value = raw.trim();
  const hex = value.match(/^#([0-9a-f]{3}|[0-9a-f]{6})$/i);
  if (hex) {
    let h = hex[1];
    if (h.length === 3) h = h.split("").map((c) => c + c).join("");
    return [
      parseInt(h.slice(0, 2), 16),
      parseInt(h.slice(2, 4), 16),
      parseInt(h.slice(4, 6), 16),
      1,
    ];
  }
  const rgba = value.match(/^rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)(?:\s*,\s*([\d.]+))?\s*\)$/i);
  if (rgba) {
    return [
      Number(rgba[1]),
      Number(rgba[2]),
      Number(rgba[3]),
      rgba[4] === undefined ? 1 : Number(rgba[4]),
    ];
  }
  return null;
}

function composite(fg, bg) {
  const a = fg[3];
  return [
    fg[0] * a + bg[0] * (1 - a),
    fg[1] * a + bg[1] * (1 - a),
    fg[2] * a + bg[2] * (1 - a),
    1,
  ];
}

function luminance([r, g, b]) {
  const lin = [r, g, b].map((c) => {
    const s = c / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
}

function contrastRatio(c1, c2) {
  const l1 = luminance(c1);
  const l2 = luminance(c2);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

function extractRootTokens(css) {
  const rootMatch = css.match(/:root\s*\{([\s\S]*?)\}/);
  assert.ok(rootMatch, "Expected :root block in globals.css");
  const tokens = new Map();
  const re = /(--[a-z0-9-]+)\s*:\s*([^;]+);/gi;
  let m;
  while ((m = re.exec(rootMatch[1]))) {
    tokens.set(m[1], m[2].trim());
  }
  return tokens;
}

function resolveColorToken(value, tokens) {
  const varMatch = value.match(/var\(\s*(--[a-z0-9-]+)(?:\s*,\s*([^)]+))?\s*\)/i);
  if (varMatch) {
    const tokenVal = tokens.get(varMatch[1]) ?? varMatch[2];
    assert.ok(tokenVal, `Undefined CSS custom property ${varMatch[1]}`);
    return resolveColorToken(tokenVal, tokens);
  }
  const parsed = parseColor(value);
  assert.ok(parsed, `Could not parse color "${value}"`);
  return parsed;
}

function walkTsx(dir) {
  const out = [];
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walkTsx(full));
    else if (entry.name.endsWith(".tsx")) out.push(full);
  }
  return out;
}

function verifyTokensAndCallouts(globalsCss, productCss) {
  const tokens = extractRootTokens(globalsCss);
  const raised = resolveColorToken("var(--raised)", tokens);
  const surface = resolveColorToken("var(--surface)", tokens);
  const bg = resolveColorToken("var(--bg)", tokens);

  // 1. Verify .tag::before semantic dot tokens >= 3.0:1 on both --raised and --surface
  for (const tone of ["neg", "warn", "pos", "quiet"]) {
    const ruleRe = new RegExp(`\\.tag\\[data-tone="${tone}"\\]::before\\s*\\{([^}]*)\\}`);
    const ruleMatch = globalsCss.match(ruleRe);
    assert.ok(ruleMatch, `Missing .tag[data-tone="${tone}"]::before rule in globals.css`);
    const bgMatch = ruleMatch[1].match(/background\s*:\s*([^;]+);/);
    assert.ok(bgMatch, `Missing background declaration for .tag[data-tone="${tone}"]::before`);
    const dotColor = resolveColorToken(bgMatch[1].trim(), tokens);
    const onRaised = contrastRatio(dotColor, raised);
    const onSurface = contrastRatio(dotColor, surface);
    assert.ok(
      onRaised >= 3.0,
      `.tag[data-tone="${tone}"]::before (${bgMatch[1].trim()}) contrast on --raised is ${onRaised.toFixed(2)}:1 (< 3.0:1)`,
    );
    assert.ok(
      onSurface >= 3.0,
      `.tag[data-tone="${tone}"]::before (${bgMatch[1].trim()}) contrast on --surface is ${onSurface.toFixed(2)}:1 (< 3.0:1)`,
    );
  }
  console.log("  PASS .tag::before semantic dots >= 3.0:1 on --raised and --surface");

  // 2. Verify .callout-warn is defined and meets >= 4.5:1 text & >= 3.0:1 border contrast
  const calloutWarnMatch = globalsCss.match(/\.callout-warn\s*\{([^}]*)\}/);
  assert.ok(calloutWarnMatch, "Missing .callout-warn rule in globals.css");
  const warnBody = calloutWarnMatch[1];
  const warnBgMatch = warnBody.match(/background\s*:\s*([^;]+);/);
  const warnColorMatch = warnBody.match(/(?:^|[\s;])color\s*:\s*([^;]+);/);
  const warnBorderMatch = warnBody.match(
    /(?:^|[\s;])border(?:-(?:top|right|bottom|left))?(?:-color)?\s*:\s*(?:[^;]*\s+)?(var\([^)]+\)|#[0-9a-f]{3,6}|rgba?\([^)]+\))\s*;/i,
  );

  assert.ok(warnBgMatch, ".callout-warn must declare background");
  assert.ok(warnColorMatch, ".callout-warn must declare text color");
  assert.ok(warnBorderMatch, ".callout-warn must declare a visible accent border color");

  const warnWashRaw = resolveColorToken(warnBgMatch[1].trim(), tokens);
  const warnText = resolveColorToken(warnColorMatch[1].trim(), tokens);
  const warnBorder = resolveColorToken(warnBorderMatch[1].trim(), tokens);

  const washOnSurface = composite(warnWashRaw, surface);
  const washOnBg = composite(warnWashRaw, bg);

  const textOnSurfaceWash = contrastRatio(warnText, washOnSurface);
  const textOnBgWash = contrastRatio(warnText, washOnBg);
  assert.ok(
    textOnSurfaceWash >= 4.5 && textOnBgWash >= 4.5,
    `.callout-warn text contrast too low (surface wash: ${textOnSurfaceWash.toFixed(2)}:1, bg wash: ${textOnBgWash.toFixed(2)}:1, required >= 4.5:1)`,
  );

  const borderOnSurface = contrastRatio(warnBorder, surface);
  const borderOnBg = contrastRatio(warnBorder, bg);
  const borderOnWash = contrastRatio(warnBorder, washOnSurface);
  assert.ok(
    borderOnSurface >= 3.0 && borderOnBg >= 3.0 && borderOnWash >= 3.0,
    `.callout-warn border contrast too low (surface: ${borderOnSurface.toFixed(2)}:1, bg: ${borderOnBg.toFixed(2)}:1, wash: ${borderOnWash.toFixed(2)}:1, required >= 3.0:1)`,
  );
  console.log(
    `  PASS .callout-warn contrast (text ${textOnSurfaceWash.toFixed(2)}:1, border ${borderOnSurface.toFixed(2)}:1)`,
  );

  // 3. Verify every callout-* class referenced in TSX is defined in CSS
  const allCss = `${globalsCss}\n${productCss}`;
  const definedCallouts = new Set();
  for (const m of allCss.matchAll(/\.(callout-[a-z0-9-]+)\b/g)) {
    definedCallouts.add(m[1]);
  }
  const tsxFiles = [
    ...walkTsx(path.join(FRONTEND_DIR, "app")),
    ...walkTsx(path.join(FRONTEND_DIR, "components")),
  ];
  const missingCallouts = [];
  for (const file of tsxFiles) {
    const src = fs.readFileSync(file, "utf8");
    for (const m of src.matchAll(/\b(callout-[a-z0-9-]+)\b/g)) {
      if (!definedCallouts.has(m[1])) {
        missingCallouts.push(`${path.relative(FRONTEND_DIR, file)}: .${m[1]}`);
      }
    }
  }
  assert.deepEqual(missingCallouts, [], `Undefined callout classes found: ${missingCallouts.join(", ")}`);
  console.log("  PASS all referenced callout-* classes are defined in CSS");
}

function readJsxOpeningTag(src, startIdx) {
  let i = startIdx;
  let braceDepth = 0;
  let quote = null;
  while (i < src.length) {
    const ch = src[i];
    if (quote) {
      if (ch === "\\" && i + 1 < src.length) {
        i += 2;
        continue;
      }
      if (ch === quote) quote = null;
      i += 1;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") {
      quote = ch;
    } else if (ch === "{") {
      braceDepth += 1;
    } else if (ch === "}") {
      braceDepth = Math.max(0, braceDepth - 1);
    } else if (ch === ">" && braceDepth === 0) {
      return src.slice(startIdx, i + 1);
    }
    i += 1;
  }
  return src.slice(startIdx, Math.min(src.length, startIdx + 300));
}

function verifyLabelsAndButtons() {
  const tsxFiles = [
    ...walkTsx(path.join(FRONTEND_DIR, "app")),
    ...walkTsx(path.join(FRONTEND_DIR, "components")),
  ];
  const unlabelledControls = [];
  const unlabelledIconButtons = [];

  for (const file of tsxFiles) {
    const src = fs.readFileSync(file, "utf8");
    const rel = path.relative(FRONTEND_DIR, file);

    // Check form controls: <input>, <select>, <textarea>
    for (const m of src.matchAll(/<(input|select|textarea)\b/g)) {
      const tag = readJsxOpeningTag(src, m.index);
      if (/type\s*=\s*["']hidden["']/.test(tag)) continue;
      if (/\baria-label\s*=|\baria-labelledby\s*=/.test(tag)) continue;

      // Wrapped in <label>...</label>?
      const before = src.slice(Math.max(0, m.index - 500), m.index);
      const lastOpenLabel = before.lastIndexOf("<label");
      const lastCloseLabel = before.lastIndexOf("</label>");
      if (lastOpenLabel > lastCloseLabel) continue;

      // Associated via id + <label htmlFor=...> in the same file?
      const idMatch = tag.match(/\bid\s*=\s*(?:"([^"]+)"|'([^']+)'|\{`([^`]+)`\})/);
      if (idMatch) {
        const idVal = idMatch[1] ?? idMatch[2] ?? idMatch[3];
        if (idVal && src.includes(`htmlFor=`) && src.includes(idVal.split("${")[0])) {
          continue;
        }
      }

      const line = src.slice(0, m.index).split("\n").length;
      unlabelledControls.push(`${rel}:${line} <${m[1]}>`);
    }

    // Check icon-only <button> elements containing <svg>
    for (const m of src.matchAll(/<button\b/g)) {
      const openTag = readJsxOpeningTag(src, m.index);
      const closeIdx = src.indexOf("</button>", m.index + openTag.length);
      if (closeIdx === -1) continue;
      const inner = src.slice(m.index + openTag.length, closeIdx);
      if (!/<svg\b/.test(inner)) continue;

      const hasAria = /\baria-label\s*=|\baria-labelledby\s*=/.test(openTag);
      const hasSrOnly = /sr-only/.test(inner);
      const visibleText = inner
        .replace(/<svg\b[\s\S]*?<\/svg>/g, "")
        .replace(/<[^>]+>/g, " ")
        .replace(/\{[^}]*\}/g, " ")
        .trim();
      if (!hasAria && !hasSrOnly && visibleText.length === 0) {
        const line = src.slice(0, m.index).split("\n").length;
        unlabelledIconButtons.push(`${rel}:${line}`);
      }
    }
  }

  assert.deepEqual(
    unlabelledControls,
    [],
    `Unlabelled form controls found: ${unlabelledControls.join(", ")}`,
  );
  assert.deepEqual(
    unlabelledIconButtons,
    [],
    `Unlabelled icon-only buttons found: ${unlabelledIconButtons.join(", ")}`,
  );
  console.log("  PASS all form controls and icon-only buttons have accessible labels");
}

function verifyReducedMotion(globalsCss) {
  const rmMatch = globalsCss.match(/@media\s*\(\s*prefers-reduced-motion\s*:\s*reduce\s*\)\s*\{([\s\S]*?\n)\}/);
  assert.ok(rmMatch, "Missing @media (prefers-reduced-motion: reduce) block in globals.css");
  const block = rmMatch[1];
  assert.match(block, /animation-duration\s*:\s*1ms\s*!important/, "Missing animation-duration reset");
  assert.match(block, /animation-delay\s*:\s*0m?s\s*!important/, "Missing animation-delay: 0ms !important reset");
  assert.match(block, /transition-duration\s*:\s*1ms\s*!important/, "Missing transition-duration reset");
  assert.match(block, /transition-delay\s*:\s*0m?s\s*!important/, "Missing transition-delay: 0ms !important reset");

  const voiceTs = fs.readFileSync(path.join(FRONTEND_DIR, "lib", "voice.ts"), "utf8");
  assert.match(
    voiceTs,
    /prefers-reduced-motion:\s*reduce/,
    "frontend/lib/voice.ts must check prefers-reduced-motion: reduce in startAudioLevelMeter",
  );

  const voiceDeckTsx = fs.readFileSync(path.join(FRONTEND_DIR, "components", "VoiceDeck.tsx"), "utf8");
  assert.match(
    voiceDeckTsx,
    /prefers-reduced-motion:\s*reduce/,
    "frontend/components/VoiceDeck.tsx must check prefers-reduced-motion: reduce",
  );
  console.log("  PASS reduced-motion CSS delay resets and voice/VoiceDeck guards");
}

function run() {
  console.log("\nVerifying semantic token contrast and accessibility guardrails...");
  const globalsCss = fs.readFileSync(GLOBALS_CSS_PATH, "utf8");
  const productCss = fs.existsSync(PRODUCT_CSS_PATH) ? fs.readFileSync(PRODUCT_CSS_PATH, "utf8") : "";

  verifyTokensAndCallouts(globalsCss, productCss);
  verifyLabelsAndButtons();
  verifyReducedMotion(globalsCss);

  console.log("\nALL ACCESSIBILITY GUARDRAIL CHECKS PASSED.\n");
}

run();
