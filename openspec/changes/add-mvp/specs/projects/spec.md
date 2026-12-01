# Spec Delta

## Purpose

The app's first screen: the list of projects the user works with. Each project is a git repo dedicated to the app, and the list is where projects are added, found, opened and removed.

## ADDED Requirements

### Requirement: Project list
The app SHALL open on a project list with Name, Location, Status and Last synced columns. Projects SHALL be sorted with the most recently opened first, and the list SHALL scroll when it is taller than the window.

#### Scenario: Many projects
- **WHEN** the user has more projects than fit in the window
- **THEN** the list scrolls while the header, search box and action buttons stay visible

#### Scenario: Ordering
- **WHEN** the user opens project B after project A
- **THEN** B appears above A the next time the project list is shown

### Requirement: Project search
The project list SHALL have a search box that filters projects by name or folder path, case-insensitively, as the user types.

#### Scenario: Filter by name
- **WHEN** the user types "pay" and projects "payments-api" and "internal-tools" exist
- **THEN** only "payments-api" is listed

#### Scenario: No match
- **WHEN** the search matches no project
- **THEN** the list shows "No projects match"

### Requirement: Project status
Each project row SHALL show whether it has local changes not yet synced, is synced, or has no remote. The status comes from the local repository only, with no network access.

#### Scenario: Unsynced changes
- **WHEN** a project has uncommitted changes or local commits ahead of its upstream
- **THEN** its row shows a "changes" status

#### Scenario: No remote
- **WHEN** a project's repository has no remote configured
- **THEN** its row shows "no remote"

### Requirement: Clone a project
The user SHALL be able to add a project by giving a remote git URL and a destination folder. The app clones the repository using the user's installed git and adds it to the list.

#### Scenario: Successful clone
- **WHEN** the user clones a reachable repository into an empty folder
- **THEN** the project appears in the list and can be opened

#### Scenario: Clone fails
- **WHEN** git reports an error (bad URL, no access, offline)
- **THEN** the app shows git's error message verbatim and does not add the project

### Requirement: Create a new project
The user SHALL be able to create a project in a chosen folder. The app initializes a git repository there and adds the project to the list; a remote can be added later outside the app.

#### Scenario: New project
- **WHEN** the user chooses an empty folder and confirms New
- **THEN** the folder becomes a git repository containing the app's ignore and line-ending files, and the project is listed

### Requirement: Open an existing project
The user SHALL be able to add a folder that is already a git repository, such as a clone made on this machine earlier.

#### Scenario: Open a repository folder
- **WHEN** the user picks a folder that contains a git repository
- **THEN** the project is added to the list

#### Scenario: Folder is not a repository
- **WHEN** the user picks a folder without a git repository
- **THEN** the app shows "Not a git repository" and does not add it

### Requirement: Remove a project from the list
The user SHALL be able to remove a project from the list without deleting any files on disk.

#### Scenario: Remove
- **WHEN** the user chooses Remove from list on a project
- **THEN** the project disappears from the list and its folder is left untouched

### Requirement: Project list persistence
The project list, each project's last selected environment, open tabs and last sync time SHALL be stored locally in the OS configuration directory, never in a project repository. A corrupt state file SHALL NOT prevent the app from starting.

#### Scenario: Restart
- **WHEN** the user quits and restarts the app
- **THEN** the same projects are listed in the same order

#### Scenario: Corrupt state file
- **WHEN** the state file cannot be parsed
- **THEN** the app starts with an empty list and keeps the unreadable file as a backup
