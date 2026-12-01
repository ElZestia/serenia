# Spec Delta

## Purpose

Gives requests, folders and collections auth settings that are applied automatically when sending, with inheritance so a whole folder or collection can share one setting.

## ADDED Requirements

### Requirement: Auth types
Requests, folders and collections SHALL support these auth types:
- Inherit
- No auth
- Bearer token
- Basic (username, password)
- API key (key, value, sent in a header or a query param)

New requests SHALL default to Inherit.

#### Scenario: New request default
- **WHEN** the user creates a new request
- **THEN** its auth type is Inherit

### Requirement: Inheritance
A request or folder set to Inherit SHALL use the nearest ancestor folder's auth that is not Inherit, else the collection's. A collection set to Inherit SHALL mean no auth. The editor SHALL show which ancestor the inherited auth comes from.

#### Scenario: Inherit from collection
- **WHEN** a request and its folders are Inherit and the collection uses Bearer `{{token}}`
- **THEN** the request is sent with that Bearer token and the editor says it comes from the collection

#### Scenario: Nearest folder wins
- **WHEN** the folder uses Basic and the collection uses Bearer
- **THEN** a request set to Inherit in that folder is sent with Basic auth

### Requirement: Applying auth
At send time, after variable substitution, auth SHALL be applied as follows:
- Bearer: `Authorization: Bearer <token>`
- Basic: `Authorization: Basic <base64(username:password)>`
- API key: the key and value as a header or a query param, as configured

#### Scenario: Basic encoding
- **WHEN** Basic auth is username `u` and password `p`
- **THEN** the request carries `Authorization: Basic dTpw`

#### Scenario: API key in query
- **WHEN** an API key `k`=`v` is configured for the query
- **THEN** the request URL contains `k=v` and no extra header is added

### Requirement: Explicit header wins
If the request already has an enabled `Authorization` header, Bearer and Basic auth SHALL NOT add a second one.

#### Scenario: Custom Authorization header
- **WHEN** a request has header `Authorization: Custom xyz` and inherits Bearer auth
- **THEN** exactly one Authorization header is sent, with value `Custom xyz`
