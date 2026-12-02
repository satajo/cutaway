Feature: Sources an analyzer cannot read whole

  An analyzer reads what it can and says where it could not. What it cannot
  make sense of thins its reading of that file; it never costs the file its
  box, the declarations standing around the break, or the rest of the tree
  its picture. The tree is whole whatever the analyzers make of it.

  Every such place is declared as a gap: the file, and what stood in the way.
  The declaration keeps the picture honest, so a reader is never shown a
  partial reading as a whole one - and in a comparison it says which version
  was read thin, because declarations missing from one version otherwise
  read as a change the project never made.

  Scenario: A file that is not UTF-8 still stands as a box and declares its gap
    Given a Rust package "engine" at "."
    And a source file "src/lib.rs" containing:
      """
      pub mod physics;
      pub struct Engine;
      """
    And a source file "src/physics.rs" that is not UTF-8
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundaries are "., Cargo.toml, src, src/lib.rs, src/physics.rs, Engine in src/lib.rs"
    And the boundary "src" contains "src/physics.rs"
    And the boundary "src/physics.rs" holds nothing
    And the reading declares a gap in "src/physics.rs"

  Scenario: Syntax the grammar cannot read declares a gap while the declarations around it stand
    Given an npm package "@acme/physics" at "."
    And a source file "src/force.ts" containing:
      """
      export class Force {}

      export function apply( {
      """
    And a source file "src/units.ts" containing:
      """
      export function newtons() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "src" contains "src/force.ts"
    And the boundary "src/force.ts" contains "Force in src/force.ts"
    And the boundary "src/units.ts" contains "newtons in src/units.ts"
    And the reading declares a gap in "src/force.ts"

  Scenario: A manifest that cannot be read declares a gap and marks nothing while its directory and files stand
    Given a Rust package "engine" at "crates/engine"
    And a source file "crates/store/Cargo.toml" containing:
      """
      [package
      name = "store"
      """
    And a source file "crates/store/src/lib.rs" containing:
      """
      pub struct Shelf;
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the reading declares a gap in "crates/store/Cargo.toml"
    And the boundary "crates" contains "crates/store"
    And the boundary "crates/store" contains "crates/store/Cargo.toml"
    And the boundary "crates/store/src" contains "crates/store/src/lib.rs"
    And the boundary "crates/store" carries no marks
    And the boundary "crates/engine" carries the marks "rust crate engine"

  Scenario: One unreadable part of a manifest declares a gap while the rest of the manifest is read
    Given a source file "packages/app/package.json" containing:
      """
      {"name": "@acme/app", "dependencies": {"@acme/core": "*", "@acme/util": 42}}
      """
    And an npm package "@acme/core" at "packages/core"
    And an npm package "@acme/util" at "packages/util"
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the reading declares a gap in "packages/app/package.json"
    And the boundary "packages/app" carries the marks "npm package @acme/app"
    And a connection goes from "packages/app/package.json" to "packages/core"
    And no connection goes from "packages/app/package.json" to "packages/util"

  Scenario: Two files defining one module both stand, each declares a gap, and an import of that module reaches neither
    Given a Rust package "engine" at "."
    And a source file "src/lib.rs" containing:
      """
      mod physics;
      mod world;
      """
    And a source file "src/physics.rs" containing:
      """
      pub struct Force;
      """
    And a source file "src/physics/mod.rs" containing:
      """
      pub struct Mass;
      """
    And a source file "src/world.rs" containing:
      """
      use crate::physics::Force;
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "src" contains "src/physics.rs"
    And the boundary "src/physics" contains "src/physics/mod.rs"
    And the boundary "src/physics.rs" contains "Force in src/physics.rs"
    And the boundary "src/physics/mod.rs" contains "Mass in src/physics/mod.rs"
    And the reading declares a gap in "src/physics.rs"
    And the reading declares a gap in "src/physics/mod.rs"
    And no connection goes from "src/world.rs" to "Force in src/physics.rs"
    And no connection goes from "src/world.rs" to "src/physics.rs"
    And no connection goes from "src/world.rs" to "src/physics/mod.rs"

  Scenario: A project the analyzers read whole declares no gap
    Given a Go module "example.com/engine" at "."
    And a source file "engine.go" containing:
      """
      package engine

      type Force struct{}
      """
    When the project is inspected
    Then the reading declares no gaps

  Scenario: Each version of a comparison declares its own gaps
    Given in version "before" a Rust package "engine" at "."
    And in version "before" a source file "src/lib.rs" containing:
      """
      pub struct Force;

      pub fn apply( {
      """
    And in version "after" a Rust package "engine" at "."
    And in version "after" a source file "src/lib.rs" containing:
      """
      pub struct Force;

      pub fn apply() {}
      """
    And in version "after" a source file "src/units.rs" that is not UTF-8
    When the change from version "before" to version "after" is viewed
    And every boundary is opened
    Then the reading of version "before" declares a gap in "src/lib.rs"
    And the reading of version "after" declares a gap in "src/units.rs"
    And the boundary "src/units.rs" reads as "added"
    And the boundary "src/lib.rs" reads as "modified"

  Scenario: A version read whole declares no gaps beside a version read thin
    Given in version "before" a Go module "example.com/engine" at "."
    And in version "before" a source file "engine.go" containing:
      """
      package engine

      func Start( {
      """
    And in version "after" a Go module "example.com/engine" at "."
    And in version "after" a source file "engine.go" containing:
      """
      package engine

      func Start() {}
      """
    When the change from version "before" to version "after" is viewed
    Then the reading of version "before" declares a gap in "engine.go"
    And the reading of version "after" declares no gaps
