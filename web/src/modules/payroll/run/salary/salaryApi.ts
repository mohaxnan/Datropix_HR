import type { ApiClient, Schemas } from '@datropix/api-client';

export type Salary = Schemas['EmployeeSalary'];
export type SalaryChange = Schemas['EmployeeSalaryChange'];
export type SalaryChangeInput = Schemas['EmployeeSalaryChangeInput'];
export type LaterSalary = Schemas['LaterSalary'];

const ofEmployee = (employeeId: string) => ({ employee_id: employeeId });

export const salaryApi = {
  /** What is paid to him on a day, and what is recorded for later. */
  on: (client: ApiClient, employeeId: string, day: string) =>
    client.GET('/v1/payroll/employees/{employee_id}/salary', { params: { path: ofEmployee(employeeId), query: { on: day } } }),
  change: (client: ApiClient, employeeId: string, body: SalaryChangeInput) =>
    client.POST('/v1/payroll/employees/{employee_id}/salary-changes', { params: { path: ofEmployee(employeeId) }, body }),
};
