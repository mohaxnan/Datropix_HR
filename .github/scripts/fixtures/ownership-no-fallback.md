# Fixture for touched-areas.test.mjs: an OWNERSHIP table WITHOUT the `**` fallback row,
so a path outside these rows has no owner and the CLI must fail.

| Path pattern | Owner | Second reviewer |
|--------------|-------|-----------------|
| backend/** | claude-backend | claude-qa |
| .github/** | claude-devops | claude-security |
