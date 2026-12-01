# Spec Delta

## ADDED Requirements

### Requirement: Auth type picker
The auth type SHALL be chosen from a dropdown that opens on click and lists every type allowed for the item, closing when a type is chosen or the user clicks away. The chosen type's fields SHALL appear next to the picker, each with its label.

#### Scenario: Pick API key in one choice
- **WHEN** a request's auth is Inherit and the user opens the auth type dropdown and chooses API key
- **THEN** the type is API key and Key and Value fields are shown, without stepping through other types

#### Scenario: Dismiss without choosing
- **WHEN** the user opens the dropdown and clicks elsewhere
- **THEN** the dropdown closes and the auth type is unchanged
