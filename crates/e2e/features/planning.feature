Feature: Planning connections

  A connection can be severed, a new one drawn, and any of them annotated.
  Every markup lands in the project's plan, which persists after every act:
  the plan is the work order later handed to an agent. The plan holds on
  to the dependencies behind a connection, never to the boxes it happens to
  run between, so a markup stays where it was put whatever the picture
  opens or closes.

  Background:
    Given a Rust package "app" at "app" depending on "engine" at "engine"
    And a source file "app/src/lib.rs" containing:
      """
      use engine::Engine;
      """
    And a Rust package "engine" at "engine"
    And a source file "engine/src/lib.rs" containing:
      """
      pub struct Engine;
      """
    And a Go module "example.com/tools" at "tools"
    And a source file "tools/tools.go" containing:
      """
      package tools

      func Format() {}
      """
    When the project is inspected
    And the boundaries are viewed

  Scenario: Severing a connection marks it for removal
    When the connection from "app" to "engine" is severed
    Then the plan marks the connection from "app" to "engine" for removal
    And the saved plan equals the working plan

  Scenario: Severing a connection severs every dependency behind it
    When the connection from "app" to "engine" is severed
    And every boundary is opened
    Then the plan marks the connection from "app/Cargo.toml" to "engine" for removal
    And the plan marks the connection from "app/src/lib.rs" to "Engine in engine/src/lib.rs" for removal

  Scenario: A severed connection stays severed when the box it enters opens
    When the connection from "app" to "engine" is severed
    And the boundary "engine" is expanded
    Then a connection goes from "app" to "engine/src"
    And the plan marks the connection from "app" to "engine/src" for removal
    And the plan marks the connection from "app" to "engine" for removal
    And the saved plan equals the working plan

  Scenario: Drawing a connection proposes a new dependency
    When a connection is drawn from "tools" to "app"
    Then a connection goes from "tools" to "app"
    And the plan proposes a connection from "tools" to "app"
    And the saved plan equals the working plan

  Scenario: A drawn dependency stays drawn when the box it names opens
    When a connection is drawn from "tools" to "app"
    And the boundary "app" is expanded
    Then a connection goes from "tools" to "app"
    And the plan proposes a connection from "tools" to "app"

  Scenario: A drawn dependency stays drawn when the picture closes around it
    When every boundary is opened
    And a connection is drawn from "Format in tools/tools.go" to "app/src/lib.rs"
    And the boundaries are viewed
    Then a connection goes from "tools" to "app"
    And the plan proposes a connection from "tools" to "app"
    And the saved plan equals the working plan

  Scenario: Annotating a connection records the rationale
    When the connection from "app" to "engine" is annotated with "app must stop reaching into engine"
    Then the connection from "app" to "engine" carries the note "app must stop reaching into engine"
    And the saved plan equals the working plan

  Scenario: A note on a connection stays with the dependencies behind it when the picture opens
    When the connection from "app" to "engine" is annotated with "app must stop reaching into engine"
    And every boundary is opened
    Then the connection from "app/src/lib.rs" to "Engine in engine/src/lib.rs" carries the note "app must stop reaching into engine"
    And the connection from "app/Cargo.toml" to "engine" carries the note "app must stop reaching into engine"
