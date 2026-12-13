//! Comments on a task (spec 11 §3.1): any reader of the task comments; @mentions of people who can
//! read the task get TASK_MENTION (never the text). The author edits his own comment within 15
//! minutes and deletes it (its text is erased, a placeholder stays). The text is never logged.

use access::Caller;
use chrono::{DateTime, Utc};
use kernel::{AppError, PageInfo, PageRequest, Timestamp};
use sqlx::Row;
use uuid::Uuid;

use crate::model::{TaskComment, TaskCommentInput, TaskCommentPage, TaskCommentUpdateInput};
use crate::store::{self, Refs};
use crate::{Tasks, conflict, field_error, forbidden, invalid, query_failed, required_text};

const BODY_MAX: usize = 2000;
const MENTIONS_MAX: usize = 20;
const EDIT_MINUTES: i64 = 15;

type CommentRow = (
    Uuid,
    Uuid,
    Option<String>,
    Vec<Uuid>,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
);

fn to_comment(row: &CommentRow, refs: &Refs, me: Uuid) -> TaskComment {
    let (id, author, body, mentions, created_at, edited_at, deleted_at) = row;
    TaskComment {
        id: *id,
        author: refs
            .member(Some(*author))
            .unwrap_or(crate::model::TaskMember {
                membership_id: *author,
                employee: None,
            }),
        body: body.clone(),
        mentions: mentions.clone(),
        created_at: Timestamp::from_datetime(*created_at),
        edited_at: edited_at.map(Timestamp::from_datetime),
        deleted: deleted_at.is_some(),
        own: *author == me,
    }
}

