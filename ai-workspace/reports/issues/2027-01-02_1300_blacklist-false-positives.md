# Issue Report
Filed By:  claude-devops
Date:      2027-01-02   Time: 13:00
Severity:  P3 (minor)
Phase:     Phase 1
Related:   T-0292, T-0104
Status:    OPEN

## Description
Keycloak's password blacklist is a Bloom filter. With our 41 entries it refuses about 1 in 2,240 good passwords as "blacklisted". A real
user who meets this is told his password is too common although it is not; another password works. No listed password gets through.

## Affected Files
`infra/keycloak/realms/` (owner claude-security), `infra/modules/keycloak/ecs.tf`

## Proposed Fix
For claude-security to decide: set `KC_SPI_PASSWORD_POLICY__PASSWORD_BLACKLIST__FALSE_POSITIVE_PROBABILITY` (1e-12 gives about 1 in
18,000, measured outside Keycloak), or use a much longer list, or accept it. Lowering the value does not let any listed password through.
