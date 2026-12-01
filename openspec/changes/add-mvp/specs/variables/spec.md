# Spec Delta

## Purpose

Lets requests use `{{name}}` placeholders whose values come from collection variables and a selectable environment, keeping secret values out of the repository.

## ADDED Requirements

### Requirement: Placeholder syntax
`{{name}}` placeholders SHALL be replaced in the URL, query params, headers, auth fields, raw and urlencoded bodies, form-data values and file paths, and binary file paths when a request is sent. Whitespace inside the braces SHALL be ignored.

#### Scenario: URL placeholder
- **WHEN** `baseUrl` is `https://api.dev` and the URL is `{{baseUrl}}/v1/items`
- **THEN** the request is sent to `https://api.dev/v1/items`

#### Scenario: Inner whitespace
- **WHEN** the URL contains `{{ baseUrl }}`
- **THEN** it resolves the same as `{{baseUrl}}`

### Requirement: Resolution order
A variable's value SHALL come from the selected environment's secret file first, then the selected environment, then the collection variables. Disabled collection variables SHALL be ignored.

#### Scenario: Environment overrides collection
- **WHEN** the collection defines `baseUrl=a` and the selected environment defines `baseUrl=b`
- **THEN** `{{baseUrl}}` resolves to `b`

### Requirement: No recursive substitution
Substitution SHALL happen in a single pass: a value that itself contains `{{other}}` SHALL be inserted literally.

#### Scenario: Value contains a placeholder
- **WHEN** `a` is `{{b}}` and `b` is `B`
- **THEN** `{{a}}` resolves to the literal text `{{b}}`

### Requirement: Unresolved placeholders
Unknown or malformed placeholders SHALL be left unchanged, listed to the user in the editor, and SHALL NOT block sending.

#### Scenario: Unknown variable
- **WHEN** a request uses `{{missing}}` and no source defines it
- **THEN** the editor lists `{{missing}}` as unresolved and Send still sends the text unchanged

#### Scenario: Malformed braces
- **WHEN** a value contains `x {{ y` or `{{}}`
- **THEN** the text is sent unchanged

### Requirement: Environment selection
The workspace SHALL offer an environment picker with "No environment" plus every environment in the project. The choice SHALL be remembered per project on this machine only.

#### Scenario: Remembered choice
- **WHEN** the user selects "Staging", leaves and reopens the project
- **THEN** "Staging" is still selected and nothing in the repository changed

### Requirement: Secret environment variables
An environment variable marked secret SHALL have its value stored only in that environment's `<name>.secret.toml` file. The variable's name and secret flag SHALL be stored in the committed environment file. Every project's ignore file SHALL exclude `*.secret.toml`.

#### Scenario: Secret is not committed
- **WHEN** the user saves environment Dev with secret variable `token` = `sk_live_1`
- **THEN** `environments/dev.toml` does not contain `sk_live_1`, `environments/dev.secret.toml` does, and git ignores the secret file

#### Scenario: Secret missing on another machine
- **WHEN** a teammate syncs a project whose environment declares a secret they have no secret file for
- **THEN** the variable resolves as unresolved until they set a value locally
