# Spec Delta

## Purpose

Sends the request being edited, including every supported body type and file uploads, and shows the response in a form the user can read without the app freezing.

## ADDED Requirements

### Requirement: Method, URL and query params
A request SHALL have a method (GET, POST, PUT, PATCH, DELETE, HEAD, OPTIONS), a URL and a list of query params. Enabled params SHALL be appended to the URL when sending; disabled params SHALL be kept but not sent.

#### Scenario: Enabled and disabled params
- **WHEN** the URL is `https://x/items?a=1`, param `b=2` is enabled and `c=3` is disabled
- **THEN** the request goes to `https://x/items?a=1&b=2`

### Requirement: Headers
Enabled headers SHALL be sent; disabled headers SHALL be kept but not sent.

#### Scenario: Disabled header
- **WHEN** header `X-Debug: 1` is disabled
- **THEN** the request is sent without `X-Debug`

### Requirement: Body types
A request body SHALL be one of:
- none
- raw text with a content type (JSON, Text or XML)
- x-www-form-urlencoded fields
- multipart form-data
- binary file

The matching `Content-Type` SHALL be set unless the user set one.

#### Scenario: Urlencoded body
- **WHEN** the body has fields `a=1` and `b=two words`
- **THEN** the request body is `a=1&b=two+words` with content type `application/x-www-form-urlencoded`

### Requirement: Multipart form-data with files
Form-data rows SHALL each be a text value or a file, with an optional content type (otherwise guessed from the file extension). Files SHALL be picked with the OS file dialog and streamed from disk when sending.

#### Scenario: File and text fields
- **WHEN** form-data has file field `avatar` = `uploads/a.png` and text field `caption` = `hi`
- **THEN** the request is multipart with a part `avatar` carrying the file's bytes and filename `a.png`, and a part `caption` = `hi`

### Requirement: Binary file body
A binary body SHALL send one file's bytes as the whole request body. The content type comes from the file extension unless the user set a `Content-Type` header.

#### Scenario: PNG upload
- **WHEN** the binary body is `photo.png` and no Content-Type header is set
- **THEN** the body is the file's bytes and Content-Type is `image/png`

### Requirement: File paths across machines
A chosen file inside the project repository SHALL be stored as a repo-relative path with `/` separators. A file outside the repository SHALL be stored as the absolute path chosen. File paths SHALL accept `{{variables}}`.

#### Scenario: File inside the repo
- **WHEN** the user picks `<repo>/uploads/a.png`
- **THEN** the request stores `uploads/a.png` and it resolves correctly on another machine's clone

#### Scenario: Variable path
- **WHEN** a file path is `{{uploads}}/thumb.jpg` and `uploads` is `/Users/me/pics`
- **THEN** the file `/Users/me/pics/thumb.jpg` is sent

### Requirement: Missing files block sending
If any enabled file path does not exist after substitution, the row SHALL show a warning, and Send SHALL show `File not found: <path>` without sending anything.

#### Scenario: Missing upload
- **WHEN** an enabled form-data file row points to a file that does not exist
- **THEN** no request is sent and the response area shows `File not found: <that path>`

### Requirement: Timeout and cancel
Requests SHALL time out after 30 seconds with an error shown in the response area. While a request is pending, Send SHALL become Cancel; cancelling SHALL discard the eventual response.

#### Scenario: Cancel
- **WHEN** the user presses Cancel on a pending request
- **THEN** the tab returns to the ready state and a late response is never shown

### Requirement: Response display
The response area SHALL show:
- status code and reason, coloured by class (2xx success, 3xx/4xx warning, 5xx or a network error danger)
- elapsed time in milliseconds
- size, human-readable
- a Body view and a Headers view

#### Scenario: Successful response
- **WHEN** the server returns 200 with a 3,174-byte body after 142 ms
- **THEN** the response area shows `200 OK`, `142 ms` and `3.1 KB`

### Requirement: Response body formatting
A body that parses as JSON SHALL be shown pretty-printed. Other UTF-8 text SHALL be shown as-is. A body that is not valid UTF-8 SHALL be summarized as `Binary response, <size> bytes`. Text over 2 MB SHALL be truncated with a note giving the total size.

#### Scenario: JSON body
- **WHEN** the body is `{"a":1}`
- **THEN** it is shown on three lines, indented

#### Scenario: Binary body
- **WHEN** the body is a PNG image
- **THEN** the Body view shows `Binary response, <size> bytes` and the app stays responsive

#### Scenario: Huge text body
- **WHEN** the body is 3 MB of text
- **THEN** the first 2 MB is shown followed by `… truncated (3145728 bytes total)`

### Requirement: Responses are not persisted
Responses SHALL be kept in memory per tab and SHALL NOT be written to the repository.

#### Scenario: After Sync
- **WHEN** the user syncs after sending requests
- **THEN** no response data is committed
