# Datropix HR

Cloud HR platform for companies in Saudi Arabia (working name). Multi-tenant from day one.

- **Planning, rules and status:** [`ai-workspace/`](ai-workspace/) — start at
  [`ai-workspace/START_HERE.md`](ai-workspace/START_HERE.md). Current phase: `ai-workspace/STATUS.md`.
- **AI agents:** read [`CLAUDE.md`](CLAUDE.md) / [`AGENTS.md`](AGENTS.md) first.
- **Repository layout:** [`ai-workspace/architecture/repo-structure.md`](ai-workspace/architecture/repo-structure.md)
  (every top-level folder has a README saying what goes there and who owns it).

> Status: Phase 1 engineering foundation. What runs today: the API (`/health`, `/openapi.json`), the
> worker skeleton, the database migrations and the web shell. Set up the machine once ("Windows setup"),
> then follow "Run it locally".

## Layout (top level)

| Folder | What | Owner |
|--------|------|-------|
| `ai-workspace/` | planning & governance (no code) | claude-orch |
| `contracts/` | `openapi.yaml` — the API contract | claude-backend |
| `backend/` | Rust + Axum workspace | claude-backend |
| `browser-runner/` | Playwright TS sidecar (ADR-0011) | claude-connectors |
| `web/` | React + Vite + TypeScript | claude-web |
| `mobile/` | Expo app (Phase 5) | claude-mobile |
| `packages/` | shared TS: api-client, i18n, design-tokens, date-utils | claude-web |
| `infra/` | IaC, docker compose, deploy, monitoring | claude-devops |
| `docs/` | user guide | claude-orch |
| `.github/workflows/` | CI — created by T-0013 (pushing it needs a token with the GitHub `workflow` scope) | claude-devops |

## Windows setup (fresh machine)

Run commands in PowerShell. Install tools once; versions are pinned by files in this repo.

1. **Git** — <https://git-scm.com/download/win> (or `winget install --id Git.Git -e`).
   Set your identity once: `git config --global user.name "..."` and `git config --global user.email "..."`.
2. **Clone outside OneDrive** (OneDrive sync breaks `target/` and `node_modules/` — ADR-0003):
   ```powershell
   mkdir C:\dev -Force
   cd C:\dev
   git clone https://github.com/mohaxnan/Datropix_HR.git
   cd Datropix_HR
   ```
   The repository is public. Write access: ask the Owner. `gh auth login` (GitHub CLI,
   `winget install --id GitHub.cli -e`) is the easiest way to authenticate.
3. **Node.js 24 LTS** — version pinned in [`.nvmrc`](.nvmrc).
   - Either install Node 24 LTS from <https://nodejs.org/> (or `winget install --id OpenJS.NodeJS.LTS -e`
     while 24 is the LTS line),
   - or use nvm-windows (`winget install --id CoreyButler.NVMforWindows -e`), then `nvm install 24` and `nvm use 24`.
   - Check: `node --version` prints `v24.x`.
