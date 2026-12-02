Feature: The directory tree is the one structure

  Every directory and every file of a repository is a box, named as it is
  named on disk and nested as it is nested on disk, inside one root box
  named after the repository. What the analyzers read only adds to that
  tree: a manifest marks its directory as a package and makes no box of its
  own, and nothing a file says changes where anything stands or what it is
  called.

  Scenario: Every directory and file of a tree stands as a box under its name on disk
    Given a source file "README.md" containing:
      """
      About the project.
      """
    And a source file "docs/guide.md" containing:
      """
      How to use it.
      """
    And a source file "docs/images/overview.svg" containing:
      """
      <svg/>
      """
    And a source file "notes.txt" containing:
      """
      Remember this.
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundaries are "., README.md, docs, docs/guide.md, docs/images, docs/images/overview.svg, notes.txt"
    And the boundary "." contains "docs"
    And the boundary "docs" contains "docs/images"
    And the boundary "docs/images" contains "docs/images/overview.svg"
    And the boundary "docs" is drawn as "docs"
    And the boundary "docs/images" is drawn as "images"
    And the boundary "docs/images/overview.svg" is drawn as "overview.svg"

  Scenario: A file and a directory of one stem are two boxes
    Given a Rust package "engine" at "."
    And a source file "src/lib.rs" containing:
      """
      pub mod physics;
      """
    And a source file "src/physics.rs" containing:
      """
      pub mod collision;
      """
    And a source file "src/physics/collision.rs" containing:
      """
      pub struct Contact;
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "src" contains "src/physics.rs"
    And the boundary "src" contains "src/physics"
    And the boundary "src/physics.rs" is drawn as "physics.rs"
    And the boundary "src/physics" is drawn as "physics"
    And the boundary "src/physics" contains "src/physics/collision.rs"
    And the boundary "src/physics/collision.rs" contains "Contact in src/physics/collision.rs"

  Scenario: A manifest at the root makes no box around the repository
    Given an npm package "@acme/app" at "."
    And a source file "src/index.ts" containing:
      """
      export function start() {}
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundaries are "., package.json, src"
    And the boundary "." is drawn as "fixture"
    And the boundary "." contains "package.json"
    And the boundary "." contains "src"
    And the boundary "." carries the marks "npm package @acme/app"

  Scenario: A package renamed in its manifest keeps every box under the same path
    Given in version "before" a Go module "example.com/engine" at "engine"
    And in version "before" a source file "engine/engine.go" containing:
      """
      package engine

      func Start() {}
      """
    And in version "before" a source file "README.md" containing:
      """
      About the project.
      """
    And in version "after" a Go module "example.com/motor" at "engine"
    And in version "after" a source file "engine/engine.go" containing:
      """
      package engine

      func Start() {}
      """
    And in version "after" a source file "README.md" containing:
      """
      About the project.
      """
    When the change from version "before" to version "after" is viewed
    And every boundary is opened
    Then the boundaries are "., README.md, engine, engine/engine.go, engine/go.mod, Start in engine/engine.go"
    And the boundary "engine/go.mod" reads as "modified"
    And the boundary "engine/engine.go" reads as unchanged
    And the boundary "Start in engine/engine.go" reads as unchanged
    And the boundary "README.md" reads as unchanged
    And the boundary "engine" reads as unchanged
    And the boundary "." reads as unchanged

  Scenario: Two packages of one name both stand where their manifests are
    Given a Rust package "util" at "first/util"
    And a source file "first/util/src/lib.rs" containing:
      """
      pub fn help() {}
      """
    And a Rust package "util" at "second/util"
    And a source file "second/util/src/lib.rs" containing:
      """
      pub fn help() {}
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundaries are "., first/util, second/util"
    And the boundary "first" is drawn as "first/util"
    And the boundary "first/util" carries the marks "rust crate util"
    And the boundary "second/util" carries the marks "rust crate util"

  Scenario: A declared dependency runs from the manifest to the directory of the package it names
    Given an npm package "@acme/app" at "packages/app" depending on "@acme/core"
    And an npm package "@acme/core" at "packages/core"
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "packages/app/package.json" to "packages/core"
    And the connection from "packages/app/package.json" to "packages/core" carries "declared" dependencies

  Scenario: An import runs from the file that writes it
    Given a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And a source file "crates/app/src/lib.rs" containing:
      """
      use engine::Engine;
      """
    And a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub struct Engine;
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "crates/app/src/lib.rs" to "Engine in crates/engine/src/lib.rs"
    And the connection from "crates/app/src/lib.rs" to "Engine in crates/engine/src/lib.rs" carries "import" dependencies
    And a connection goes from "crates/app/Cargo.toml" to "crates/engine"
