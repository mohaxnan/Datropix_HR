//! The checklist of a task (spec 11 §3.1): the creator or the assignee edits it while the task is
//! open; each tick records who and when and is a timeline event. In CHECKLIST proof mode the last
//! tick closes the task (closed_as CHECKLIST).

use access::Caller;
use kernel::AppError;
use uuid::Uuid;

use crate::actions::close;
use crate::model::{
    Task, TaskChecklistInput, TaskChecklistTickInput, TaskClosure, TaskEventKind, TaskProofMode,
    TaskState,
};
use crate::store;
use crate::tasks::{CHECKLIST_MAX_ITEMS, CHECKLIST_TEXT_MAX};
use crate::{Tasks, field_error, forbidden, invalid, query_failed, required_text, state_changed};

/// Replaces the whole list (add, edit, reorder, remove); items sent with their `id` keep their tick.
pub async fn replace(
    module: &Tasks,
    caller: &Caller<'_>,
    id: Uuid,
    input: &TaskChecklistInput,
) -> Result<Task, AppError> {
    let mut problems = Vec::new();
    if input.items.len() > CHECKLIST_MAX_ITEMS {
        problems.push(field_error("items", "TOO_MANY"));
    }
    let texts: Vec<String> = input
        .items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            required_text(
                &item.text,
                &format!("items[{index}].text"),
                1,
                CHECKLIST_TEXT_MAX,
                &mut problems,
            )
        })
        .collect();
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let row = store::lock(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let (relation, _) = crate::reach::readable(&mut tx, caller, &row).await?;
    if !(relation.creator || relation.assignee) {
        return Err(forbidden());
    }
    if !row.state.is_open() {
        return Err(state_changed());
    }
    if row.proof_mode == TaskProofMode::Checklist && input.items.is_empty() {
        return Err(invalid("items", "REQUIRED"));
    }
    let existing: Vec<Uuid> = crate::tasks::checklist_items(&mut tx, id)
        .await?
        .into_iter()
        .map(|(item, ..)| item)
        .collect();
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let kept: Vec<Uuid> = input.items.iter().filter_map(|item| item.id).collect();
    if let Some(index) = input
        .items
        .iter()
        .position(|item| item.id.is_some_and(|item| !existing.contains(&item)))
    {
        return Err(invalid(&format!("items[{index}].id"), "NOT_FOUND"));
    }
    sqlx::query("DELETE FROM task_checklist_items WHERE tenant_id = $1 AND task_id = $2 AND NOT (id = ANY($3))")
        .bind(tenant)
        .bind(id)
        .bind(&kept)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("remove checklist items"))?;
    for (position, (item, text)) in input.items.iter().zip(texts).enumerate() {
        let position = i32::try_from(position).unwrap_or(i32::MAX);
        match item.id {
            Some(item_id) => {
                sqlx::query(
                    "UPDATE task_checklist_items SET position = $4, text = $5 \
                     WHERE tenant_id = $1 AND task_id = $2 AND id = $3",
                )
                .bind(tenant)
                .bind(id)
                .bind(item_id)
                .bind(position)
                .bind(&text)
                .execute(&mut *tx)
                .await
                .map_err(query_failed("update checklist item"))?;
            }
            None => {
                sqlx::query(
                    "INSERT INTO task_checklist_items (tenant_id, task_id, position, text) VALUES ($1, $2, $3, $4)",
                )
                .bind(tenant)
                .bind(id)
                .bind(position)
                .bind(&text)
                .execute(&mut *tx)
                .await
                .map_err(query_failed("insert checklist item"))?;
            }
        }
    }
    sqlx::query("UPDATE tasks SET version = version + 1 WHERE tenant_id = $1 AND id = $2")
        .bind(tenant)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("bump task version"))?;
    store::event(
        &mut tx,
        id,
        TaskEventKind::ChecklistChanged,
        Some(caller.principal.membership_id),
        None,
        Some(existing.len().to_string()),
        Some(input.items.len().to_string()),
        None,
    )
    .await?;
    tx.commit().await?;
    crate::tasks::get(module, caller, id).await
}

/// Ticks / unticks one item (assignee or creator). The last tick of a CHECKLIST task closes it.
pub async fn tick(
    module: &Tasks,
    caller: &Caller<'_>,
    id: Uuid,
    item_id: Uuid,
    input: &TaskChecklistTickInput,
) -> Result<Task, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let row = store::lock(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let (relation, _) = crate::reach::readable(&mut tx, caller, &row).await?;
    if !(relation.creator || relation.assignee) {
        return Err(forbidden());
    }
    if !row.state.is_open() {
        return Err(state_changed());
    }
    let me = caller.principal.membership_id;
    let changed = sqlx::query(
        "UPDATE task_checklist_items \
         SET done_at = CASE WHEN $4 THEN coalesce(done_at, now()) END, \
             done_by_membership_id = CASE WHEN $4 THEN coalesce(done_by_membership_id, $5) END \
         WHERE tenant_id = $1 AND task_id = $2 AND id = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(item_id)
    .bind(input.done)
    .bind(me)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("tick checklist item"))?
    .rows_affected();
    if changed == 0 {
        return Err(AppError::not_found());
    }
    sqlx::query("UPDATE tasks SET version = version + 1 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("bump task version"))?;
    let kind = if input.done {
        TaskEventKind::ChecklistTicked
    } else {
        TaskEventKind::ChecklistUnticked
    };
    store::event(
        &mut tx,
        id,
        kind,
        Some(me),
        None,
        None,
        Some(item_id.to_string()),
        None,
    )
    .await?;
    if input.done && row.proof_mode == TaskProofMode::Checklist {
        let items = crate::tasks::checklist_items(&mut tx, id).await?;
        if !items.is_empty() && items.iter().all(|(_, _, _, done_at, _)| done_at.is_some()) {
            close(
                &mut tx,
                id,
                TaskState::Done,
                TaskClosure::Checklist,
                Some(me),
                None,
                module.clock.now(),
            )
            .await?;
            store::event(
                &mut tx,
                id,
                TaskEventKind::Done,
                Some(me),
                None,
                None,
                Some("CHECKLIST".into()),
                None,
            )
            .await?;
            if let Some(creator) = row.creator_membership_id {
                store::notify(
                    &mut tx,
                    alerts::NotificationKind::TaskDone,
                    &row,
                    &[creator],
                    Some(me),
                    None,
                )
                .await?;
            }
        }
    }
    tx.commit().await?;
    crate::tasks::get(module, caller, id).await
}
