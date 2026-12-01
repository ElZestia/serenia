# Spec Delta

## Purpose

Keeps a project's repository in step with its remote through one Sync button, so the same collections are available on every machine, without ever losing the user's local work.

## ADDED Requirements

### Requirement: Sync operation
Sync SHALL stage all changes, commit them (if any) with the message `Sync <hostname> <UTC timestamp>`, pull with rebase when an upstream exists, then push. It uses the user's installed git.

#### Scenario: Local edits
- **WHEN** the user edited a request and presses Sync with a reachable remote
- **THEN** the change is committed with a `Sync …` message and pushed to the remote

#### Scenario: Teammate changes only
- **WHEN** the user has no local changes and a teammate pushed new requests
- **THEN** Sync creates no commit and the teammate's requests appear in the tree

### Requirement: First push sets upstream
When the branch has no upstream but an `origin` remote exists, Sync SHALL push and set the upstream.

#### Scenario: Freshly added remote
- **WHEN** the user added `origin` outside the app to a project created with New
- **THEN** Sync pushes the branch and later Syncs pull from it

### Requirement: No remote
When the repository has no remote, Sync SHALL only commit.

#### Scenario: Local-only project
- **WHEN** the project has no remote and has changes
- **THEN** Sync commits them and reports that nothing was pushed

### Requirement: Conflicts stop cleanly
If pulling with rebase conflicts, Sync SHALL abort the rebase, keep the user's local commit, list the conflicting files, and tell the user to resolve them in their own git tool.

#### Scenario: Same line edited on two machines
- **WHEN** the user and a teammate changed the same line of a request and the teammate synced first
- **THEN** Sync shows the conflicting file, no rebase is left in progress, and the user's commit still contains their edit

### Requirement: Git errors are shown and never hang
Git failures SHALL be shown with git's own message, and Sync SHALL never wait for a credential prompt. Failures include git missing, offline, bad credentials and an unreachable remote. Local commits made before the failure SHALL be kept.

#### Scenario: Unreachable remote
- **WHEN** the remote cannot be reached
- **THEN** Sync ends with git's error message and the local commit exists

#### Scenario: Git not installed
- **WHEN** git is not on the PATH
- **THEN** Sync shows "git is not installed or not on PATH"

### Requirement: Unsaved tabs warning
If any tab has unsaved changes when Sync is pressed, the app SHALL warn that those edits will not be included and let the user continue or cancel.

#### Scenario: Unsaved tab
- **WHEN** one tab is unsaved and the user presses Sync
- **THEN** a warning says 1 unsaved tab won't be included, with Sync anyway and Cancel

### Requirement: Refresh after Sync
After a successful Sync the app SHALL reload the project from disk, refresh open tabs, and record the time as the project's last synced time.

#### Scenario: Last synced updates
- **WHEN** Sync succeeds
- **THEN** the project list shows "just now" as Last synced for that project

### Requirement: Sync runs in the background
Sync SHALL NOT freeze the interface; the Sync button SHALL show progress until it finishes.

#### Scenario: Slow network
- **WHEN** a push takes several seconds
- **THEN** the user can still switch tabs and read responses while Sync shows progress
