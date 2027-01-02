//! T-0151 S1: many employee files completed from one Excel file, against a real PostgreSQL (`app_user` + RLS)
//! and a real keyring (synthetic test KEK). The files are real workbooks: the export is read with `calamine`,
//! changed, and written again with `rust_xlsxwriter`. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Cursor;
use std::sync::Arc;

use access::{AccessControl, Caller, DataScope, Grants, GrantsFuture, Permission, Principal};
use audit::RequestMeta;
use calamine::{Data, Reader, Xlsx};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, Money, TenantContext, TenantId};
use people::Ctx;
use people::contact::{self, EmployeeContactInput};
use people::emergency::{self, EmergencyContactInput, EmergencyRelationship};
use people::employees::{self, EmployeeFilter, EmployeeInput, Gender};
use people::file_update::{
    self, CLEAR_MARK, FileUpdateColumn as C, FileUpdateExport, FileUpdateResult, FileUpdateRow,
    FileUpdateRowStatus,
};
use people::home;
use people::payroll_details::{
    self, PayrollDetailsInput, PayrollNumberField, PayrollNumberRevealInput, SalaryDestination,
};
use people::service_dates::NothingFollows;
use rust_xlsxwriter::Workbook;
use secrets::{Keyring, LocalKek};
use uuid::Uuid;

const CODE_HEADER: &str = "الرقم الوظيفي";
const STAMP_HEADER: &str = "رمز النسخة (لا تعدّله)";
const REASON_HEADER: &str = "سبب الرفض";
const IBAN_1: &str = "SA0380000000608010167519";
const IBAN_2: &str = "SA4420000001234567891234";
const CARD: &str = "12345678901234567890";

/// Grants `held` for the whole company and nothing else; an empty list grants everything.
struct Holds(&'static [Permission]);

impl AccessControl for Holds {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        let allowed = self.0.is_empty() || self.0.contains(&permission);
        Box::pin(async move {
            Ok(if allowed {
                Grants::new([DataScope::All])
            } else {
                Grants::none()
            })
        })
    }
}

const EVERYTHING: Holds = Holds(&[]);
const READ_ONLY: Holds = Holds(&[people::EMPLOYEE_READ]);
/// Reads the file and its private parts, writes only the private parts.
const PERSONAL_WRITER: Holds = Holds(&[
    people::EMPLOYEE_READ,
    people::PERSONAL_READ,
    people::PERSONAL_WRITE,
]);

/// Reads only the employees of one legal entity; the private parts for the whole company.
struct OneEntity(Uuid);

impl AccessControl for OneEntity {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        let entity = self.0;
        Box::pin(async move {
            Ok(if permission == people::EMPLOYEE_READ {
                Grants::new([DataScope::LegalEntity(entity)])
            } else if permission == people::PERSONAL_READ || permission == people::PERSONAL_WRITE {
                Grants::new([DataScope::All])
            } else {
                Grants::none()
            })
        })
    }
}

struct Company {
    tenant: TenantContext,
    principal: Principal,
    legal_entity: Uuid,
}

async fn legal_entity(db: &TestDb, tenant: TenantContext) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic entity') \
         RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn company(db: &TestDb, name: &str) -> Company {
    let tenant_id = TenantId::generate();
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, $2, $2)")
        .bind(tenant_id.as_uuid())
        .bind(name)
        .execute(db.migrator())
        .await
        .unwrap();
    let tenant = TenantContext { tenant_id };
    Company {
        tenant,
        principal: access::testing::member(db.migrator(), db.app_user(), tenant, &[]).await,
        legal_entity: legal_entity(db, tenant).await,
    }
}

fn meta() -> RequestMeta {
    RequestMeta {
        request_id: Some(Uuid::now_v7()),
        ip: None,
    }
}

fn date(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_ymd(y, m, d).unwrap()
}

fn person(code: &str, legal_entity: Uuid) -> EmployeeInput {
    EmployeeInput {
        employee_code: code.to_owned(),
        first_name_ar: "سارة".to_owned(),
        second_name_ar: None,
        third_name_ar: None,
        family_name_ar: "التجريبي".to_owned(),
        first_name_en: "Sarah".to_owned(),
        second_name_en: None,
        third_name_en: None,
        family_name_en: "Altajribi".to_owned(),
        national_id: None,
        iqama_number: None,
        passport_number: None,
        iban: None,
        nationality: "SAU".to_owned(),
        gender: Gender::Female,
        birth_date: None,
        mobile: None,
        hire_date: date(2025, 3, 1),
        legal_entity_id: legal_entity,
        org_unit_id: None,
        position_id: None,
        manager_id: None,
        work_location_id: None,
        business_unit_id: None,
        grade_id: None,
    }
}

/// A workbook as text cells: row 0 is the header.
struct Book {
    rows: Vec<Vec<String>>,
}

impl Book {
    fn open(bytes: &[u8]) -> Book {
        let mut xlsx: Xlsx<_> = Xlsx::new(Cursor::new(bytes.to_vec())).unwrap();
        let range = xlsx.worksheet_range_at(0).unwrap().unwrap();
        let rows = range
            .rows()
            .map(|row| {
                row.iter()
                    .map(|cell| match cell {
                        Data::Empty => String::new(),
                        Data::String(text) => text.clone(),
                        other => other.to_string(),
                    })
                    .collect()
            })
            .collect();
        Book { rows }
    }

    fn has(&self, header: &str) -> bool {
        self.rows[0].iter().any(|title| title == header)
    }

    fn col(&self, header: &str) -> usize {
        self.rows[0]
            .iter()
            .position(|title| title == header)
            .unwrap_or_else(|| panic!("no column {header}"))
    }

    fn codes(&self) -> Vec<&str> {
        let col = self.col(CODE_HEADER);
        self.rows[1..].iter().map(|row| row[col].as_str()).collect()
    }

    fn line(&self, code: &str) -> usize {
        let col = self.col(CODE_HEADER);
        self.rows
            .iter()
            .position(|row| row[col] == code)
            .unwrap_or_else(|| panic!("no row {code}"))
    }

    fn text(&self, code: &str, header: &str) -> &str {
        &self.rows[self.line(code)][self.col(header)]
    }

    fn get(&self, code: &str, column: C) -> &str {
        self.text(code, column.header_ar())
    }

    fn put(&mut self, code: &str, header: &str, value: &str) {
        let (line, col) = (self.line(code), self.col(header));
        self.rows[line][col] = value.to_owned();
    }

