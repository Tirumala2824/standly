import nextCoreWebVitals from "eslint-config-next/core-web-vitals";
import standlyPlugin from "./eslint-rules/require-icon-button-label.mjs";

const eslintConfig = [
  ...nextCoreWebVitals,
  {
    plugins: {
      standly: standlyPlugin,
    },
    rules: {
      "standly/require-icon-button-label": "error",
    },
  },
  {
    ignores: [".next/**", "out/**", "build/**", "next-env.d.ts", "node_modules/**"],
  },
];

export default eslintConfig;
