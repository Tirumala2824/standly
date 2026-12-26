/**
 * Zero-dependency style and runtime-dependency guardrail for Standly/Verdo frontend.
 *
 * Blocks:
 *  1. Prohibited CSS declarations (`box-shadow` and `gradient(`) in frontend/app/*.css.
 *  2. Unapproved runtime dependencies in frontend/package.json (only next, react, react-dom).
 *  3. Any lingering `@standly/voice` reference in frontend/next.config.mjs.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const frontendDir = path.resolve(__dirname, "..");

const APPROVED_RUNTIME_DEPS = new Set(["next", "react", "react-dom"]);
const PROHIBITED_CSS_PATTERNS = [
  { name: "box-shadow", regex: /\bbox-shadow\s*:/gi },
  { name: "gradient(", regex: /\b[a-z-]*gradient\s*\(/gi },
];

function stripCssCommentsPreserveLines(css) {
  return css.replace(/\/\*[\s\S]*?\*\//g, (match) => match.replace(/[^\n]/g, " "));
}

function collectCssFiles(dir) {
  const results = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      results.push(...collectCssFiles(full));
    } else if (entry.isFile() && entry.name.endsWith(".css")) {
      results.push(full);
    }
  }
  return results.sort();
}

function checkCssFiles(cssFiles) {
  const violations = [];
  for (const filePath of cssFiles) {
    const relPath = path.relative(frontendDir, filePath);
    const raw = fs.readFileSync(filePath, "utf8");
    const cleaned = stripCssCommentsPreserveLines(raw);
    const lines = cleaned.split("\n");

    for (let i = 0; i < lines.length; i += 1) {
      const line = lines[i];
      for (const rule of PROHIBITED_CSS_PATTERNS) {
        rule.regex.lastIndex = 0;
        if (rule.regex.test(line)) {
          violations.push(`${relPath}:${i + 1}: prohibited CSS rule "${rule.name}" -> ${line.trim()}`);
        }
      }
    }
  }
  return violations;
}

function checkPackageJson(pkgPath) {
  const violations = [];
  const pkg = JSON.parse(fs.readFileSync(pkgPath, "utf8"));
  const deps = Object.keys(pkg.dependencies ?? {});

  for (const dep of deps) {
    if (!APPROVED_RUNTIME_DEPS.has(dep)) {
      violations.push(
        `package.json: unapproved runtime dependency "${dep}" (allowed: ${[...APPROVED_RUNTIME_DEPS].join(", ")})`,
      );
    }
  }
  for (const required of APPROVED_RUNTIME_DEPS) {
    if (!deps.includes(required)) {
      violations.push(`package.json: missing required runtime dependency "${required}"`);
    }
  }
  return violations;
}

function checkNextConfig(configPath) {
  const violations = [];
  if (!fs.existsSync(configPath)) return violations;
  const content = fs.readFileSync(configPath, "utf8");
  const lines = content.split("\n");
  for (let i = 0; i < lines.length; i += 1) {
    if (lines[i].includes("@standly/voice")) {
      violations.push(`next.config.mjs:${i + 1}: prohibited "@standly/voice" reference -> ${lines[i].trim()}`);
    }
  }
  return violations;
}

const cssFiles = collectCssFiles(path.join(frontendDir, "app"));
const violations = [
  ...checkCssFiles(cssFiles),
  ...checkPackageJson(path.join(frontendDir, "package.json")),
  ...checkNextConfig(path.join(frontendDir, "next.config.mjs")),
];

if (violations.length > 0) {
  console.error("Style and dependency guardrail check FAILED:");
  for (const v of violations) {
    console.error(`  - ${v}`);
  }
  process.exit(1);
}

console.log(
  `Style and dependency guardrail check PASSED (${cssFiles.length} CSS files, ${APPROVED_RUNTIME_DEPS.size} approved runtime dependencies).`,
);
