-- Link standup participant records (employees) to login accounts (auth_accounts).
-- Nullable 1-to-1 link: each employee links to at most one account, and each account to at most one employee.

ALTER TABLE employees ADD COLUMN account_id TEXT REFERENCES auth_accounts(id) ON DELETE SET NULL;

CREATE UNIQUE INDEX IF NOT EXISTS idx_employees_account_id
    ON employees(account_id)
    WHERE account_id IS NOT NULL;

-- Backfill unambiguous exact case-insensitive name matches without overwriting existing links or conflicts.
UPDATE employees
SET account_id = (
    SELECT a.id
    FROM auth_accounts a
    WHERE lower(trim(a.name)) = lower(trim(employees.name))
      AND (SELECT COUNT(*) FROM auth_accounts a2 WHERE lower(trim(a2.name)) = lower(trim(employees.name))) = 1
      AND (SELECT COUNT(*) FROM employees e2 WHERE lower(trim(e2.name)) = lower(trim(employees.name))) = 1
      AND NOT EXISTS (SELECT 1 FROM employees e3 WHERE e3.account_id = a.id)
)
WHERE account_id IS NULL
  AND EXISTS (
    SELECT 1
    FROM auth_accounts a
    WHERE lower(trim(a.name)) = lower(trim(employees.name))
      AND (SELECT COUNT(*) FROM auth_accounts a2 WHERE lower(trim(a2.name)) = lower(trim(employees.name))) = 1
      AND (SELECT COUNT(*) FROM employees e2 WHERE lower(trim(e2.name)) = lower(trim(employees.name))) = 1
      AND NOT EXISTS (SELECT 1 FROM employees e3 WHERE e3.account_id = a.id)
  );
