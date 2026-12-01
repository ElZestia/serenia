# Spec Delta

## Purpose

Reduces the chance of committing real tokens and passwords to a synced repository. It warns before Sync commits literal secrets, and moves literal secrets into secret variables when importing.

## ADDED Requirements

### Requirement: What counts as a literal secret
A literal secret SHALL be a non-empty value with no `{{` in any of these fields:
- a Bearer token
- a Basic password
- an API key value
- the value of an `Authorization`, `Cookie` or `X-API-Key` header (names case-insensitive)

#### Scenario: Variable reference is fine
- **WHEN** a Bearer token is `{{token}}`
- **THEN** it is not a literal secret

#### Scenario: Partial reference is fine
- **WHEN** an Authorization header is `Bearer {{token}}`
- **THEN** it is not a literal secret

#### Scenario: Literal token
- **WHEN** a Bearer token is `sk_live_123`
- **THEN** it is a literal secret

### Requirement: Warning before Sync commits secrets
Before committing, Sync SHALL scan changed request, folder and collection files for literal secrets. If any are found, it SHALL list each file and field and offer Commit anyway or Cancel.

#### Scenario: Literal token in a changed request
- **WHEN** a changed request has Bearer token `abc` and the user presses Sync
- **THEN** the warning lists that file with field `auth.token` before anything is committed

#### Scenario: Cancel
- **WHEN** the user chooses Cancel in the warning
- **THEN** no commit is made

#### Scenario: Unchanged files are not rescanned
- **WHEN** an unchanged, already-committed request contains a literal token
- **THEN** Sync does not warn about it

### Requirement: Secrets moved on import
Every importer, including curl paste, SHALL move each literal secret into a new secret variable of the selected environment and replace the field with `{{name}}`. If no environment exists, one named `default` SHALL be created.

#### Scenario: Pasted curl with bearer token
- **WHEN** the user pastes `curl -H 'Authorization: Bearer abc' https://x`
- **THEN** the request uses Bearer auth `{{token}}` and the environment has secret `token` = `abc`

#### Scenario: Postman request with literal API key
- **WHEN** an imported Postman request has API key value `k123`
- **THEN** the value becomes `{{apiKey}}` and the environment has secret `apiKey` = `k123`

### Requirement: Secret variable names
Moved secrets SHALL be named by field:
- `token` for a Bearer token
- `password` for a Basic password
- `apiKey` for an API key value or `X-API-Key` header
- `authorization` for an Authorization header
- `cookie` for a Cookie header

A name already used in the environment SHALL get the next free numeric suffix (`token2`, `token3`…).

#### Scenario: Name already taken
- **WHEN** the environment already has `token` and an import moves another bearer token
- **THEN** the new variable is named `token2`

### Requirement: Import summary lists moved secrets
After any import, the summary SHALL list every secret that was moved and the variable name it moved to.

#### Scenario: Summary
- **WHEN** an import moves two secrets
- **THEN** the summary shows two lines naming `{{token}}` and `{{apiKey}}`
