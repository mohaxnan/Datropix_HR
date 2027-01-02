# Groups list and work patterns: what the server has to send (T-0240, T-0260, T-0255)

From claude-web, 2027-01-02. Read in `contracts/openapi.yaml`, `backend/crates/people/src/groups` and `backend/crates/attendance`; nothing was run.

| # | On the page | What is sent today | What is needed |
|---|---|---|---|
| 1 | Where each group is used, in the list | nothing in `GroupSummary`; one `GET /v1/people/groups/{id}/uses` per group. The page reads them for the first 30 groups and asks for the others on a press | the count per kind of use in `GroupSummary` |
| 2 | The state of a group | no state at all; a group exists or is deleted. The page shows no state | active / archived on the group (T-0260 S2), in the list and as a filter |
| 3 | Find a group by one of its members | no search parameter; the page finds by group, description and managers in what the list holds, and its search field promises no more than that | `q` on `GET /v1/people/groups` that also looks at the members of today |
| 3b | Add a member from the card | only the save of the whole group; the button opens the group at its people | a call that adds one person to a group, with the version |
| 4 | Order and pages | always by Arabic name, all at once. The page orders by name or members itself | `sort`, `limit`, `cursor` and a total, once a company has hundreds of groups |
| 5 | Check-in without a latest time (`check_in_closes_after` null, patterns from before T-0144) | null is read, but a save with null stores 240 (`patterns.rs`, `normalize`), also when the pattern is only made the default | keep null on an update of a pattern that has it, or say that it may not be kept. The editor now says "left empty, 240 minutes are saved" |
| 6 | A save that leaves a field out | on a full PUT a missing optional field means "the default", so an older client deletes what it does not know (this is how `extra_manager_ids`, `flexible_start_minutes` and `check_out_opens_before` were lost) | for a new optional field of a full PUT: required in the contract, or "left out = unchanged" as `work_location_id` of an employee has it |
