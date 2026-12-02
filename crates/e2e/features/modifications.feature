Feature: Planning modifications of what stays

  An element that neither goes nor arrives can still change: renamed, split
  into several, merged into another, or reworked where it stands. A
  modification is an intent for whoever implements the plan, not a change
  to the architecture, so it redraws nothing and marks the element instead.
  Every modification lands in the project's plan, which persists after
  every act.

  Background:
    Given a Go module "example.com/app" at "app" depending on "example.com/engine"
    And a Go module "example.com/engine" at "engine"
    And a source file "engine/engine.go" containing:
      """
      package engine

      type Engine struct{}

      func Start() {}
      """
    And an npm package "@acme/web" at "web"
    And a source file "web/src/index.ts" containing:
      """
      export function render() {}
      """
    When the project is inspected
    And the boundaries are viewed

  Scenario: A rename records the name the element takes
    When the rename of "engine" to "motor" is planned
    Then the plan modifies "engine" by "rename to motor"
    And the saved plan equals the working plan

  Scenario: A rework is described by its note
    When the rework of "engine" is planned
    And the element "engine" is annotated with "the transport belongs elsewhere"
    Then the plan modifies "engine" by "rework"
    And the element "engine" carries the note "the transport belongs elsewhere"
    And the saved plan equals the working plan

  Scenario: A split names the elements the box becomes
    When the split of "web" into "web, admin" is planned
    Then the plan modifies "web" by "split into web, admin"
    And the saved plan equals the working plan

  Scenario: A merge names the element it folds into
    When the merge of "app" into "engine" is planned
    Then the plan modifies "app" by "merge into engine"
    And the plan leaves the connection from "app" to "engine" alone
    And the saved plan equals the working plan

  Scenario: A file and a declaration are modified like a directory
    When the boundary "engine" is expanded
    And the boundary "engine/engine.go" is expanded
    And the merge of "engine/engine.go" into "engine/go.mod" is planned
    And the rename of "Engine in engine/engine.go" to "Motor" is planned
    Then the plan modifies "engine/engine.go" by "merge into engine/go.mod"
    And the plan modifies "Engine in engine/engine.go" by "rename to Motor"
    And the plan modifies "engine" in no way
    And the saved plan equals the working plan

  Scenario: One element states one future
    When the rename of "engine" to "motor" is planned
    And the rework of "engine" is planned
    Then the plan modifies "engine" by "rework"

  Scenario: A modification redraws nothing
    When the rename of "engine" to "motor" is planned
    And the boundary "engine" is expanded
    Then the boundary "engine" is drawn as "engine"
    And the boundary "engine" contains "engine/engine.go"
    And a connection goes from "app" to "engine"

  Scenario: Discarding a modification clears the mark
    When the rename of "engine" to "motor" is planned
    And the modification of "engine" is discarded
    Then the plan modifies "engine" in no way
    And the saved plan equals the working plan

  Scenario: An element that exists only in the plan is changed, not modified
    When a "directory" named "gearbox" is planned inside "."
    And the rename of "gearbox" to "cogs" is attempted
    Then the plan modifies "gearbox" in no way
    And the boundary "gearbox" is drawn as "gearbox"
