import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import ts from "typescript";

const FRONTEND_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const VIRTUAL_MODULES = {
  "virtual:next/headers": `
    export async function cookies() {
      const list = globalThis.__SSR_TEST_COOKIES__ ?? [];
      return {
        getAll: () => list,
        get: (name) => list.find((c) => c.name === name),
      };
    }
  `,
  "virtual:next/navigation": `
    export class NextRedirectError extends Error {
      constructor(url) {
        super("NEXT_REDIRECT:" + url);
        this.url = url;
        this.digest = "NEXT_REDIRECT;" + url;
      }
    }
    export class NextNotFoundError extends Error {
      constructor() {
        super("NEXT_NOT_FOUND");
        this.digest = "NEXT_HTTP_ERROR_FALLBACK;404";
      }
    }
    export function redirect(url) {
      throw new NextRedirectError(url);
    }
    export function notFound() {
      throw new NextNotFoundError();
    }
    export function useRouter() { return { push() {}, replace() {}, refresh() {} }; }
    export function usePathname() { return "/"; }
    export function useSearchParams() { return new URLSearchParams(); }
  `,
  "virtual:next/font/google": `
    export function IBM_Plex_Sans() { return { variable: "--font-body" }; }
    export function IBM_Plex_Mono() { return { variable: "--font-mono" }; }
  `,
  "virtual:next/link": `
    import React from "react";
    export default function Link({ href, children, ...rest }) {
      return React.createElement("a", { href, ...rest }, children);
    }
  `,
  "virtual:css": `export default {};`,
};

function resolveTsFile(basePath) {
  const candidates = [
    basePath,
    `${basePath}.ts`,
    `${basePath}.tsx`,
    `${basePath}.mts`,
    `${basePath}.mjs`,
    `${basePath}.js`,
    path.join(basePath, "index.ts"),
    path.join(basePath, "index.tsx"),
  ];
  for (const candidate of candidates) {
    if (fs.existsSync(candidate) && fs.statSync(candidate).isFile()) {
      return pathToFileURL(candidate).href;
    }
  }
  return null;
}

export async function resolve(specifier, context, nextResolve) {
  if (specifier === "next/headers") {
    return { url: "virtual:next/headers", shortCircuit: true };
  }
  if (specifier === "next/navigation") {
    return { url: "virtual:next/navigation", shortCircuit: true };
  }
  if (specifier === "next/font/google") {
    return { url: "virtual:next/font/google", shortCircuit: true };
  }
  if (specifier === "next/link") {
    return { url: "virtual:next/link", shortCircuit: true };
  }
  if (specifier.endsWith(".css")) {
    return { url: "virtual:css", shortCircuit: true };
  }
  if (specifier.startsWith("@/")) {
    const target = path.join(FRONTEND_ROOT, specifier.slice(2));
    const resolved = resolveTsFile(target);
    if (resolved) {
      return { url: resolved, shortCircuit: true };
    }
  }
  if ((specifier.startsWith("./") || specifier.startsWith("../")) && context.parentURL?.startsWith("file://")) {
    const parentDir = path.dirname(fileURLToPath(context.parentURL));
    const target = path.resolve(parentDir, specifier);
    const resolved = resolveTsFile(target);
    if (resolved) {
      return { url: resolved, shortCircuit: true };
    }
  }
  const effectiveContext =
    context.parentURL?.startsWith("virtual:")
      ? { ...context, parentURL: pathToFileURL(path.join(FRONTEND_ROOT, "package.json")).href }
      : context;
  return nextResolve(specifier, effectiveContext);
}

export async function load(url, context, nextLoad) {
  if (url in VIRTUAL_MODULES) {
    return {
      format: "module",
      source: VIRTUAL_MODULES[url],
      shortCircuit: true,
    };
  }
  if (url.startsWith("file://") && (url.endsWith(".ts") || url.endsWith(".tsx"))) {
    const filePath = fileURLToPath(url);
    const raw = fs.readFileSync(filePath, "utf8");
    const trimmed = raw.trimStart();
    if (trimmed.startsWith('"use client"') || trimmed.startsWith("'use client'")) {
      const baseName = path.basename(filePath, path.extname(filePath));
      const namedExports = [];
      for (const match of raw.matchAll(/export\s+(?:async\s+)?function\s+([A-Za-z0-9_]+)/g)) {
        namedExports.push(match[1]);
      }
      for (const match of raw.matchAll(/export\s+const\s+([A-Za-z0-9_]+)/g)) {
        namedExports.push(match[1]);
      }
      const uniqueNamed = Array.from(new Set(namedExports));
      const lines = [
        `export default function ${baseName}(props) { return { $$typeof: Symbol.for("react.transitional.element"), type: "${baseName}", props }; }`,
        ...uniqueNamed.map((n) => `export function ${n}(props) { return { $$typeof: Symbol.for("react.transitional.element"), type: "${n}", props }; }`),
      ];
      return {
        format: "module",
        source: lines.join("\n"),
        shortCircuit: true,
      };
    }
    const { outputText } = ts.transpileModule(raw, {
      fileName: filePath,
      compilerOptions: {
        module: ts.ModuleKind.ESNext,
        target: ts.ScriptTarget.ES2022,
        jsx: ts.JsxEmit.ReactJSX,
        esModuleInterop: true,
        moduleResolution: ts.ModuleResolutionKind.Bundler,
      },
    });
    return {
      format: "module",
      source: outputText,
      shortCircuit: true,
    };
  }
  return nextLoad(url, context);
}
