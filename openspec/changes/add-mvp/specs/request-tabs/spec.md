# Spec Delta

## Purpose

Lets the user keep several requests open at once in tabs, edit them independently, and save or discard changes without losing work.

## ADDED Requirements

### Requirement: Open requests in tabs
Selecting a request in the tree SHALL open it in a tab, or focus its tab if it is already open.

#### Scenario: Open once
- **WHEN** the user selects the same request in the tree twice
- **THEN** exactly one tab for it exists and it is active

### Requirement: New untitled request
The user SHALL be able to open a new untitled request tab with a `+` button or the primary-modifier+T shortcut (⌘ on macOS, Ctrl elsewhere). Its first save SHALL ask for a collection or folder and a name.

#### Scenario: Save untitled
- **WHEN** the user edits an untitled tab, saves, picks a folder and names it "Ping"
- **THEN** a request "Ping" exists in that folder and the tab shows its name

### Requirement: Independent tabs
Each tab SHALL keep its own edits, response and in-flight request. Sending from one tab SHALL NOT block or change another tab.

#### Scenario: Two requests in flight
- **WHEN** a slow request is pending in tab A and the user sends from tab B
- **THEN** tab B's response appears without waiting for A, and A's response later appears only in A

### Requirement: Unsaved changes
A tab whose request differs from its saved file SHALL show an unsaved marker. The primary-modifier+S shortcut SHALL save the active tab.

#### Scenario: Edit and save
- **WHEN** the user edits a tab's URL
- **THEN** the tab shows the unsaved marker, and after primary-modifier+S the file has the new URL and the marker is gone

### Requirement: Closing an unsaved tab
Closing a tab with unsaved changes (✕ or primary-modifier+W) SHALL ask Save, Discard or Cancel.

#### Scenario: Discard
- **WHEN** the user closes an unsaved tab and chooses Discard
- **THEN** the tab closes and the file on disk is unchanged

#### Scenario: Cancel
- **WHEN** the user closes an unsaved tab and chooses Cancel
- **THEN** the tab stays open with its edits

### Requirement: Tab navigation
Ctrl+Tab and Ctrl+Shift+Tab SHALL activate the next and previous tab, wrapping around.

#### Scenario: Wrap around
- **WHEN** the last tab is active and the user presses Ctrl+Tab
- **THEN** the first tab becomes active

### Requirement: Restore open tabs
Each project's open tabs and active tab SHALL be restored when the project is opened again. Unsaved edits are not restored.

#### Scenario: Reopen project
- **WHEN** the user had three tabs open, returns to the project list and reopens the project
- **THEN** the same three tabs are open with the same tab active

### Requirement: Tabs follow tree changes
Renaming or moving a request SHALL update its open tab. Deleting a request or a folder SHALL close the tabs of the deleted requests.

#### Scenario: Delete folder with open tabs
- **WHEN** the user deletes a folder while two of its requests are open in tabs
- **THEN** both tabs close

### Requirement: Tabs after Sync
After a Sync reloads the project, tabs without unsaved changes SHALL show the latest file contents. Tabs with unsaved changes SHALL keep their edits. A tab whose file was deleted remotely SHALL be marked "deleted on disk", and saving it SHALL recreate the file.

#### Scenario: Teammate edited an open request
- **WHEN** Sync pulls a change to a request open in a tab with no unsaved changes
- **THEN** the tab shows the teammate's version

#### Scenario: Remote deletion
- **WHEN** Sync removes a request whose tab has unsaved changes
- **THEN** the tab keeps the edits, shows "deleted on disk", and saving writes the file again
