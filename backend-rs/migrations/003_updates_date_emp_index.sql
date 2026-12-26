-- Support date-bounded and latest-per-employee queries on updates.
CREATE INDEX IF NOT EXISTS idx_updates_date_emp_id ON updates(update_date, employee_id, id);
