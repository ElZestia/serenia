# Spec Delta

## Purpose

Creates a ready-to-use collection from an OpenAPI description of an API, so every documented endpoint becomes a request the user can send.

## ADDED Requirements

### Requirement: Supported input
OpenAPI 3.0 and 3.1 documents in JSON or YAML SHALL be importable. The collection SHALL be named after `info.title`.

#### Scenario: YAML spec
- **WHEN** the user imports a YAML OpenAPI 3.0 file titled "Petstore"
- **THEN** a collection "Petstore" is created

### Requirement: Folders from tags
Each tag SHALL become a folder holding the operations tagged with it (an operation's first tag). Untagged operations SHALL sit at the collection root.

#### Scenario: Tags and untagged
- **WHEN** a spec has operations tagged `pets` and `store` plus one untagged operation
- **THEN** the collection has folders `pets` and `store`, and the untagged request is at the root

### Requirement: Requests from operations
Each operation SHALL become a request:
- named by its `summary`, else its `operationId`, else `<METHOD> <path>`
- with URL `{{baseUrl}}` followed by the path, where each `{param}` becomes `{{param}}`

#### Scenario: Path parameter
- **WHEN** the spec has `GET /pets/{petId}` with summary "Get pet"
- **THEN** request "Get pet" has URL `{{baseUrl}}/pets/{{petId}}`

### Requirement: Parameters
Query and header parameters SHALL be added disabled. Each value SHALL be the parameter's example or schema example, else empty.

#### Scenario: Query param with example
- **WHEN** query param `limit` has example `20`
- **THEN** the request has a disabled param `limit` = `20`

### Requirement: Example bodies only
A request body SHALL be created only from the media type's `example` or first `examples` value, pretty-printed, with that media type as content type. Bodies SHALL NOT be generated from schemas.

#### Scenario: Example present
- **WHEN** `POST /pets` has a JSON request body example
- **THEN** the request has a raw JSON body equal to the example

#### Scenario: Schema only
- **WHEN** a request body has a schema but no example
- **THEN** the request body is empty

### Requirement: Server and security
The first server URL SHALL become the collection variable `baseUrl`. Security schemes SHALL map to collection auth: HTTP bearer to Bearer `{{token}}`, HTTP basic to Basic `{{username}}`/`{{password}}`, and API key to API key `{{apiKey}}`.

#### Scenario: Bearer security
- **WHEN** the spec declares an HTTP bearer scheme as its security
- **THEN** the collection auth is Bearer `{{token}}`

#### Scenario: No servers
- **WHEN** the spec has no `servers`
- **THEN** `baseUrl` is empty and the summary says `No servers in spec; set {{baseUrl}}`
