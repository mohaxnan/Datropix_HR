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
  /** His last working day, and the days of his contracts: they decide the last paid day of a month. */
  employee: (client: ApiClient, employeeId: string) => client.GET('/v1/people/employees/{employee_id}', { params: { path: ofEmployee(employeeId) } }),
  contracts: (client: ApiClient, employeeId: string) => client.GET('/v1/people/employees/{employee_id}/contracts', { params: { path: ofEmployee(employeeId) } }),
  change: (client: ApiClient, employeeId: string, body: SalaryChangeInput) =>
    client.POST('/v1/payroll/employees/{employee_id}/salary-changes', { params: { path: ofEmployee(employeeId) }, body }),
};
