import type { ApiClient, Schemas } from '@datropix/api-client';

export type Salary = Schemas['EmployeeSalary'];
export type SalaryChange = Schemas['EmployeeSalaryChange'];
export type SalaryChangeInput = Schemas['EmployeeSalaryChangeInput'];
export type LaterSalary = Schemas['LaterSalary'];
export type SalaryPreview = Schemas['EmployeeSalaryChangePreview'];
/** What a change is; nobody has to say it. */
export type SalaryChangeKind = Schemas['SalaryChangeKind'];
export type PastNotPaid = Schemas['PastNotPaid'];
export type RecordedDifference = Schemas['RecordedSalaryDifference'];

const ofEmployee = (employeeId: string) => ({ employee_id: employeeId });

export const salaryApi = {
  /** What is paid to him on a day, and what is recorded for later. */
  on: (client: ApiClient, employeeId: string, day: string) =>
    client.GET('/v1/payroll/employees/{employee_id}/salary', { params: { path: ofEmployee(employeeId), query: { on: day } } }),
  /** What a change would owe for the months that are closed; nothing is stored. */
  preview: (client: ApiClient, employeeId: string, body: SalaryChangeInput) =>
    client.POST('/v1/payroll/employees/{employee_id}/salary-changes/preview', { params: { path: ofEmployee(employeeId) }, body }),
  change: (client: ApiClient, employeeId: string, body: SalaryChangeInput) =>
    client.POST('/v1/payroll/employees/{employee_id}/salary-changes', { params: { path: ofEmployee(employeeId) }, body }),
};
