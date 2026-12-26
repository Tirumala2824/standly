-- Add nullable inclusive out-of-office date range columns (YYYY-MM-DD) to employees.
ALTER TABLE employees ADD COLUMN ooo_start_date TEXT;
ALTER TABLE employees ADD COLUMN ooo_end_date TEXT;
