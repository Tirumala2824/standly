/**
 * ESLint rule: standly/require-icon-button-label
 * Fails when a <button> renders only an icon (<svg> or [data-icon]) without
 * a visible text label, aria-label, or aria-labelledby (WCAG 2.2 SC 4.1.2).
 */

function getAttribute(openingElement, name) {
  return (openingElement.attributes || []).find(
    (attr) => attr.type === "JSXAttribute" && attr.name && attr.name.name === name,
  );
}

function hasNonEmptyLabelAttr(openingElement) {
  for (const attrName of ["aria-label", "aria-labelledby"]) {
    const attr = getAttribute(openingElement, attrName);
    if (!attr || !attr.value) continue;
    if (attr.value.type === "Literal" && typeof attr.value.value === "string" && attr.value.value.trim().length > 0) {
      return true;
    }
    if (attr.value.type === "JSXExpressionContainer" && attr.value.expression.type !== "JSXEmptyExpression") {
      return true;
    }
  }
  return false;
}

function isIconElement(node) {
  if (!node || node.type !== "JSXElement") return false;
  const tag = node.openingElement?.name?.name;
  if (tag === "svg") return true;
  if (getAttribute(node.openingElement, "data-icon")) return true;
  return false;
}

function containsIcon(children) {
  for (const child of children || []) {
    if (child.type === "JSXElement") {
      if (isIconElement(child)) return true;
      if (containsIcon(child.children)) return true;
    } else if (child.type === "JSXExpressionContainer") {
      const expr = child.expression;
      if (expr?.type === "JSXElement" && (isIconElement(expr) || containsIcon(expr.children))) {
        return true;
      }
      if (expr?.type === "ConditionalExpression") {
        if (expr.consequent?.type === "JSXElement" && (isIconElement(expr.consequent) || containsIcon(expr.consequent.children))) {
          return true;
        }
        if (expr.alternate?.type === "JSXElement" && (isIconElement(expr.alternate) || containsIcon(expr.alternate.children))) {
          return true;
        }
      }
    }
  }
  return false;
}

function hasAccessibleTextChild(children) {
  for (const child of children || []) {
    if (child.type === "JSXText" && child.value.trim().length > 0) {
      return true;
    }
    if (child.type === "JSXExpressionContainer") {
      const expr = child.expression;
      if (!expr || expr.type === "JSXEmptyExpression") continue;
      if (expr.type === "Literal" && typeof expr.value === "string" && expr.value.trim().length > 0) {
        return true;
      }
      if (expr.type === "Identifier" || expr.type === "MemberExpression" || expr.type === "TemplateLiteral" || expr.type === "CallExpression") {
        return true;
      }
      if (expr.type === "ConditionalExpression") {
        const c = expr.consequent;
        const a = expr.alternate;
        if (
          (c?.type === "Literal" && typeof c.value === "string" && c.value.trim().length > 0) ||
          (a?.type === "Literal" && typeof a.value === "string" && a.value.trim().length > 0)
        ) {
          return true;
        }
      }
    }
    if (child.type === "JSXElement") {
      if (isIconElement(child)) continue;
      const ariaHidden = getAttribute(child.openingElement, "aria-hidden");
      if (ariaHidden?.value?.type === "Literal" && ariaHidden.value.value === "true") {
        continue;
      }
      if (hasAccessibleTextChild(child.children)) {
        return true;
      }
    }
  }
  return false;
}

const requireIconButtonLabelRule = {
  meta: {
    type: "problem",
    docs: {
      description: "Require icon-only buttons to have an accessible aria-label, aria-labelledby, or visible text label.",
    },
    schema: [],
    messages: {
      missingLabel:
        "Icon button must provide an accessible aria-label, aria-labelledby, or visible text label (WCAG 2.2 SC 4.1.2).",
    },
  },
  create(context) {
    return {
      JSXElement(node) {
        if (node.openingElement?.name?.name !== "button") return;
        if (!containsIcon(node.children)) return;
        if (hasNonEmptyLabelAttr(node.openingElement)) return;
        if (hasAccessibleTextChild(node.children)) return;
        context.report({
          node: node.openingElement,
          messageId: "missingLabel",
        });
      },
    };
  },
};

const plugin = {
  rules: {
    "require-icon-button-label": requireIconButtonLabelRule,
  },
};

export default plugin;
