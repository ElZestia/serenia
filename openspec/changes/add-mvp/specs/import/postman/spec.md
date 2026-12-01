# Spec Delta

## Purpose

Brings existing Postman collections and environments into a project, so a user can move their work from Postman without re-creating requests by hand.

## ADDED Requirements

### Requirement: Import entry point
The workspace Import action SHALL accept a chosen file or pasted text, detect whether it is a Postman collection, a Postman environment, an OpenAPI spec or a curl command, and run the matching importer. Unrecognized input SHALL be rejected with a message.

#### Scenario: Unknown file
- **WHEN** the user imports a file that is none of the supported formats
- **THEN** the app says the format was not recognized and changes nothing

### Requirement: Collection structure
A Postman v2.0 or v2.1 collection SHALL become a new collection in the current project, keeping:
- the collection name
- the folder hierarchy and the order of folders and requests
- collection variables

#### Scenario: Nested folders
- **WHEN** a collection has folder "Users" containing folder "Admin" containing request "List admins"
- **THEN** the imported tree has the same nesting and order

### Requirement: Requests
Each imported request SHALL keep:
- method, URL, query params and headers, including which are disabled
- raw, urlencoded, form-data (text and file fields) and binary bodies
- Bearer, Basic and API key auth on the request, its folders and the collection

Postman `{{var}}` references SHALL be kept as-is.

#### Scenario: Form-data file field
- **WHEN** a request has a form-data file field with source path `/tmp/a.png`
- **THEN** the imported request has a form-data file row with path `/tmp/a.png`

#### Scenario: Collection auth
- **WHEN** the collection uses Bearer `{{token}}`
- **THEN** the imported collection uses Bearer `{{token}}` and requests set to inherit use it

### Requirement: Dropped features are reported
Parts of a Postman collection the app does not support (scripts, tests, unsupported auth types) SHALL be skipped. The import summary SHALL name each one and the request or folder it came from.

#### Scenario: Pre-request script
- **WHEN** request "Create charge" has a pre-request script
- **THEN** the summary contains `Dropped pre-request script in "Create charge"`

### Requirement: Environment import
A Postman environment file SHALL become a project environment with the same name and variables. Variables of Postman type `secret` SHALL be marked secret.

#### Scenario: Secret type
- **WHEN** a Postman environment has variable `token` of type `secret`
- **THEN** the imported environment's `token` is secret and its value is stored only in the git-ignored secret file
