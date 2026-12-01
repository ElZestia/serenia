# Spec Delta

## Purpose

Turns a curl command, typically copied from browser dev tools or API docs, into an editable request by pasting it into the URL bar or the Import dialog.

## ADDED Requirements

### Requirement: Paste into URL bar
Pasting text that starts with `curl` into the URL bar SHALL replace the current tab's request with the parsed request instead of inserting the text.

#### Scenario: Paste curl
- **WHEN** the user pastes `curl https://api.x.com/v1/items -H 'Accept: application/json'` into the URL bar
- **THEN** the tab's method is GET, its URL is `https://api.x.com/v1/items`, and it has header `Accept: application/json`

### Requirement: Supported syntax
The parser SHALL accept bash-style curl with single or double quotes and `\` line continuations. It SHALL read the URL (positional or `--url`) and the flags `-X/--request`, `-H/--header`, `-d/--data/--data-raw/--data-binary/--data-urlencode`, `-F/--form`, `-u/--user` and `-G`.

#### Scenario: Multi-line command
- **WHEN** the command spans lines joined with `\` and newlines
- **THEN** it parses the same as the single-line form

### Requirement: Ignored flags
Flags that do not change the request SHALL be ignored without error: `--compressed`, `-L/--location`, `-s/--silent`, `-S`, `-k/--insecure`, `-i`, `-v`.

#### Scenario: Browser copy with --compressed
- **WHEN** the command ends with `--compressed`
- **THEN** the request parses and `--compressed` does not appear anywhere in it

### Requirement: Method inference
Without `-X`, a command with data SHALL be POST and a command without data SHALL be GET. With `-G`, data SHALL become query params and the method SHALL be GET.

#### Scenario: Data implies POST
- **WHEN** the command has `-d '{"a":1}'` and no `-X`
- **THEN** the method is POST

#### Scenario: -G moves data to params
- **WHEN** the command has `-G -d a=1 -d b=2`
- **THEN** the method is GET, params are `a=1` and `b=2`, and there is no body

### Requirement: Body mapping
Each kind of data SHALL map to a body type:
- `-d` data with a `Content-Type` header: a raw body with that type
- `-d` data shaped like `k=v&…` with no content type: urlencoded fields (repeated `-d` joined with `&`)
- `-F k=v` / `-F k=@path`: form-data text and file fields
- `--data-binary @path`: a binary body

#### Scenario: JSON body
- **WHEN** the command has `-H "Content-Type: application/json" -d '{"a":1}'`
- **THEN** the body is raw `application/json` with text `{"a":1}`

#### Scenario: Multipart with file
- **WHEN** the command has `-F avatar=@./a.png -F caption=hi`
- **THEN** the body is form-data with file `./a.png` and text `hi`

### Requirement: Auth mapping
`-u user:pass` SHALL become Basic auth. An `Authorization: Bearer <token>` header SHALL become Bearer auth and be removed from the header list. Literal secrets are then moved into variables as defined by secret-protection.

#### Scenario: Basic from -u
- **WHEN** the command has `-u alice:pw`
- **THEN** the request uses Basic auth with username `alice`

### Requirement: Rejected input
Text that does not start with `curl` SHALL be rejected with "Not a curl command". A Windows `cmd`-style copy (using `^` escapes) SHALL be rejected with a message asking for the bash copy format.

#### Scenario: cmd-style copy
- **WHEN** the pasted text contains `^"`
- **THEN** the app shows a message that only bash-style curl is supported and suggests "Copy as cURL (bash)"