async fn load_comment(
    tx: &mut db::TenantTx,
    task_id: Uuid,
    comment_id: Uuid,
) -> Result<Option<CommentRow>, AppError> {
    sqlx::query_as(
        "SELECT id, author_membership_id, body, mentions, created_at, edited_at, deleted_at FROM task_comments \
         WHERE tenant_id = $1 AND task_id = $2 AND id = $3 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(task_id)
    .bind(comment_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("load task comment"))
}

async fn reader_tx(
    module: &Tasks,
    caller: &Caller<'_>,
    task_id: Uuid,
) -> Result<(db::TenantTx, store::TaskRow), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::gate(&mut tx, caller).await?;
    let row = store::load(&mut tx, task_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    crate::reach::readable(&mut tx, caller, &row).await?;
    Ok((tx, row))
}

fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let at = DateTime::from_timestamp_micros(micros.parse().map_err(|_| bad())?).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

/// Comments of a task, oldest first (readers of the task).
pub async fn list(
    module: &Tasks,
    caller: &Caller<'_>,
    task_id: Uuid,
    page: &PageRequest,
) -> Result<TaskCommentPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let (mut tx, _) = reader_tx(module, caller, task_id).await?;
    let (after_at, after_id) = after.unzip();
    let mut rows: Vec<CommentRow> = sqlx::query_as(
        "SELECT id, author_membership_id, body, mentions, created_at, edited_at, deleted_at FROM task_comments \
         WHERE tenant_id = $1 AND task_id = $2 AND ($3::timestamptz IS NULL OR (created_at, id) > ($3, $4)) \
         ORDER BY created_at, id LIMIT $5",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(task_id)
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list task comments"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = rows.len() > limit;
    rows.truncate(limit);
    let authors: Vec<Uuid> = rows.iter().map(|row| row.1).collect();
    let refs = Refs::load(&mut tx, &authors, &[], &[]).await?;
    tx.commit().await?;
    let me = caller.principal.membership_id;
    let items = rows.iter().map(|row| to_comment(row, &refs, me)).collect();
    let page = match (more, rows.last()) {
        (true, Some(last)) => {
            PageInfo::more(format!("{}_{}", last.4.timestamp_micros(), last.0.simple()))
                .map_err(|_| AppError::internal())?
        }
        _ => PageInfo::last(),
    };
    Ok(TaskCommentPage { items, page })
}

fn check_body(body: &str) -> Result<String, AppError> {
    let mut problems = Vec::new();
    let body = required_text(body, "body", 1, BODY_MAX, &mut problems);
    if problems.is_empty() {
        Ok(body)
    } else {
        Err(AppError::validation(problems))
    }
}

/// A new comment by any reader. Mentioned members who can read the task are told (TASK_MENTION).
pub async fn add(
    module: &Tasks,
    caller: &Caller<'_>,
    task_id: Uuid,
    input: &TaskCommentInput,
) -> Result<TaskComment, AppError> {
    let body = check_body(&input.body)?;
    let mut mentions = input.mentions.clone();
    mentions.sort_unstable();
    mentions.dedup();
    if mentions.len() > MENTIONS_MAX {
        return Err(AppError::validation(vec![field_error(
            "mentions", "TOO_MANY",
        )]));
    }
    let (mut tx, row) = reader_tx(module, caller, task_id).await?;
    for (index, member) in mentions.iter().enumerate() {
        if !access::pools::is_active_member(&mut tx, *member).await? {
            return Err(invalid(&format!("mentions[{index}]"), "NOT_FOUND"));
        }
    }
    let inserted = sqlx::query(
        "INSERT INTO task_comments (tenant_id, task_id, author_membership_id, body, mentions) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id, created_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(task_id)
    .bind(caller.principal.membership_id)
    .bind(&body)
    .bind(&mentions)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert task comment"))?;
    let id: Uuid = inserted
        .try_get("id")
        .map_err(query_failed("read comment id"))?;
    let created_at: DateTime<Utc> = inserted
        .try_get("created_at")
        .map_err(query_failed("read comment time"))?;
    // Only people who can read the task hear of the mention (no hint the task exists otherwise).
    let holders = if mentions.is_empty() {
        Vec::new()
    } else {
        access::permission_holders(&mut tx, crate::TASK_READ).await?
    };
    let mut readers = Vec::new();
    for member in &mentions {
        if mention_can_read(&mut tx, &holders, &row, *member).await? {
            readers.push(*member);
        }
    }
    store::notify(
        &mut tx,
        alerts::NotificationKind::TaskMention,
        &row,
        &readers,
        Some(caller.principal.membership_id),
        Some(id.simple().to_string()),
    )
    .await?;
    let refs = Refs::load(&mut tx, &[caller.principal.membership_id], &[], &[]).await?;
    tx.commit().await?;
    Ok(to_comment(
        &(
            id,
            caller.principal.membership_id,
            Some(body),
            mentions,
            created_at,
            None,
            None,
        ),
        &refs,
        caller.principal.membership_id,
    ))
}

/// Whether `member` may read `row`: its assignee, creator, a member of its pool role, or someone
/// whose `tasks.task.read` covers its subject.
async fn mention_can_read(
    tx: &mut db::TenantTx,
    readers: &[(access::Principal, access::Grants)],
    row: &store::TaskRow,
    member: Uuid,
) -> Result<bool, AppError> {
    if row.assignee_membership_id == Some(member) || row.creator_membership_id == Some(member) {
        return Ok(true);
    }
    if let Some(role) = row.pool_role_id
        && access::pools::roles_of(tx, member).await?.contains(&role)
    {
        return Ok(true);
    }
    let Some((principal, grants)) = readers.iter().find(|(p, _)| p.membership_id == member) else {
        return Ok(false);
    };
    let Some(employee) = row.subject_employee_id else {
        return Ok(grants.has_all());
    };
    let Some(subject) = people::directory::subject_of_employee(tx, employee).await? else {
        return Ok(false);
    };
    Ok(grants.covers(principal, &access::Target::Subject(subject)))
}

/// The author edits his own comment within 15 minutes (409 EDIT_WINDOW_PASSED).
pub async fn edit(
    module: &Tasks,
    caller: &Caller<'_>,
    task_id: Uuid,
    comment_id: Uuid,
    input: &TaskCommentUpdateInput,
) -> Result<TaskComment, AppError> {
    let body = check_body(&input.body)?;
    let (mut tx, _) = reader_tx(module, caller, task_id).await?;
    let comment = load_comment(&mut tx, task_id, comment_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if comment.1 != caller.principal.membership_id {
        return Err(forbidden());
    }
    let now = module.clock.now();
    if comment.6.is_some() || (now - comment.4).num_minutes() >= EDIT_MINUTES {
        return Err(conflict(
            "A comment can be edited within 15 minutes only.",
            "comment",
            "EDIT_WINDOW_PASSED",
        ));
    }
    sqlx::query("UPDATE task_comments SET body = $4, edited_at = $5 WHERE tenant_id = $1 AND task_id = $2 AND id = $3")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(task_id)
        .bind(comment_id)
        .bind(&body)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("edit task comment"))?;
    let refs = Refs::load(&mut tx, &[comment.1], &[], &[]).await?;
    tx.commit().await?;
    Ok(to_comment(
        &(
            comment.0,
            comment.1,
            Some(body),
            comment.3,
            comment.4,
            Some(now),
            None,
        ),
        &refs,
        caller.principal.membership_id,
    ))
}

/// The author deletes his own comment: the text is erased, a placeholder stays. Idempotent.
pub async fn delete(
    module: &Tasks,
    caller: &Caller<'_>,
    task_id: Uuid,
    comment_id: Uuid,
) -> Result<(), AppError> {
    let (mut tx, _) = reader_tx(module, caller, task_id).await?;
    let comment = load_comment(&mut tx, task_id, comment_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if comment.1 != caller.principal.membership_id {
        return Err(forbidden());
    }
    if comment.6.is_none() {
        sqlx::query(
            "UPDATE task_comments SET body = NULL, mentions = '{}', deleted_at = now() \
             WHERE tenant_id = $1 AND task_id = $2 AND id = $3",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(task_id)
        .bind(comment_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete task comment"))?;
    }
    tx.commit().await?;
    Ok(())
}
