// The parts of the payroll words (`payrollWords` in vite.config.ts; which words are in which part: table.ts).
declare module '*/payroll.json?words=base' {
  const words: import('./table').Words;
  export default words;
}
declare module '*/payroll.json?words=work' {
  const words: import('./table').Words;
  export default words;
}
declare module '*/payroll.json?words=run' {
  const words: import('./table').Words;
  export default words;
}
declare module '*/payroll.json?words=settings' {
  const words: import('./table').Words;
  export default words;
}
