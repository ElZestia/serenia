# Spec Delta

## Purpose

Lets the user edit a collection's or folder's auth and variables on a full settings page in the main area, laid out like Bruno and Postman settings.

## ADDED Requirements

### Requirement: Settings page opens in the main area
Opening settings for a collection or folder SHALL replace the request editor in the main area with a settings page titled with the item's name and kind. The tab strip and sidebar SHALL stay visible.

#### Scenario: Open folder settings
- **WHEN** the user clicks folder "Charges" in the tree, or selects it and chooses Settings
- **THEN** the main area shows "Charges · Folder settings" with Auth and Variables tabs, Cancel and Save

#### Scenario: Open collection settings
- **WHEN** the user selects collection "Payments API" and chooses Settings
- **THEN** the main area shows "Payments API · Collection settings"

### Requirement: Leaving the settings page
Save SHALL write the auth and variables and close the page. Cancel, selecting a tab, or opening a request SHALL close the page without saving. After closing, the main area SHALL show the active request again.

#### Scenario: Cancel discards edits
- **WHEN** the user changes a folder variable and presses Cancel
- **THEN** the folder file on disk is unchanged and the request editor is shown

#### Scenario: Opening a request closes settings
- **WHEN** the settings page is open with unsaved edits and the user opens a request from the tree
- **THEN** the settings page closes, the edits are dropped and the request is shown

### Requirement: Settings Auth tab
The Auth tab SHALL offer the same auth types and fields as a request. A collection SHALL NOT offer Inherit. The tab SHALL explain that requests and folders inside that are set to Inherit use this auth.

#### Scenario: Collection has no Inherit
- **WHEN** the user opens the auth type dropdown on collection settings
- **THEN** Inherit is not listed

### Requirement: Settings Variables tab
The Variables tab SHALL show the item's variables in a variable table, for both collections and folders. It SHALL warn that these values are committed and secrets belong in an environment.

#### Scenario: Folder variables are editable
- **WHEN** the user adds `limit` = `20` on folder settings and presses Save
- **THEN** the folder's file stores `limit` = `20` and reopening settings shows it

### Requirement: Variable validation on save
Saving SHALL drop rows with both name and value blank, and SHALL refuse to save, showing the reason on the page, when a row has a value but no name or a name appears twice.

#### Scenario: Duplicate name
- **WHEN** the table has two rows named `baseUrl` and the user presses Save
- **THEN** nothing is written and the page shows "Variable baseUrl is listed twice"

### Requirement: Variable table layout
A variable table SHALL have a heading row (Name, Value), an enable checkbox per row, and fixed column widths. Every filled row SHALL show a delete control; one blank row SHALL always stay at the end for typing. Typing SHALL NOT move columns or controls.

#### Scenario: Stable row while typing
- **WHEN** the user types the first character into the trailing blank row
- **THEN** that row's columns keep their positions, a delete control appears in its reserved slot, and a new blank row is added below

#### Scenario: Disabled row
- **WHEN** the user unticks a row's checkbox
- **THEN** the row is shown dimmed and its variable is not used when sending
