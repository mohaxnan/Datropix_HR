// The six SYNTHETIC demo users (T-0132; usernames = backend/bins/api/src/demo.rs DEMO_USERS). One list for
// keycloak-setup.mjs (creates them) and keycloak-realm-upgrade.mjs (re-creates them with their ids, T-0162).
// `key` names the printed `<key>_sub=` line (a psql variable of seed.sql); `password` names the .env variable.
// E-mail = `<username>@demo.example.test` (seed.sql links the app user by it).
export const DEMO_USERS = [
  { key: 'admin', username: 'tenant.admin', firstName: 'مالك', password: 'DEMO_TENANT_ADMIN_PASSWORD' },
  { key: 'employee', username: 'employee.demo', firstName: 'موظف', password: 'DEMO_EMPLOYEE_PASSWORD' },
  { key: 'hr', username: 'hr.demo', firstName: 'موارد بشرية', password: 'DEMO_HR_PASSWORD' },
  { key: 'payroll', username: 'payroll.demo', firstName: 'رواتب', password: 'DEMO_PAYROLL_PASSWORD' },
  { key: 'manager', username: 'manager.demo', firstName: 'مدير مباشر', password: 'DEMO_MANAGER_PASSWORD' },
  { key: 'employee2', username: 'employee2.demo', firstName: 'موظف ثان', password: 'DEMO_EMPLOYEE2_PASSWORD' },
];

export const DEMO_LAST_NAME = 'تجريبي';
export const demoEmail = (username) => `${username}@demo.example.test`;
