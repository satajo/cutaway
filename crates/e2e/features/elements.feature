Feature: Planning whole elements

  A plan adds what the picture is made of - directories and files inside a
  directory, types and functions inside a file - and a planned element
  stands in the picture where it was added, under the path it is to be
  created at. A plan adds no mark. A box can be marked for removal together
  with everything inside it. Both land in the project's plan, which
  persists after every act: the plan is the work order later handed to an
  agent.

  Background:
    Given a Rust package "viewer" at "crates/viewer" depending on "engine" at "crates/engine"
    And a source file "crates/viewer/src/lib.rs" containing:
      """
      use engine::Engine;
      """
    And a Rust package "engine" at "crates/engine" depending on "util" at "crates/util"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub mod physics;
      use crate::physics::step;
      use util::clamp;
      pub struct Engine;
      """
    And a source file "crates/engine/src/physics.rs" containing:
      """
      pub fn step() {}
      """
    And a Rust package "util" at "crates/util"
    And a source file "crates/util/src/lib.rs" containing:
      """
      pub fn clamp() {}
      """
    And a Go module "example.com/tools" at "tools"
    And a source file "tools/tools.go" containing:
      """
      package tools

      type Formatter struct{}

      func Format() {}
      """
    When the project is inspected
    And the boundaries are viewed

  Scenario: A planned directory stands inside the directory it is planned in
    When the boundary "crates" is expanded
    And a "directory" named "render" is planned inside "crates"
    Then the boundary "crates" contains "crates/render"
    And the boundary "crates/render" is drawn as "render"
    And the plan proposes an element "crates/render"
    And the saved plan equals the working plan

  Scenario: A planned file is named by the path it is to be created at
    When the boundary "crates" is expanded
    And the boundary "crates/engine" is expanded
    And a "file" named "build.rs" is planned inside "crates/engine"
    Then the boundary "crates/engine" contains "crates/engine/build.rs"
    And the boundary "crates/engine/build.rs" is drawn as "build.rs"
    And the plan proposes an element "crates/engine/build.rs"
    And the saved plan equals the working plan

  Scenario: A planned type stands in its file and is named by its name there
    When every boundary is opened
    And a "type" named "Gearbox" is planned inside "crates/engine/src/lib.rs"
    And a connection is drawn from "crates/viewer/src/lib.rs" to "Gearbox in crates/engine/src/lib.rs"
    Then the boundary "crates/engine/src/lib.rs" contains "Gearbox in crates/engine/src/lib.rs"
    And the plan proposes an element "Gearbox in crates/engine/src/lib.rs"
    And the plan proposes a connection from "crates/viewer/src/lib.rs" to "Gearbox in crates/engine/src/lib.rs"
    And the saved plan equals the working plan

  Scenario: A planned function stands in the file it is planned in
    When the boundary "tools" is expanded
    And a "function" named "Lint" is planned inside "tools/tools.go"
    And the boundary "tools/tools.go" is expanded
    Then the boundary "tools/tools.go" contains "Lint in tools/tools.go"
    And the plan proposes an element "Lint in tools/tools.go"
    And the saved plan equals the working plan

  Scenario: The root box is planned on like any other
    When the element "." is annotated with "one workspace for every tool"
    And a "file" named "ARCHITECTURE.md" is planned inside "."
    Then the element "." carries the note "one workspace for every tool"
    And the boundary "." contains "ARCHITECTURE.md"
    And the plan proposes an element "ARCHITECTURE.md"
    And the saved plan equals the working plan

  Scenario: An element inside a planned directory can be planned in turn
    When the boundary "crates" is expanded
    And a "directory" named "gearbox" is planned inside "crates"
    And a "file" named "Cargo.toml" is planned inside "crates/gearbox"
    And a "directory" named "src" is planned inside "crates/gearbox"
    And the boundary "crates/gearbox" is expanded
    And a "file" named "lib.rs" is planned inside "crates/gearbox/src"
    And the boundary "crates/gearbox/src" is expanded
    And a "type" named "Gear" is planned inside "crates/gearbox/src/lib.rs"
    And the boundary "crates/gearbox/src/lib.rs" is expanded
    Then the boundary "crates/gearbox" contains "crates/gearbox/Cargo.toml"
    And the boundary "crates/gearbox" contains "crates/gearbox/src"
    And the boundary "crates/gearbox/src" contains "crates/gearbox/src/lib.rs"
    And the boundary "crates/gearbox/src/lib.rs" contains "Gear in crates/gearbox/src/lib.rs"
    And the plan proposes an element "Gear in crates/gearbox/src/lib.rs"
    And the saved plan equals the working plan

  Scenario: A plan adds no mark, not even with a manifest planned in the directory
    When the boundary "crates" is expanded
    And a "directory" named "gearbox" is planned inside "crates"
    And a "file" named "Cargo.toml" is planned inside "crates/gearbox"
    And the boundary "crates/gearbox" is expanded
    Then the boundary "crates/gearbox" contains "crates/gearbox/Cargo.toml"
    And the boundary "crates/gearbox" carries no marks
    And the boundary "crates/engine" carries the marks "rust crate engine"

  Scenario: A note says what a planned directory is meant to be
    When the boundary "crates" is expanded
    And a "directory" named "gearbox" is planned inside "crates"
    And the element "crates/gearbox" is annotated with "a Rust crate for the drive train"
    Then the element "crates/gearbox" carries the note "a Rust crate for the drive train"
    And the boundary "crates/gearbox" carries no marks
    And the saved plan equals the working plan

  Scenario: A kind its parent cannot hold is refused
    When the boundary "tools" is expanded
    And the boundary "tools/tools.go" is expanded
    And a "type" named "Linter" is attempted inside "tools"
    And a "file" named "notes.md" is attempted inside "tools/tools.go"
    And a "function" named "Run" is attempted inside "Formatter in tools/tools.go"
    Then the boundaries are "., crates, tools, tools/go.mod, tools/tools.go, Formatter in tools/tools.go, Format in tools/tools.go"
    And the boundary "Formatter in tools/tools.go" cannot be expanded

  Scenario: A directory or file name that is not one path segment is refused
    When the boundary "crates" is expanded
    And a "directory" named "a/b" is attempted inside "crates"
    And a "file" named ".." is attempted inside "."
    And a "file" named "." is attempted inside "crates"
    Then the boundaries are "., crates, crates/engine, crates/util, crates/viewer, tools"

  Scenario: An element is not planned where one already stands
    When the boundary "crates" is expanded
    And the boundary "crates/engine" is expanded
    And a "directory" named "render" is planned inside "crates"
    And a "file" named "Cargo.toml" is attempted inside "crates/engine"
    And a "directory" named "render" is attempted inside "crates"
    Then the boundaries are "., crates, crates/engine, crates/engine/Cargo.toml, crates/engine/src, crates/render, crates/util, crates/viewer, tools"
    And the plan proposes no element "crates/engine/Cargo.toml"
    And the plan proposes an element "crates/render"
    And the saved plan equals the working plan

  Scenario: Planning the removal of a box severs what crosses its border
    When the boundary "crates" is expanded
    And the removal of "crates/engine" is planned
    Then the plan marks "crates/engine" for removal
    And the plan marks the connection from "crates/viewer" to "crates/engine" for removal
    And the plan marks the connection from "crates/engine" to "crates/util" for removal
    And the saved plan equals the working plan

  Scenario: A planned removal takes everything inside the box and leaves what stays inside alone
    When the boundary "crates" is expanded
    And the removal of "crates/engine" is planned
    And every boundary is opened
    Then the plan marks "crates/engine/src/physics.rs" for removal
    And the plan marks "step in crates/engine/src/physics.rs" for removal
    And the plan marks the connection from "crates/viewer/src/lib.rs" to "Engine in crates/engine/src/lib.rs" for removal
    And the plan marks the connection from "crates/engine/src/lib.rs" to "clamp in crates/util/src/lib.rs" for removal
    And the plan leaves the connection from "crates/engine/src/lib.rs" to "step in crates/engine/src/physics.rs" alone
    And the plan does not mark "crates/viewer" for removal

  Scenario: Restoring a planned removal withdraws all of it
    When the boundary "crates" is expanded
    And the removal of "crates/engine" is planned
    And the removal of "crates/engine" is restored
    Then the plan does not mark "crates/engine" for removal
    And the plan leaves the connection from "crates/viewer" to "crates/engine" alone
    And the plan leaves the connection from "crates/engine" to "crates/util" alone
    And the saved plan equals the working plan

  Scenario: Removing a planned element erases its addition
    When the boundary "crates" is expanded
    And a "directory" named "gearbox" is planned inside "crates"
    And a "file" named "Cargo.toml" is planned inside "crates/gearbox"
    And a connection is drawn from "crates/viewer" to "crates/gearbox"
    And the removal of "crates/gearbox" is planned
    Then the boundaries are "., crates, crates/engine, crates/util, crates/viewer, tools"
    And no connection goes from "crates/viewer" to "crates/gearbox"
    And the saved plan equals the working plan

  Scenario: A connection drawn to a planned element holds when the picture closes around it
    When the boundary "crates" is expanded
    And the boundary "crates/engine" is expanded
    And a "file" named "build.rs" is planned inside "crates/engine"
    And a connection is drawn from "crates/util" to "crates/engine/build.rs"
    And the boundaries are viewed
    And the boundary "crates" is expanded
    Then a connection goes from "crates/util" to "crates/engine"
    And the plan proposes a connection from "crates/util" to "crates/engine"
    When every boundary is opened
    Then the boundaries include "crates/engine/build.rs"
    And a connection goes from "crates/util" to "crates/engine/build.rs"
    And the plan proposes a connection from "crates/util" to "crates/engine/build.rs"
    And the saved plan equals the working plan
