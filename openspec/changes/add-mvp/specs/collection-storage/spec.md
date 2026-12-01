# Spec Delta

## Purpose

Defines how a project's collections, folders and requests are stored in its repository and organized in the sidebar tree, so that changes produce small readable diffs and sync cleanly across machines and operating systems.

## ADDED Requirements

### Requirement: Repository layout
Each collection SHALL be a directory at the project root holding `_collection.toml`. Each folder SHALL be a subdirectory holding `_folder.toml`, nested without limit. Each request SHALL be one `.toml` file. Environments SHALL live in `environments/`.

#### Scenario: Nested folder on disk
- **WHEN** the user creates folder "Charges" inside collection "Payments API" and a request "List charges" in it
- **THEN** the repository contains `payments-api/_collection.toml`, `payments-api/charges/_folder.toml` and `payments-api/charges/list-charges.toml`

### Requirement: Human-readable request files
Request, folder and collection files SHALL be TOML. Multi-line request bodies SHALL be stored as multi-line strings, so diffs show changed lines.

#### Scenario: Body diff
- **WHEN** a user changes one line of a multi-line JSON body and saves
- **THEN** the file diff shows only that line as changed

### Requirement: Display names and file names
Items SHALL keep their display name inside their file. File and directory names SHALL be derived slugs that are valid on macOS, Windows and Linux and SHALL NOT collide with siblings.

#### Scenario: Characters illegal on Windows
- **WHEN** the user names a request `a:b*c?`
- **THEN** its file is named `a-b-c.toml` and the tree still shows `a:b*c?`

#### Scenario: Reserved Windows name
- **WHEN** the user names a folder `CON`
- **THEN** its directory is not named `con`

#### Scenario: Same name twice
- **WHEN** two requests in the same folder are both named "Get"
- **THEN** they are stored in two different files and both appear in the tree

### Requirement: Item order
Siblings SHALL appear in the order stored in their parent's metadata. Items missing from that order SHALL appear after it, alphabetically. Order entries with no matching item SHALL be ignored.

#### Scenario: Teammate adds a file
- **WHEN** a new request file arrives through Sync and is not in its folder's order
- **THEN** it appears after the ordered items, alphabetically among other unordered items

### Requirement: Tree editing
The user SHALL be able to create collections, folders and requests, and rename, duplicate (requests) and delete items from the sidebar tree. Deleting SHALL ask for confirmation.

#### Scenario: Rename keeps position
- **WHEN** the user renames "List charges" to "All charges"
- **THEN** the tree shows "All charges" in the same position and the old file no longer exists

#### Scenario: Delete folder
- **WHEN** the user confirms deleting a folder
- **THEN** the folder and every item in it are removed from disk and from the tree

#### Scenario: Duplicate request
- **WHEN** the user duplicates "Get customer"
- **THEN** a request "Get customer copy" with the same contents appears next to it

### Requirement: Unreadable files do not block a project
A file that cannot be parsed SHALL be shown as an error item in the tree, with the parse error available to the user. The rest of the project SHALL load normally.

#### Scenario: Conflict markers in a file
- **WHEN** a request file contains leftover git conflict markers
- **THEN** the project opens, that item shows an error indicator, and its siblings load normally

### Requirement: Unknown files are ignored
Files and directories the app does not recognize, and hidden directories, SHALL be ignored by the tree and left untouched.

#### Scenario: README in the repository
- **WHEN** the repository contains `README.md` at its root
- **THEN** the tree does not show it and the app never modifies it

### Requirement: Safe writes
Saving any file SHALL NOT leave a partially written file if the app is interrupted mid-write.

#### Scenario: Crash during save
- **WHEN** the app stops while saving a request
- **THEN** the request file contains either the previous or the new contents, never a mix

### Requirement: Visible creation controls
The sidebar SHALL always show buttons to create a request, a folder and a collection, and primary-modifier+T SHALL start a new request. Creating asks for a name and shows where the item will go: the last selected folder (or the selected request's folder), else the first collection. A blank name SHALL be rejected.

#### Scenario: New request in the selected folder
- **WHEN** the user selects folder "Charges" and creates a request named "List charges"
- **THEN** the request is saved in "Charges", appears under it in the tree and opens in a tab

#### Scenario: Blank name
- **WHEN** the user tries to create an item with an empty or whitespace-only name
- **THEN** nothing is created and the dialog stays open

### Requirement: Empty project onboarding
A project with no collections SHALL show a short getting-started panel in the main area with New request and New collection actions. Creating a request in a project with no collections SHALL first create a collection named "My Collection".

#### Scenario: First request in an empty project
- **WHEN** the user opens an empty project and creates a request named "Ping"
- **THEN** a collection "My Collection" is created containing "Ping", and "Ping" opens in a tab

### Requirement: Empty containers are listed
Collections and folders with no requests SHALL still appear in the sidebar tree, in their stored order.

#### Scenario: New empty collection
- **WHEN** the user creates collection "Admin API" and adds nothing to it
- **THEN** "Admin API" is listed in the tree
