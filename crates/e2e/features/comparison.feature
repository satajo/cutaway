Feature: Comparing two versions

  A comparison holds two versions of a repository together and reads what
  changed between them. The picture draws the tree of both versions at once:
  a box only the newer version holds reads as added, a box only the older
  version holds stands in the picture and reads as removed, and a box that
  stands in both reads as modified when its contents changed. A file changed
  when its contents changed. A box the change never touches reads as nothing
  at all.

  Every reading sits at the nearest box the picture draws. A closed directory
  reads as modified when something inside it changed; an open directory whose
  changed contents are drawn does not, because the contents say it.

  An element is identified by its path, so what a file says changes the
  identity of nothing, a file that moved reads as one removal and one
  addition, and folding, being a matter of presentation, never reads as a
  change.

  A connection reads from the dependencies behind it: it arrives when they
  all arrive, it goes when they all go, and it changes while it stands and
  the mix behind it shifts.

  The plan plays no part: a comparison reads what the project did.

  Scenario: Two identical versions read as no change at all
    Given in version "before" a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And in version "before" a Rust package "engine" at "crates/engine"
    And in version "after" a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And in version "after" a Rust package "engine" at "crates/engine"
    When the change from version "before" to version "after" is viewed
    And every boundary is opened
    Then the boundary "." reads as unchanged
    And the boundary "crates" reads as unchanged
    And the boundary "crates/app" reads as unchanged
    And the boundary "crates/app/Cargo.toml" reads as unchanged
    And the boundary "crates/engine" reads as unchanged
    And the connection from "crates/app/Cargo.toml" to "crates/engine" reads as "unchanged"

  Scenario: A directory only the newer version holds reads as added
    Given in version "before" a Go module "example.com/app" at "app"
    And in version "after" a Go module "example.com/app" at "app"
    And in version "after" a Go module "example.com/engine" at "engine"
    When the change from version "before" to version "after" is viewed
    Then the boundaries are "., app, engine"
    And the boundary "engine" reads as "added"
    And the boundary "app" reads as unchanged

  Scenario: A directory only the older version holds stands in the picture and reads as removed
    Given in version "before" a Go module "example.com/app" at "app"
    And in version "before" a Go module "example.com/engine" at "engine"
    And in version "after" a Go module "example.com/app" at "app"
    When the change from version "before" to version "after" is viewed
    Then the boundaries are "., app, engine"
    And the boundary "engine" reads as "removed"
    And the boundary "app" reads as unchanged

  Scenario: A closed directory hiding a changed file reads as modified
    Given in version "before" a Rust package "engine" at "crates/engine"
    And in version "before" a source file "crates/engine/src/physics.rs" containing:
      """
      pub fn step() {
          apply(1);
      }
      """
    And in version "after" a Rust package "engine" at "crates/engine"
    And in version "after" a source file "crates/engine/src/physics.rs" containing:
      """
      pub fn step() {
          apply(2);
      }
      """
    When the change from version "before" to version "after" is viewed
    Then the boundaries are "., crates/engine"
    And the boundary "crates/engine" reads as "modified"

  Scenario: A file whose contents changed reads as modified while the open directories above it do not
    Given in version "before" a Rust package "engine" at "crates/engine"
    And in version "before" a source file "crates/engine/src/physics.rs" containing:
      """
      pub fn step() {
          apply(1);
      }
      """
    And in version "after" a Rust package "engine" at "crates/engine"
    And in version "after" a source file "crates/engine/src/physics.rs" containing:
      """
      pub fn step() {
          apply(2);
      }
      """
    When the change from version "before" to version "after" is viewed
    And the boundary "crates/engine" is expanded
    Then the boundary "crates/engine/src" reads as "modified"
    And the boundary "crates/engine" reads as unchanged
    When the boundary "crates/engine/src" is expanded
    Then the boundary "crates/engine/src/physics.rs" reads as "modified"
    And the boundary "crates/engine/src" reads as unchanged
    And the boundary "crates/engine/Cargo.toml" reads as unchanged
    When the boundary "crates/engine/src/physics.rs" is expanded
    Then the boundary "step in crates/engine/src/physics.rs" reads as unchanged
    And the boundary "crates/engine/src/physics.rs" reads as "modified"

  Scenario: A file that moved reads as one removal and one addition
    Given in version "before" an npm package "@acme/app" at "."
    And in version "before" a source file "src/util.ts" containing:
      """
      export function format() {}
      """
    And in version "after" an npm package "@acme/app" at "."
    And in version "after" a source file "src/helpers/util.ts" containing:
      """
      export function format() {}
      """
    When the change from version "before" to version "after" is viewed
    And every boundary is opened
    Then the boundary "src/util.ts" reads as "removed"
    And the boundary "src/helpers" reads as "added"
    And the boundary "src/helpers/util.ts" reads as "added"
    And the boundary "src" reads as unchanged

  Scenario: A file that was renamed reads as one removal and one addition
    Given in version "before" a Go module "example.com/app" at "."
    And in version "before" a source file "server.go" containing:
      """
      package app

      func Serve() {}
      """
    And in version "after" a Go module "example.com/app" at "."
    And in version "after" a source file "http.go" containing:
      """
      package app

      func Serve() {}
      """
    When the change from version "before" to version "after" is viewed
    Then the boundaries are "., go.mod, http.go, server.go"
    And the boundary "server.go" reads as "removed"
    And the boundary "http.go" reads as "added"
    And the boundary "go.mod" reads as unchanged
    And the boundary "." reads as unchanged

  Scenario: A package renamed in its manifest reads as the manifest modified and nothing else
    Given in version "before" an npm package "@acme/core" at "packages/core"
    And in version "before" a source file "packages/core/src/index.ts" containing:
      """
      export function start() {}
      """
    And in version "after" an npm package "@acme/kernel" at "packages/core"
    And in version "after" a source file "packages/core/src/index.ts" containing:
      """
      export function start() {}
      """
    When the change from version "before" to version "after" is viewed
    And every boundary is opened
    Then the boundaries are "., packages/core, packages/core/package.json, packages/core/src, packages/core/src/index.ts, start in packages/core/src/index.ts"
    And the boundary "packages/core/package.json" reads as "modified"
    And the boundary "packages/core" reads as unchanged
    And the boundary "packages/core/src" reads as unchanged
    And the boundary "packages/core/src/index.ts" reads as unchanged
    And the boundary "packages/core" carries the marks "npm package @acme/kernel"

  Scenario: A manifest whose contents change reads as modified while the mark it gives stands
    Given in version "before" a source file "crates/engine/Cargo.toml" containing:
      """
      [package]
      name = "engine"
      version = "0.1.0"
      """
    And in version "after" a source file "crates/engine/Cargo.toml" containing:
      """
      [package]
      name = "engine"
      version = "0.2.0"
      """
    When the change from version "before" to version "after" is viewed
    And every boundary is opened
    Then the boundary "crates/engine/Cargo.toml" reads as "modified"
    And the boundary "crates/engine" reads as unchanged
    And the boundary "crates/engine" carries the marks "rust crate engine"

  Scenario: A directory folded in one version and not in the other reads as neither added nor removed
    Given in version "before" a source file "lib/core/parse.ts" containing:
      """
      export function parse() {}
      """
    And in version "after" a source file "lib/core/parse.ts" containing:
      """
      export function parse() {}
      """
    And in version "after" a source file "lib/extra.ts" containing:
      """
      export function extra() {}
      """
    When the change from version "before" to version "after" is viewed
    Then the boundaries are "., lib"
    And the boundary "lib" reads as "modified"
    When the boundary "lib" is expanded
    Then the boundaries are "., lib, lib/core, lib/extra.ts"
    And the boundary "lib/core" reads as unchanged
    And the boundary "lib/extra.ts" reads as "added"
    And the boundary "lib" reads as unchanged

  Scenario: A directory that folds as its sibling leaves reads as neither added nor removed
    Given in version "before" a source file "lib/core/parse.ts" containing:
      """
      export function parse() {}
      """
    And in version "before" a source file "lib/extra/extra.ts" containing:
      """
      export function extra() {}
      """
    And in version "after" a source file "lib/core/parse.ts" containing:
      """
      export function parse() {}
      """
    When the change from version "before" to version "after" is viewed
    And every boundary is opened
    Then the boundary "lib/core" reads as unchanged
    And the boundary "lib/core/parse.ts" reads as unchanged
    And the boundary "lib/extra" reads as "removed"
    And the boundary "lib" reads as unchanged

  Scenario: A chain of directories arriving whole reads as one added box
    Given in version "before" a source file "tools/README.md" containing:
      """
      Tools.
      """
    And in version "after" a source file "tools/README.md" containing:
      """
      Tools.
      """
    And in version "after" a source file "tools/gen/cmd/main.go" containing:
      """
      package main

      func main() {}
      """
    When the change from version "before" to version "after" is viewed
    And the boundary "tools" is expanded
    Then the boundaries are "., tools, tools/README.md, tools/gen/cmd"
    And the boundary "tools/gen" is drawn as "gen/cmd"
    And the boundary "tools/gen/cmd" reads as "added"
    And the boundary "tools" reads as unchanged
    And the boundary "tools/README.md" reads as unchanged

  Scenario: A dependency the newer version declares reads as an added connection
    Given in version "before" a Rust package "app" at "crates/app"
    And in version "before" a Rust package "engine" at "crates/engine"
    And in version "after" a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And in version "after" a Rust package "engine" at "crates/engine"
    When the change from version "before" to version "after" is viewed
    And the boundary "crates" is expanded
    Then the connection from "crates/app" to "crates/engine" reads as "added"

  Scenario: A dependency the newer version drops reads as a removed connection
    Given in version "before" a Go module "example.com/app" at "app" depending on "example.com/engine"
    And in version "before" a Go module "example.com/engine" at "engine"
    And in version "after" a Go module "example.com/app" at "app"
    And in version "after" a Go module "example.com/engine" at "engine"
    When the change from version "before" to version "after" is viewed
    Then the connection from "app" to "engine" reads as "removed"

  Scenario: A connection whose imports are replaced while it stands reads as changed
    Given in version "before" an npm package "@acme/app" at "app" depending on "@acme/core"
    And in version "before" a source file "app/main.ts" containing:
      """
      import { parse } from "@acme/core";
      """
    And in version "before" an npm package "@acme/core" at "core"
    And in version "before" a source file "core/index.ts" containing:
      """
      export function parse() {}
      export function render() {}
      """
    And in version "after" an npm package "@acme/app" at "app"
    And in version "after" a source file "app/main.ts" containing:
      """
      import { render } from "@acme/core";
      """
    And in version "after" an npm package "@acme/core" at "core"
    And in version "after" a source file "core/index.ts" containing:
      """
      export function parse() {}
      export function render() {}
      """
    When the change from version "before" to version "after" is viewed
    Then the connection from "app" to "core" reads as "changed"

  Scenario: A declared dependency arriving beside an existing import reads as a changed connection
    Given in version "before" a Rust package "app" at "crates/app"
    And in version "before" a source file "crates/app/src/lib.rs" containing:
      """
      use engine::Engine;
      """
    And in version "before" a Rust package "engine" at "crates/engine"
    And in version "before" a source file "crates/engine/src/lib.rs" containing:
      """
      pub struct Engine;
      """
    And in version "after" a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And in version "after" a source file "crates/app/src/lib.rs" containing:
      """
      use engine::Engine;
      """
    And in version "after" a Rust package "engine" at "crates/engine"
    And in version "after" a source file "crates/engine/src/lib.rs" containing:
      """
      pub struct Engine;
      """
    When the change from version "before" to version "after" is viewed
    And the boundary "crates" is expanded
    Then the connection from "crates/app" to "crates/engine" reads as "changed"
    And the connection from "crates/app" to "crates/engine" carries "declared, import" dependencies

  Scenario: A comparison starts from a whole picture whatever the explored picture was focused on
    Given a Rust package "engine" at "crates/engine"
    And a Rust package "store" at "crates/store"
    And in version "before" a Rust package "engine" at "crates/engine"
    And in version "after" a Rust package "engine" at "crates/engine"
    And in version "after" a Go module "example.com/tools" at "tools"
    When the project is inspected
    And the boundaries are viewed
    And the boundary "crates" is expanded
    And the picture is focused on "crates/store"
    And the change from version "before" to version "after" is viewed
    Then the boundaries are "., crates/engine, tools"
    And the boundary "tools" reads as "added"

  Scenario: The plan plays no part in the comparison
    Given a Rust package "engine" at "crates/engine"
    And a Rust package "store" at "crates/store"
    And in version "before" a Rust package "engine" at "crates/engine"
    And in version "before" a Rust package "store" at "crates/store"
    And in version "after" a Rust package "engine" at "crates/engine"
    And in version "after" a Rust package "store" at "crates/store"
    When the project is inspected
    And the boundaries are viewed
    And the boundary "crates" is expanded
    And the removal of "crates/engine" is planned
    And a "directory" named "transport" is planned inside "crates"
    And the change from version "before" to version "after" is viewed
    And every boundary is opened
    Then the boundaries include "crates/engine"
    And the boundary "crates/engine" reads as unchanged
    And the boundary "crates" reads as unchanged
    And the boundaries do not include "crates/transport"