    fn set(&mut self, code: &str, column: C, value: &str) {
        self.put(code, column.header_ar(), value);
    }

    /// A new row with only its employee number; the stamp is copied from `like`.
    fn add(&mut self, code: &str, like: &str) {
        let mut row = vec![String::new(); self.rows[0].len()];
        row[self.col(CODE_HEADER)] = code.to_owned();
        row[self.col(STAMP_HEADER)] = self.text(like, STAMP_HEADER).to_owned();
        self.rows.push(row);
    }

    fn keep(&mut self, codes: &[&str]) {
        let col = self.col(CODE_HEADER);
        let mut line = 0;
        self.rows.retain(|row| {
            line += 1;
            line == 1 || codes.contains(&row[col].as_str())
        });
    }

    fn all_text(&self) -> String {
        self.rows
            .iter()
            .flat_map(|row| row.iter())
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn bytes(&self) -> Vec<u8> {
        let mut workbook = Workbook::new();
        let sheet = workbook.add_worksheet();
        for (line, row) in self.rows.iter().enumerate() {
            for (col, value) in row.iter().enumerate() {
                if !value.is_empty() {
                    sheet
                        .write_string(
                            u32::try_from(line).unwrap(),
                            u16::try_from(col).unwrap(),
                            value,
                        )
                        .unwrap();
                }
            }
        }
        workbook.save_to_buffer().unwrap()
    }
}

struct World {
    db: TestDb,
    keys: Keyring,
    a: Company,
}

impl World {
    async fn new() -> World {
        let db = TestDb::create().await;
        let a = company(&db, "A").await;
        World {
            keys: Keyring::new(Arc::new(LocalKek::for_tests(7))),
            a,
            db,
        }
    }

    fn caller<'a>(&self, principal: Principal, access: &'a dyn AccessControl) -> Caller<'a> {
        Caller { principal, access }
    }

    fn ctx<'a>(&'a self, caller: &'a Caller<'a>) -> Ctx<'a> {
        Ctx {
            database: self.db.app_user(),
            keyring: Some(&self.keys),
            caller,
        }
    }

    /// Creates the employees `codes` of company A as HR; their ids in that order.
    async fn hire(&self, codes: &[&str]) -> Vec<Uuid> {
        let hr = self.caller(self.a.principal, &EVERYTHING);
        let mut ids = Vec::new();
        for code in codes {
            let created =
                employees::create(&self.ctx(&hr), &meta(), &person(code, self.a.legal_entity))
                    .await
                    .unwrap();
            ids.push(created.id);
        }
        ids
    }

    async fn export_as(
        &self,
        caller: &Caller<'_>,
        columns: &[C],
        lacking_only: bool,
    ) -> Result<Book, AppError> {
        let options = FileUpdateExport {
            columns: columns.to_vec(),
            lacking_only,
        };
        let file = file_update::export(
            &self.ctx(caller),
            &meta(),
            &EmployeeFilter::default(),
            &options,
        )
        .await?;
        Ok(Book::open(&file.bytes))
    }

    async fn export(&self, columns: &[C]) -> Book {
        let hr = self.caller(self.a.principal, &EVERYTHING);
        self.export_as(&hr, columns, false).await.unwrap()
    }

    async fn check(&self, book: &Book) -> FileUpdateResult {
        let hr = self.caller(self.a.principal, &EVERYTHING);
        file_update::check(&self.ctx(&hr), &meta(), book.bytes(), &NothingFollows)
            .await
            .unwrap()
    }

    async fn commit(&self, book: &Book) -> FileUpdateResult {
        let hr = self.caller(self.a.principal, &EVERYTHING);
        file_update::commit(&self.ctx(&hr), &meta(), book.bytes(), &NothingFollows)
            .await
            .unwrap()
    }

    async fn work_email(&self, id: Uuid) -> Option<String> {
        let hr = self.caller(self.a.principal, &EVERYTHING);
        contact::get(&self.ctx(&hr), id).await.unwrap().work_email
    }

    async fn whole(&self, id: Uuid, field: PayrollNumberField) -> Option<String> {
        let hr = self.caller(self.a.principal, &EVERYTHING);
        payroll_details::reveal(
            &self.ctx(&hr),
            &meta(),
            id,
            &PayrollNumberRevealInput { field },
        )
        .await
        .unwrap()
        .value
    }

    /// A transaction of company A as the application's role: what the row rules let it see.
    async fn read(&self) -> TenantTx {
        self.db
            .app_user()
            .begin_tenant(&self.a.tenant)
            .await
            .unwrap()
    }

    async fn audit_count(&self, action: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = $2")
            .bind(self.a.tenant.tenant_id.as_uuid())
            .bind(action)
            .fetch_one(&mut *self.read().await)
            .await
            .unwrap()
    }

    /// Every audit row of company A as one text.
    async fn audit_text(&self) -> String {
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT concat(action, ' ', before_data, ' ', after_data) FROM audit_events WHERE tenant_id = $1",
        )
        .bind(self.a.tenant.tenant_id.as_uuid())
        .fetch_all(&mut *self.read().await)
        .await
        .unwrap();
        rows.join("\n")
    }
}

fn row<'a>(result: &'a FileUpdateResult, code: &str) -> &'a FileUpdateRow {
    result
        .rows
        .iter()
        .find(|row| row.employee_code == code)
        .unwrap_or_else(|| panic!("no row {code}"))
}

fn problems(row: &FileUpdateRow) -> Vec<String> {
    row.problems
        .iter()
        .map(|problem| format!("{}:{}", problem.field, problem.code))
        .collect()
}

/// (old, new, sensitive) of the change of `column` in `row`.
fn change(row: &FileUpdateRow, column: C) -> (Option<&str>, Option<&str>, bool) {
    let change = row
        .changes
        .iter()
        .find(|change| change.column == column)
        .unwrap_or_else(|| panic!("no change of {}", column.code()));
    (
        change.old_value.as_deref(),
        change.new_value.as_deref(),
        change.sensitive,
    )
}

fn statuses(result: &FileUpdateResult) -> Vec<(&str, FileUpdateRowStatus)> {
    result
        .rows
        .iter()
        .map(|row| (row.employee_code.as_str(), row.status))
        .collect()
}

fn contact_of(name: &str, phone: &str, call_order: i32) -> EmergencyContactInput {
    EmergencyContactInput {
        name: name.to_owned(),
        relationship: EmergencyRelationship::Sibling,
        phone: phone.to_owned(),
        second_phone: None,
        call_order,
    }
}