4. **Rust (stable) via rustup** — toolchain pinned in [`rust-toolchain.toml`](rust-toolchain.toml)
   (Rust `1.100.1` + `rustfmt` + `clippy`; bumped deliberately in its own commit).
   - Rust on Windows needs the MSVC linker: install **Visual Studio Build Tools** with the
     "Desktop development with C++" workload
     (`winget install --id Microsoft.VisualStudio.2022.BuildTools -e`, then pick the workload in the installer).
   - Install rustup: `winget install --id Rustlang.Rustup -e` (or download `rustup-init.exe` from
     <https://rustup.rs/>) and accept the default `x86_64-pc-windows-msvc` host.
   - Open a NEW terminal, `cd C:\dev\Datropix_HR`, then run `rustup show` — rustup reads
     `rust-toolchain.toml` and installs the pinned toolchain and components automatically.
   - Check: `cargo --version`, `cargo fmt --version`, `cargo clippy --version`.
5. **JavaScript dependencies** — from the repo root: `npm ci` (exact versions from the committed `package-lock.json`;
   npm workspaces: `web`, `packages/*`). Use `npm install` only when you change dependencies, and commit the updated lock.
6. **Environment file** — `Copy-Item .env.example .env`, then fill local values. `.env` is gitignored.
7. **Docker Desktop** (needed now: it runs the local PostgreSQL):
   <https://www.docker.com/products/docker-desktop/> (or `winget install --id Docker.DockerDesktop -e`),
   with the WSL 2 backend enabled. Start it before "Run it locally".

Editor: any editor that honours [`.editorconfig`](.editorconfig) (UTF-8, LF, 2 spaces; 4 for Rust).

## One-command demo · تجربة كاملة بأمر واحد

**English.** After "Windows setup" (Git, Rust, Node 24, Docker Desktop running), from the repo root:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\demo-up.ps1     # or, in Git Bash: bash scripts/demo-up.sh
powershell -ExecutionPolicy Bypass -File scripts\demo-down.ps1   # stop + wipe (clean synthetic data next time)
```

It starts PostgreSQL + migrations, Keycloak with the Arabic login, the API and the web app, and seeds one **synthetic**
company (two legal entities, users `tenant.admin` = owner and `employee.demo`). It prints the web address
(default <http://localhost:5180>). Passwords are generated into `infra/docker/demo/.env` (gitignored, never printed).
Needs about 3 GB of RAM while running (budget 6 GB). Details, ports, troubleshooting: [`infra/docker/demo/README.md`](infra/docker/demo/README.md).

**عربي.** بعد تجهيز الجهاز (Git و Rust و Node 24 و Docker Desktop شغّال)، من مجلد المشروع:
شغّل `scripts\demo-up.ps1` (أو `bash scripts/demo-up.sh`) — يشغّل قاعدة البيانات وKeycloak بصفحة دخول عربية والـAPI
وواجهة الويب، ويضيف شركة **وهمية** فيها منشأتان ومستخدمان: `tenant.admin` (مالك الشركة) و`employee.demo` (موظف).
يطبع رابط الواجهة (افتراضياً <http://localhost:5180>). كلمات المرور تُولَّد في الملف `infra/docker/demo/.env`
(لا يُرفع إلى GitHub ولا تُطبع على الشاشة). أول دخول لـ`tenant.admin` يطلب إعداد رمز التحقق (تطبيق مصادقة على الجوال).
للإيقاف ومسح البيانات: `scripts\demo-down.ps1`. يحتاج تقريباً 3 جيجابايت ذاكرة أثناء التشغيل (الحد 6).

## Run it locally

From the repo root in PowerShell, after "Windows setup". Details and troubleshooting:
[`backend/README.md`](backend/README.md) "Run it locally". Synthetic data only.

```powershell
docker compose -f infra/docker/docker-compose.yml up -d --wait   # PostgreSQL 17 on 127.0.0.1:55432 + roles + database
Copy-Item .env.example .env                                      # once; local placeholders match the compose database
# cargo does not read .env: load it into THIS terminal (repeat in every new terminal)
Get-Content .env | Where-Object { $_ -match '^[A-Z][A-Z0-9_]*=' } |
  ForEach-Object { $name, $value = $_ -split '=', 2; Set-Item "env:$name" $value }
cd backend
cargo run -p db --bin migrate                                    # "database schema is up to date"
cargo run -p api                                                 # http://127.0.0.1:8080/health → 200, "database":"OK"
```

Web app (second terminal, repo root): `npm ci` once, then `npm run dev -w @datropix/web` (it forwards `/health`
and `/v1` to the API; see [`web/README.md`](web/README.md)). Stop: Ctrl+C, then
`docker compose -f infra/docker/docker-compose.yml down` (`-v` also wipes the database).
Container images of the API and worker: [`backend/DOCKER.md`](backend/DOCKER.md).

## Environment variables — append-only rule

[`.env.example`](.env.example) lists every environment variable with a safe placeholder and a
one-line comment. **Any task card that adds a variable appends it to `.env.example` in the same
change** (under a header naming the card). This is append-only and needs no file lock; do not
reorder, rename or delete existing entries without claude-orch approval. Real values live only in
your local `.env` or the secret store — never in git.

## Working rules (short)

- One branch per task: `task/T-XXXX-short-slug`; commit messages start with the task ID.
- Merge to `main` only after CI is green, an independent review approves, and the card is in `done/`.
- Never commit secrets, real personal data, or any third-party credentials, cookies or tokens.
- This repo is public: sensitive knowledge stays in the private companion repo — see `ai-workspace/PRIVATE-REPO.md`.
- Full rules: `ai-workspace/CONSTRAINTS.md`, `ai-workspace/PROTOCOL.md`, `ai-workspace/QUALITY.md`.
