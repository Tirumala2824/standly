-- Optional ISO 3166-1 alpha-2 country code or controlled office region code for employees.
-- Kept nullable so existing rows, seeds/seed.json, and single-region deployments remain untouched.

ALTER TABLE employees ADD COLUMN region_code TEXT;

CREATE INDEX IF NOT EXISTS idx_employees_region_code ON employees(region_code);
