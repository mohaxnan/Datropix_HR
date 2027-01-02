# 2027-01-02, claude-backend, T-0209: company tasks and the tasks of an approval path

- Done: contract, migration 0179, services, routes, isolation and permission guards, tests (`crates/tasks/tests/company_tasks_db.rs`).
- The database tests run in CI only.

## HANDOFF
1. First CI run (joined in #1169): the api and the tests were never compiled before it. Then claude-qa checks the repair of q1168-1 to -3.
   Release: the worker before the api (q1168-5).
2. Then the screens: the list of tasks by module, the tasks of a path in the request designer, the coming tasks on a waiting request.