fn where_paid(destination: SalaryDestination) -> PayrollDetailsInput {
    PayrollDetailsInput {
        salary_destination: destination,
        payroll_card_number: None,
        foreign_account: None,
        foreign_bank_bic: None,
        foreign_bank_name: None,
        gosi_prior_periods: None,
        gosi_registered_basic: None,
        gosi_registered_housing: None,
        gosi_registered_commission: None,
        gosi_registered_wage: None,
        gosi_registered_wage_on: None,
        gosi_registered: None,
        gosi_number: None,
        gosi_registered_on: None,
        gosi_case: None,
        gosi_applies_from: None,
        gosi_later_facts: None,
        gosi_change_reason: None,
    }
}

use FileUpdateRowStatus::{Changed, Rejected, Unchanged};

#[tokio::test]
async fn a_file_is_exported_filled_checked_saved_and_its_rejected_rows_come_back() {
    let w = World::new().await;
    let ids = w.hire(&["E1", "E2", "E3", "E4", "E5"]).await;
    let (e1, e2, e3, e4, e5) = (ids[0], ids[1], ids[2], ids[3], ids[4]);
    let hr = w.caller(w.a.principal, &EVERYTHING);
    let ctx = w.ctx(&hr);
    // E1 has a full file: contact data, a mobile, an IBAN and two emergency contacts.
    let full = EmployeeInput {
        mobile: Some("0500000001".to_owned()),
        iban: Some(IBAN_1.to_owned()),
        ..person("E1", w.a.legal_entity)
    };
    employees::update(&ctx, &meta(), e1, &full, &NothingFollows)
        .await
        .unwrap();
    let works = EmployeeContactInput {
        work_email: Some("e1@example.test".to_owned()),
        work_phone: Some("0110000001".to_owned()),
        work_phone_extension: Some("12".to_owned()),
    };
    contact::update(&ctx, &meta(), e1, &works).await.unwrap();
    for (name, phone, order) in [
        ("أخت تجريبية", "0550000001", 1),
        ("صديق تجريبي", "0550000002", 2),
    ] {
        emergency::create(&ctx, &meta(), e1, &contact_of(name, phone, order))
            .await
            .unwrap();
    }

    // The export: one row per employee, the present values, the IBAN masked, a stamp.
    let mut book = w.export(&[]).await;
    assert_eq!(book.codes(), ["E1", "E2", "E3", "E4", "E5"]);
    for column in C::ALL {
        assert!(book.has(column.header_ar()), "{}", column.code());
    }
    assert_eq!(book.get("E1", C::WorkEmail), "e1@example.test");
    assert_eq!(book.get("E1", C::Mobile), "0500000001");
    assert_eq!(book.get("E1", C::Iban), "********************7519");
    assert_eq!(book.get("E1", C::SalaryDestination), "حساب بنكي سعودي");
    assert_eq!(book.get("E1", C::EmergencyName), "أخت تجريبية");
    assert_eq!(book.get("E1", C::EmergencyRelationship), "أخ / أخت");
    assert_eq!(book.get("E2", C::WorkEmail), "");
    assert!(book.text("E2", STAMP_HEADER).starts_with("1-"));
    assert!(!book.all_text().contains(IBAN_1), "a file never reveals");
    assert_eq!(w.audit_count("people.employee_file_update.export").await, 1);

    // E1: the mobile is cleared, the first contact gets another phone, the masked IBAN is left as it is.
    book.set("E1", C::Mobile, CLEAR_MARK);
    book.set("E1", C::EmergencyPhone, "0550000009");
    // E2: an empty file is filled.
    book.set("E2", C::WorkEmail, " New.E2@Example.Test ");
    book.set("E2", C::Mobile, "0500000002");
    book.set("E2", C::PersonalEmail, "e2.home@example.test");
    book.set("E2", C::AddressCity, "الرياض");
    book.set("E2", C::AddressPostalCode, "12345");
    book.set("E2", C::EmergencyName, "والد تجريبي");
    book.set("E2", C::EmergencyRelationship, "والد / والدة");
    book.set("E2", C::EmergencyPhone, "0550000003");
    book.set("E2", C::Iban, "SA44 2000 0001 2345 6789 1234");
    // E3: a good work e-mail beside an IBAN that is none: nothing of the row is saved.
    book.set("E3", C::WorkEmail, "e3@example.test");
    book.set("E3", C::Iban, "SA12");
    // E4: a contact needs its relationship and its phone. E5 is not touched. ZZZ is nobody.
    book.set("E4", C::EmergencyName, "قريب تجريبي");
    book.add("ZZZ", "E5");
    book.set("ZZZ", C::WorkEmail, "zzz@example.test");

    let checked = w.check(&book).await;
    assert!(!checked.committed);
    assert_eq!(
        statuses(&checked),
        [
            ("E1", Changed),
            ("E2", Changed),
            ("E3", Rejected),
            ("E4", Rejected),
            ("E5", Unchanged),
            ("ZZZ", Rejected)
        ]
    );
    assert_eq!(
        (checked.changed, checked.unchanged, checked.rejected),
        (2, 1, 3)
    );
    assert!(checked.refused_columns.is_empty());
    let first = row(&checked, "E1");
    assert_eq!(first.row, 2);
    assert_eq!(first.employee_id, Some(e1));
    assert_eq!(first.changes.len(), 2);
    assert_eq!(change(first, C::Mobile), (Some("0500000001"), None, false));
    assert_eq!(
        change(first, C::EmergencyPhone),
        (Some("0550000001"), Some("0550000009"), false)
    );
    let second = row(&checked, "E2");
    assert_eq!(second.changes.len(), 9);
    assert_eq!(
        change(second, C::WorkEmail),
        (None, Some("new.e2@example.test"), false),
        "saved as the endpoint normalizes it"
    );
    assert_eq!(
        change(second, C::EmergencyRelationship),
        (None, Some("PARENT"), false)
    );
    assert_eq!(
        change(second, C::Iban),
        (None, Some("********************1234"), true),
        "an account number is masked in the preview and listed apart"
    );
    assert_eq!(problems(row(&checked, "E3")), ["iban:INVALID_FORMAT"]);
    assert_eq!(
        problems(row(&checked, "E4")),
        [
            "emergency_contact.relationship:REQUIRED",
            "emergency_contact.phone:REQUIRED"
        ]
    );
    let nobody = row(&checked, "ZZZ");
    assert_eq!(problems(nobody), ["employee_code:NOT_FOUND"]);
    assert_eq!(nobody.employee_id, None);
    // The check saved nothing, and wrote one audit row of its own.
    assert_eq!(w.work_email(e2).await, None);
    assert_eq!(w.whole(e2, PayrollNumberField::Iban).await, None);
    assert_eq!(w.audit_count("people.employee_file_update.check").await, 1);
    assert_eq!(w.audit_count("people.employee_contact.update").await, 1);
    assert_eq!(w.audit_count("people.personal.update").await, 0);

    // The commit of the same file does what the check said.
    let saved = w.commit(&book).await;
    assert!(saved.committed);
    assert_eq!(statuses(&saved), statuses(&checked));
    assert_eq!(row(&saved, "E2").changes, row(&checked, "E2").changes);
    assert_eq!(
        w.work_email(e2).await.as_deref(),
        Some("new.e2@example.test")
    );
    assert_eq!(
        w.whole(e2, PayrollNumberField::Iban).await.as_deref(),
        Some(IBAN_2)
    );
    let record = employees::get(&ctx, e2).await.unwrap();
    assert_eq!(record.mobile.as_deref(), Some("0500000002"));
    let home = home::get(&ctx, &meta(), e2).await.unwrap();
    assert_eq!(home.personal_email.as_deref(), Some("e2.home@example.test"));
    let address = home.national_address.unwrap();
    assert_eq!(address.city.as_deref(), Some("الرياض"));
    assert_eq!(address.postal_code.as_deref(), Some("12345"));
    assert_eq!(address.street, None);
    let contacts = emergency::list(&ctx, &meta(), e2).await.unwrap().items;
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].relationship, EmergencyRelationship::Parent);
    assert_eq!(contacts[0].call_order, 1);
    // E1: the mobile is gone, the IBAN stayed, only the first contact changed.
    let record = employees::get(&ctx, e1).await.unwrap();
    assert_eq!(record.mobile, None);
    assert_eq!(
        w.whole(e1, PayrollNumberField::Iban).await.as_deref(),
        Some(IBAN_1)
    );
    assert_eq!(w.work_email(e1).await.as_deref(), Some("e1@example.test"));
    let contacts = emergency::list(&ctx, &meta(), e1).await.unwrap().items;
    assert_eq!(
        contacts
            .iter()
            .map(|c| (c.name.as_str(), c.phone.as_str()))
            .collect::<Vec<_>>(),
        [("أخت تجريبية", "0550000009"), ("صديق تجريبي", "0550000002")]
    );
    // A rejected row saved nothing of itself, and nobody else was touched.
    assert_eq!(w.work_email(e3).await, None);
    let none = emergency::list(&ctx, &meta(), e4).await.unwrap().items;
    assert!(none.is_empty());
    assert_eq!(w.work_email(e5).await, None);

    // One audit row for the file (counts and ids), and each employee's own rows as from the screen.
    assert_eq!(w.audit_count("people.employee_file_update.commit").await, 1);
    assert_eq!(w.audit_count("people.employee_contact.update").await, 2);
    let detail: serde_json::Value = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'people.employee_file_update.commit'",
    )
    .bind(w.a.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *w.read().await)
    .await
    .unwrap();
    assert_eq!(detail["changed"], 2);
    assert_eq!(detail["unchanged"], 1);
    assert_eq!(detail["rejected"], 3);
    let mut changed: Vec<String> = detail["employee_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap().to_owned())
        .collect();
    changed.sort();
    let mut wanted = vec![e1.to_string(), e2.to_string()];
    wanted.sort();
    assert_eq!(changed, wanted);
    // No value of the file is in any audit row.
    let audit = w.audit_text().await;
    for value in [
        "new.e2@example.test",
        "e2.home@example.test",
        "0500000002",
        "0550000009",
        "الرياض",
        "والد تجريبي",
        IBAN_2,
        "e3@example.test",
        "zzz@example.test",
    ] {
        assert!(!audit.contains(value), "{value} is in an audit row");
    }

    // The rejected rows come back as typed, with a reason and their stamp, to correct and send alone.
    let rejected = file_update::rejected(&ctx, &meta(), book.bytes(), &NothingFollows)
        .await
        .unwrap();
    assert_eq!(rejected.file_name, "employee-file-update-rejected.xlsx");
    let mut back = Book::open(&rejected.bytes);
    assert_eq!(back.codes(), ["E3", "E4", "ZZZ"]);
    assert_eq!(back.get("E3", C::Iban), "SA12");
    assert_eq!(back.get("E3", C::WorkEmail), "e3@example.test");
    assert!(back.text("E3", REASON_HEADER).contains("الآيبان"));
    assert!(back.text("ZZZ", REASON_HEADER).contains("ضمن صلاحيتك"));
    assert_eq!(back.text("E3", STAMP_HEADER), book.text("E3", STAMP_HEADER));
    back.set("E3", C::Iban, IBAN_1);
    back.keep(&["E3"]);
    let corrected = w.commit(&back).await;
    assert_eq!(statuses(&corrected), [("E3", Changed)]);
    assert_eq!(w.work_email(e3).await.as_deref(), Some("e3@example.test"));

    // The first file once more changes nothing: a row that asks for what is stored now is unchanged, also when
    // its cells are typed in another form than they are stored (E2's e-mail and IBAN), and writes no audit row.
    let again = w.commit(&book).await;
    assert_eq!(row(&again, "E1").status, Unchanged);
    assert_eq!(row(&again, "E2").status, Unchanged);
    assert_eq!(w.audit_count("people.employee_contact.update").await, 3);
    // E3 changed since that file was exported, and its row still asks for something else.
    assert_eq!(problems(row(&again, "E3")), ["row:OUTDATED"]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_row_changed_after_the_export_is_refused_and_never_written_over() {
    let w = World::new().await;
    let ids = w.hire(&["E1", "E2", "E3", "E4", "E5", "E6"]).await;
    let hr = w.caller(w.a.principal, &EVERYTHING);
    let ctx = w.ctx(&hr);
    let mut book = w.export(&[C::WorkEmail, C::WorkPhone]).await;
    assert!(!book.has(C::Iban.header_ar()), "only the chosen columns");

    // Somebody changes E1's work e-mail on the screen after the export.
    let theirs = EmployeeContactInput {
        work_email: Some("theirs@example.test".to_owned()),
        work_phone: None,
        work_phone_extension: None,
    };
    contact::update(&ctx, &meta(), ids[0], &theirs)
        .await
        .unwrap();
    // E2 changes in a part the file does not show: his row is still good.
    let other = EmployeeInput {
        mobile: Some("0500000002".to_owned()),
        ..person("E2", w.a.legal_entity)
    };
    employees::update(&ctx, &meta(), ids[1], &other, &NothingFollows)
        .await
        .unwrap();

    book.set("E1", C::WorkEmail, "mine@example.test");
    book.set("E2", C::WorkEmail, "e2@example.test");
    // E3: the stamp of another row. E4: no stamp. E5: a text that is no stamp. E6: no stamp, but nothing asked.
    let stamp_of_e2 = book.text("E2", STAMP_HEADER).to_owned();
    book.set("E3", C::WorkPhone, "0110000003");
    book.put("E3", STAMP_HEADER, &stamp_of_e2);
    book.set("E4", C::WorkPhone, "0110000004");
    book.put("E4", STAMP_HEADER, "");
    book.set("E5", C::WorkPhone, "0110000005");
    book.put("E5", STAMP_HEADER, "1-3-00");
    book.put("E6", STAMP_HEADER, "");
    // The same number twice: both rows are rejected.
    book.add("E6", "E2");

    let saved = w.commit(&book).await;
    assert_eq!(problems(row(&saved, "E1")), ["row:OUTDATED"]);
    assert_eq!(row(&saved, "E2").status, Changed);
    assert_eq!(problems(row(&saved, "E3")), ["row:OUTDATED"]);
    assert_eq!(problems(row(&saved, "E4")), ["stamp:REQUIRED"]);
    assert_eq!(problems(row(&saved, "E5")), ["stamp:INVALID_VALUE"]);
    let twice: Vec<Vec<String>> = saved
        .rows
        .iter()
        .filter(|row| row.employee_code == "E6")
        .map(problems)
        .collect();
    assert_eq!(twice, [["row:REPEATED_IN_FILE"], ["row:REPEATED_IN_FILE"]]);
    assert_eq!(
        w.work_email(ids[0]).await.as_deref(),
        Some("theirs@example.test"),
        "the newer value stays"
    );
    assert_eq!(
        w.work_email(ids[1]).await.as_deref(),
        Some("e2@example.test")
    );
    let untouched = contact::get(&ctx, ids[2]).await.unwrap();
    assert_eq!(untouched.work_phone, None);

    // A fresh export of the outdated row is good again.
    let mut fresh = w.export(&[C::WorkEmail]).await;
    fresh.keep(&["E1"]);
    fresh.set("E1", C::WorkEmail, "mine@example.test");
    assert_eq!(statuses(&w.commit(&fresh).await), [("E1", Changed)]);
    assert_eq!(
        w.work_email(ids[0]).await.as_deref(),
        Some("mine@example.test")
    );

    // The work e-mail of another active employee is refused as the screen refuses it.
    let mut taken = w.export(&[C::WorkEmail]).await;
    taken.keep(&["E4"]);
    taken.set("E4", C::WorkEmail, "mine@example.test");
    let refused = w.commit(&taken).await;
    assert_eq!(problems(row(&refused, "E4")), ["work_email:DUPLICATE"]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn rights_decide_the_columns_and_reach_decides_the_rows() {
    let w = World::new().await;
    let ids = w.hire(&["E1", "E2"]).await;
    let hr = w.caller(w.a.principal, &EVERYTHING);
    let full = EmployeeInput {
        iban: Some(IBAN_1.to_owned()),
        ..person("E1", w.a.legal_entity)
    };
    employees::update(&w.ctx(&hr), &meta(), ids[0], &full, &NothingFollows)
        .await
        .unwrap();
    // A second legal entity with one employee.
    let other_entity = legal_entity(&w.db, w.a.tenant).await;
    let far = employees::create(&w.ctx(&hr), &meta(), &person("FAR", other_entity))
        .await
        .unwrap();
    let all = w.export(&[]).await;

    // A reader without any write right: the columns he may see, no upload.
    let reader = w.caller(w.a.principal, &READ_ONLY);
    let seen = w.export_as(&reader, &[], false).await.unwrap();
    assert!(seen.has(C::WorkEmail.header_ar()) && seen.has(C::Iban.header_ar()));
    assert!(!seen.has(C::Mobile.header_ar()) && !seen.has(C::AddressCity.header_ar()));
    assert_eq!(seen.get("E1", C::Iban), "********************7519");
    let error = w
        .export_as(&reader, &[C::WorkEmail, C::Mobile], false)
        .await
        .err()
        .unwrap();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(error.details[0].field, "columns.MOBILE");
    assert_eq!(error.details[0].code, "NOT_ALLOWED");
    let error = file_update::begin(&w.ctx(&reader)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = file_update::commit(&w.ctx(&reader), &meta(), all.bytes(), &NothingFollows)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // A writer of the private parts only: a filled cell of any other column rejects its row.
    let personal = w.caller(w.a.principal, &PERSONAL_WRITER);
    file_update::begin(&w.ctx(&personal)).await.unwrap();
    let mut book = w.export(&[]).await;
    book.set("E1", C::PersonalEmail, "e1.home@example.test");
    book.set("E1", C::WorkEmail, "e1@example.test");
    book.set("E2", C::PersonalEmail, "e2.home@example.test");
    book.set("FAR", C::Mobile, "0500000009");
    // The exported cells of the columns he sees but may not change stay as they are: they ask for nothing.
    let result = file_update::commit(&w.ctx(&personal), &meta(), book.bytes(), &NothingFollows)
        .await
        .unwrap();
    assert_eq!(problems(row(&result, "E1")), ["work_email:NOT_ALLOWED"]);
    assert_eq!(row(&result, "E2").status, Changed);
    assert_eq!(
        problems(row(&result, "FAR")),
        ["mobile:NOT_ALLOWED"],
        "he may see a mobile, not change the employee record"
    );
    for refused in [C::WorkEmail, C::Mobile, C::Iban, C::SalaryDestination] {
        assert!(result.refused_columns.contains(&refused), "{refused:?}");
    }
    assert!(!result.refused_columns.contains(&C::PersonalEmail));
    assert_eq!(w.work_email(ids[0]).await, None);
    let home = home::get(&w.ctx(&hr), &meta(), ids[0]).await.unwrap();
    assert_eq!(home.personal_email, None, "nothing of a rejected row");
    assert_eq!(
        w.whole(ids[0], PayrollNumberField::Iban).await.as_deref(),
        Some(IBAN_1)
    );

    // A reader of one legal entity: the others are not in his export, and in an upload they are unknown.
    let scoped = OneEntity(w.a.legal_entity);
    let local = w.caller(w.a.principal, &scoped);
    let seen = w.export_as(&local, &[], false).await.unwrap();
    assert_eq!(seen.codes(), ["E1", "E2"]);
    assert!(
        !seen.has(C::Iban.header_ar()),
        "bank data is for a reader of the whole company"
    );
    let error = w.export_as(&local, &[C::Iban], false).await.err().unwrap();
    assert_eq!(error.details[0].field, "columns.IBAN");
    let mut book = w.export(&[C::PersonalEmail]).await;
    book.set("E1", C::PersonalEmail, "e1.home@example.test");
    book.set("FAR", C::PersonalEmail, "far.home@example.test");
    book.add("ZZZ", "E2");
    book.set("ZZZ", C::PersonalEmail, "zzz.home@example.test");
    let result = file_update::commit(&w.ctx(&local), &meta(), book.bytes(), &NothingFollows)
        .await
        .unwrap();
    assert_eq!(row(&result, "E1").status, Changed);
    let outside = row(&result, "FAR");
    let unknown = row(&result, "ZZZ");
    assert_eq!(problems(outside), ["employee_code:NOT_FOUND"]);
    assert_eq!(problems(outside), problems(unknown), "the same answer");
    assert_eq!((outside.employee_id, unknown.employee_id), (None, None));
    let home = home::get(&w.ctx(&hr), &meta(), far.id).await.unwrap();
    assert_eq!(home.personal_email, None);

    // Another company: its export holds none of A's people, and A's file names nobody it knows.
    let b = company(&w.db, "B").await;
    let hr_b = w.caller(b.principal, &EVERYTHING);
    let theirs = w.export_as(&hr_b, &[], false).await.unwrap();
    assert!(theirs.codes().is_empty());
    let mut book = w.export(&[C::WorkEmail]).await;
    book.set("E1", C::WorkEmail, "taken@example.test");
    book.set("E2", C::WorkEmail, "taken2@example.test");
    book.keep(&["E1", "E2"]);
    let result = file_update::commit(&w.ctx(&hr_b), &meta(), book.bytes(), &NothingFollows)
        .await
        .unwrap();
    assert_eq!((result.changed, result.rejected), (0, 2));
    for row in &result.rows {
        assert_eq!(problems(row), ["employee_code:NOT_FOUND"]);
        assert_eq!(row.employee_id, None);
    }
    assert_eq!(w.work_email(ids[0]).await, None);
    // An employee of B with the same number is B's own: the stamp of A's row is not his.
    employees::create(&w.ctx(&hr_b), &meta(), &person("E1", b.legal_entity))
        .await
        .unwrap();
    let result = file_update::commit(&w.ctx(&hr_b), &meta(), book.bytes(), &NothingFollows)
        .await
        .unwrap();
    assert_eq!(problems(row(&result, "E1")), ["row:OUTDATED"]);
    assert_eq!(problems(row(&result, "E2")), ["employee_code:NOT_FOUND"]);
    assert_eq!(w.work_email(ids[0]).await, None);
    w.db.drop_database().await;
}

/// Work e-mail, work phone, mobile and hire date of an employee, as stored.
type Kept = (Option<String>, Option<String>, Option<String>, String);

/// Waits until a session of this database stands in front of a lock.
async fn one_waits(w: &World) {
    let admin = w.db.admin_pool().await;
    for _ in 0..400 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = $1 AND wait_event_type = 'Lock'",
        )
        .bind(w.db.name())
        .fetch_one(&admin)
        .await
        .unwrap();
        if waiting >= 1 {
            admin.close().await;
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the file never waited for the employee row");
}

/// Review of PR #890 (B1): somebody saves on the screen while the file is being saved. The file waits for the
/// employee rows, then judges every row by what is stored at that moment: a row over a changed value is
/// OUTDATED, and nothing the file has no column for is put back to an older value.
#[tokio::test]
async fn a_save_made_while_the_file_waits_is_never_written_over() {
    let w = World::new().await;
    let ids = w.hire(&["E1", "E2"]).await;
    let mut book = w.export(&[C::WorkEmail, C::Iban]).await;
    book.set("E1", C::WorkEmail, "file@example.test");
    book.set("E2", C::Iban, IBAN_2);

    // The other person's save: written, not yet committed, so the file meets its row locks.
    let mut theirs = w.read().await;
    sqlx::query(
        "UPDATE employees SET work_email = 'theirs@example.test', work_phone = '0110000009' \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.a.tenant.tenant_id.as_uuid())
    .bind(ids[0])
    .execute(&mut *theirs)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE employees SET mobile = '0500000077', hire_date = DATE '2025-06-01' \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.a.tenant.tenant_id.as_uuid())
    .bind(ids[1])
    .execute(&mut *theirs)
    .await
    .unwrap();
    let (result, ()) = tokio::join!(w.commit(&book), async {
        one_waits(&w).await;
        theirs.commit().await.unwrap();
    });

    // E1: the e-mail its export showed is no longer the stored one.
    assert_eq!(problems(row(&result, "E1")), ["row:OUTDATED"]);
    // E2: nothing the file shows of him changed, so his IBAN is saved, beside the other person's save.
    assert_eq!(row(&result, "E2").status, Changed);
    let kept: Vec<Kept> = sqlx::query_as(
        "SELECT work_email, work_phone, mobile, hire_date::text FROM employees WHERE tenant_id = $1 \
         ORDER BY employee_code",
    )
    .bind(w.a.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *w.read().await)
    .await
    .unwrap();
    assert_eq!(kept[0].0.as_deref(), Some("theirs@example.test"));
    assert_eq!(kept[0].1.as_deref(), Some("0110000009"));
    assert_eq!(kept[1].2.as_deref(), Some("0500000077"));
    assert_eq!(kept[1].3, "2025-06-01");
    assert_eq!(
        w.whole(ids[1], PayrollNumberField::Iban).await.as_deref(),
        Some(IBAN_2)
    );
    w.db.drop_database().await;
}

/// The payroll tables of company A as one text.
async fn payroll_state(w: &World) -> String {
    let runs: Vec<String> =
        sqlx::query_scalar("SELECT r::text FROM payroll_runs r WHERE tenant_id = $1 ORDER BY id")
            .bind(w.a.tenant.tenant_id.as_uuid())
            .fetch_all(&mut *w.read().await)
            .await
            .unwrap();
    let payslips: Vec<String> = sqlx::query_scalar(
        "SELECT p::text FROM payroll_payslips p WHERE tenant_id = $1 ORDER BY id",
    )
    .bind(w.a.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *w.read().await)
    .await
    .unwrap();
    assert_eq!((runs.len(), payslips.len()), (1, 1));
    format!("{}\n{}", runs.join("\n"), payslips.join("\n"))
}

#[tokio::test]
async fn where_a_salary_goes_follows_its_endpoint_and_no_locked_run_changes() {
    let w = World::new().await;
    let ids = w.hire(&["E1", "E2", "E3", "E4", "E5"]).await;
    let hr = w.caller(w.a.principal, &EVERYTHING);
    let ctx = w.ctx(&hr);
    let full = EmployeeInput {
        iban: Some(IBAN_1.to_owned()),
        ..person("E1", w.a.legal_entity)
    };
    employees::update(&ctx, &meta(), ids[0], &full, &NothingFollows)
        .await
        .unwrap();
    // The GOSI facts of E1 are not in the file: they must stay.
    let facts = PayrollDetailsInput {
        gosi_prior_periods: Some(true),
        gosi_registered: Some(Some(true)),
        gosi_number: Some(Some("123456789".into())),
        gosi_registered_on: Some(Some(date(2026, 1, 1))),
        gosi_change_reason: Some("As GOSI shows it".into()),
        gosi_registered_basic: Some(Money::from_halalas(600_000)),
        gosi_registered_housing: Some(Money::from_halalas(100_000)),
        gosi_registered_wage_on: Some(date(2026, 1, 1)),
        ..where_paid(SalaryDestination::BankAccountKsa)
    };
    payroll_details::update(&ctx, &meta(), ids[0], &facts)
        .await
        .unwrap();
    // A locked payroll run with E1's payslip, as payroll left it (written as the tables' owner).
    let mut write = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.a.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *write)
        .await
        .unwrap();
    sqlx::query(
        "WITH r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
           VALUES ($1, $2, DATE '2026-01-01', DATE '2026-01-31') RETURNING tenant_id, id) \
         INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, employed_days, \
           gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts) \
         SELECT r.tenant_id, r.id, $3, 'E1', 31, 31, 700000, 0, 700000, 0, '[]', '{}' FROM r",
    )
    .bind(w.a.tenant.tenant_id.as_uuid())
    .bind(w.a.legal_entity)
    .bind(ids[0])
    .execute(&mut *write)
    .await
    .unwrap();
    for status in ["CALCULATED", "REVIEWED", "APPROVED", "LOCKED"] {
        sqlx::query(
            "UPDATE payroll_runs SET status = $2, locked_at = CASE WHEN $2 = 'LOCKED' THEN now() END \
             WHERE tenant_id = $1",
        )
        .bind(w.a.tenant.tenant_id.as_uuid())
        .bind(status)
        .execute(&mut *write)
        .await
        .unwrap();
    }
    write.commit().await.unwrap();
    let before = payroll_state(&w).await;

    let mut book = w.export(&[]).await;
    // E1 moves to a payroll card. E2 gets an IBAN. E3: cash without the company's exemption. E4: a card
    // number while he is paid into a bank. E5: the way of paying cannot be cleared.
    book.set("E1", C::SalaryDestination, "بطاقة رواتب");
    book.set("E1", C::PayrollCardNumber, "1234 5678 9012 3456 7890");
    book.set("E2", C::Iban, IBAN_2);
    book.set("E3", C::SalaryDestination, "CASH");
    book.set("E4", C::PayrollCardNumber, CARD);
    book.set("E5", C::SalaryDestination, CLEAR_MARK);
    let checked = w.check(&book).await;
    let first = row(&checked, "E1");
    assert_eq!(
        change(first, C::SalaryDestination),
        (Some("BANK_ACCOUNT_KSA"), Some("PAYROLL_CARD"), true)
    );
    assert_eq!(
        change(first, C::PayrollCardNumber),
        (None, Some("****************7890"), true)
    );
    assert!(first.changes.iter().all(|change| change.sensitive));
    assert_eq!(
        change(row(&checked, "E2"), C::Iban),
        (None, Some("********************1234"), true)
    );
    assert_eq!(
        problems(row(&checked, "E3")),
        ["salary_destination:CASH_NOT_EXEMPT"]
    );
    assert_eq!(
        problems(row(&checked, "E4")),
        ["payroll_card_number:NOT_FOR_DESTINATION"]
    );
    assert_eq!(
        problems(row(&checked, "E5")),
        ["salary_destination:CANNOT_CLEAR"]
    );
    assert_eq!(payroll_state(&w).await, before);

    let saved = w.commit(&book).await;
    assert_eq!(statuses(&saved), statuses(&checked));
    let details = payroll_details::get(&ctx, ids[0]).await.unwrap();
    assert_eq!(details.salary_destination, SalaryDestination::PayrollCard);
    assert_eq!(
        details.payroll_card_number_masked.as_deref(),
        Some("****************7890")
    );
    assert!(details.has_iban, "the IBAN of the record stays");
    assert_eq!(details.gosi_prior_periods, Some(true));
    assert_eq!(details.gosi_registered, Some(true));
    assert_eq!(details.gosi_number_masked.as_deref(), Some("*****6789"));
    assert_eq!(details.gosi_registered_on, Some(date(2026, 1, 1)));
    assert_eq!(
        details.gosi_registered_basic,
        Some(Money::from_halalas(600_000))
    );
    assert_eq!(
        details.gosi_registered_wage,
        Some(Money::from_halalas(700_000))
    );
    assert_eq!(details.gosi_registered_wage_on, Some(date(2026, 1, 1)));
    assert_eq!(
        w.whole(ids[0], PayrollNumberField::PayrollCardNumber)
            .await
            .as_deref(),
        Some(CARD)
    );
    assert_eq!(
        w.whole(ids[1], PayrollNumberField::Iban).await.as_deref(),
        Some(IBAN_2)
    );
    let cash = payroll_details::get(&ctx, ids[2]).await.unwrap();
    assert_eq!(cash.salary_destination, SalaryDestination::BankAccountKsa);
    // The locked run and its payslip are what they were, to the byte.
    assert_eq!(payroll_state(&w).await, before);
    // The changes are audited as from the screen, without a number.
    assert_eq!(
        w.audit_count("people.employee.payroll_details.update")
            .await,
        2,
        "the GOSI facts before, the payroll card from the file"
    );
    let audit = w.audit_text().await;
    assert!(!audit.contains(CARD) && !audit.contains(IBAN_2));

    // The masked card number of a new export, left in its cell, keeps the stored one.
    let mut again = w.export(&[C::PayrollCardNumber, C::ForeignBankName]).await;
    assert_eq!(
        again.get("E1", C::PayrollCardNumber),
        "****************7890"
    );
    again.keep(&["E1"]);
    assert_eq!(statuses(&w.commit(&again).await), [("E1", Unchanged)]);
    // A bank name for somebody who is not paid abroad is refused by the endpoint's own rule.
    again.set("E1", C::ForeignBankName, "Synthetic Bank");
    let refused = w.commit(&again).await;
    assert_eq!(
        problems(row(&refused, "E1")),
        ["foreign_bank_name:NOT_FOR_DESTINATION"]
    );
    assert_eq!(
        w.whole(ids[0], PayrollNumberField::PayrollCardNumber)
            .await
            .as_deref(),
        Some(CARD)
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_request_that_fails_saves_nothing_of_any_row() {
    let w = World::new().await;
    let ids = w.hire(&["E1", "E2"]).await;
    let hr = w.caller(w.a.principal, &EVERYTHING);
    let ctx = w.ctx(&hr);
    let with_id = EmployeeInput {
        national_id: Some("1000000002".to_owned()),
        ..person("E2", w.a.legal_entity)
    };
    employees::update(&ctx, &meta(), ids[1], &with_id, &NothingFollows)
        .await
        .unwrap();
    let mut book = w.export(&[C::WorkEmail, C::Mobile]).await;
    book.set("E1", C::WorkEmail, "e1@example.test");
    book.set("E2", C::Mobile, "0500000002");
    // The sealed identity number of E2 cannot be opened: his row fails as a server error, after E1's row
    // was written in the same transaction.
    let mut write = w.read().await;
    sqlx::query(
        "UPDATE employees SET national_id_enc = decode(repeat('ab', 40), 'hex') WHERE id = $1",
    )
    .bind(ids[1])
    .execute(&mut *write)
    .await
    .unwrap();
    write.commit().await.unwrap();
    let error = file_update::commit(&ctx, &meta(), book.bytes(), &NothingFollows)
        .await
        .unwrap_err();
    assert!(
        !matches!(
            error.code,
            ErrorCode::ValidationFailed | ErrorCode::Conflict | ErrorCode::NotFound
        ),
        "{:?}",
        error.code
    );
    assert_eq!(w.work_email(ids[0]).await, None, "everything or nothing");
    assert_eq!(w.audit_count("people.employee_file_update.commit").await, 0);
    assert_eq!(w.audit_count("people.employee_contact.update").await, 0);

    // Without E2 the same file is saved.
    book.keep(&["E1"]);
    assert_eq!(statuses(&w.commit(&book).await), [("E1", Changed)]);
    assert_eq!(
        w.work_email(ids[0]).await.as_deref(),
        Some("e1@example.test")
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_lacking_switch_and_the_list_filters_choose_the_rows() {
    let w = World::new().await;
    let ids = w.hire(&["E1", "E2", "E3"]).await;
    let hr = w.caller(w.a.principal, &EVERYTHING);
    let ctx = w.ctx(&hr);
    let full = EmployeeInput {
        iban: Some(IBAN_1.to_owned()),
        ..person("E1", w.a.legal_entity)
    };
    employees::update(&ctx, &meta(), ids[0], &full, &NothingFollows)
        .await
        .unwrap();
    // E3 is paid on a payroll card: no IBAN is lacking in his file.
    let card = PayrollDetailsInput {
        payroll_card_number: Some(Some(CARD.to_owned())),
        ..where_paid(SalaryDestination::PayrollCard)
    };
    payroll_details::update(&ctx, &meta(), ids[2], &card)
        .await
        .unwrap();

    let lacking = w.export_as(&hr, &[C::Iban], true).await.unwrap();
    assert_eq!(lacking.codes(), ["E2"]);
    let everybody = w.export_as(&hr, &[C::Iban], false).await.unwrap();
    assert_eq!(everybody.codes(), ["E1", "E2", "E3"]);
    let cards = w
        .export_as(&hr, &[C::PayrollCardNumber, C::WorkPhoneExtension], true)
        .await
        .unwrap();
    assert!(
        cards.codes().is_empty(),
        "E3 has his card; an extension never counts"
    );

    // The filters of the list narrow the file like the list.
    let filter = EmployeeFilter {
        q: Some("E3".to_owned()),
        ..EmployeeFilter::default()
    };
    let options = FileUpdateExport {
        columns: vec![C::SalaryDestination],
        lacking_only: false,
    };
    let file = file_update::export(&ctx, &meta(), &filter, &options)
        .await
        .unwrap();
    assert!(file.file_name.starts_with("employee-file-update-20"));
    let found = Book::open(&file.bytes);
    assert_eq!(found.codes(), ["E3"]);
    assert_eq!(found.get("E3", C::SalaryDestination), "بطاقة رواتب");
    // Every export is audited with its columns and its count, never a value.
    let detail: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'people.employee_file_update.export' \
         ORDER BY occurred_at, id",
    )
    .bind(w.a.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *w.read().await)
    .await
    .unwrap();
    assert_eq!(detail.len(), 4);
    assert_eq!(detail[0]["columns"], serde_json::json!(["IBAN"]));
    assert_eq!(detail[0]["row_count"], 1);
    assert_eq!(detail[0]["lacking_only"], true);

    // A file that is none is refused as a whole, before any row.
    for (bytes, code) in [
        (Vec::new(), ErrorCode::ValidationFailed),
        (b"a,b\n".to_vec(), ErrorCode::UnsupportedMediaType),
    ] {
        let error = file_update::check(&ctx, &meta(), bytes, &NothingFollows)
            .await
            .unwrap_err();
        assert_eq!(error.code, code);
        assert_eq!(error.details[0].field, "file");
    }
    w.db.drop_database().await;
}
