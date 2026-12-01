# Spec Delta

## ADDED Requirements

### Requirement: Folder variables
A folder SHALL be able to store variables, each with a name, value and enabled flag, in its committed folder file. Folder files written before this change SHALL load with no variables.

#### Scenario: Old folder file
- **WHEN** a project has a `_folder.toml` with no variables
- **THEN** the folder loads with an empty variable list and its auth unchanged

#### Scenario: Folder variable used when sending
- **WHEN** folder "Charges" defines `limit` = `20` and a request in it uses `?limit={{limit}}`
- **THEN** the request is sent with `?limit=20`

### Requirement: Environment editor table
The environment editor SHALL show variables as a table with a heading row (Name, Value, Secret), a Secret checkbox and a delete control on every filled row, and one blank row at the end. Typing SHALL NOT move columns or controls.

#### Scenario: Mark a variable secret
- **WHEN** the user ticks Secret on `token` and saves
- **THEN** `token`'s value goes to the environment's secret file, as in Secret environment variables

### Requirement: Environments page
The environments editor SHALL open as a page in the main area, in place of the request editor, not as a dialog. Save, Cancel and Delete SHALL be in the page header. Opening a request, a tab, or a collection or folder settings page SHALL close it without saving.

#### Scenario: Open environments
- **WHEN** the user chooses Environments in the toolbar
- **THEN** the main area shows the Environments page instead of the request editor

#### Scenario: Leave without saving
- **WHEN** the user changes a variable and then opens a request from the tree
- **THEN** the environments page closes and the change is not saved

## MODIFIED Requirements

### Requirement: Resolution order
A variable's value SHALL come from the nearest enclosing folder first, then each outer folder in turn, then the selected environment's secret file, then the selected environment, then the collection variables. Disabled collection and folder variables SHALL be ignored.

#### Scenario: Environment overrides collection
- **WHEN** the collection defines `baseUrl=a` and the selected environment defines `baseUrl=b`
- **THEN** `{{baseUrl}}` resolves to `b`

#### Scenario: Folder overrides environment
- **WHEN** the selected environment defines `baseUrl=b` and the request's folder defines `baseUrl=c`
- **THEN** `{{baseUrl}}` resolves to `c`

#### Scenario: Nearest folder wins
- **WHEN** folder "Payments" defines `limit=50` and its subfolder "Charges" defines `limit=20`
- **THEN** a request in "Charges" resolves `{{limit}}` to `20`

#### Scenario: Disabled folder variable
- **WHEN** the request's folder has `baseUrl=c` disabled and the environment defines `baseUrl=b`
- **THEN** `{{baseUrl}}` resolves to `b`
