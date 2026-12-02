Feature: Focusing the picture on one box

  A picture of the whole repository puts everything in front of the reader
  at once. Focusing scopes the picture to one box: that box is the whole
  picture, and the boxes it depends on and those that depend on it stand at
  its border as single closed boxes, each the largest box that holds the
  partner without holding the focused box. Everything else leaves the
  picture, the boxes around the focused one included. What passes between
  two partners is about neither of them and leaves with the rest. Looking
  inside a partner means focusing on it.

  Scenario: A focused box stands with its dependency partners alone
    Given a Rust package "app" at "crates/app"
    And a source file "crates/app/src/lib.rs" containing:
      """
      use engine::run;
      """
    And a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      use store::put;

      pub fn run() {}
      """
    And a Rust package "store" at "crates/store"
    And a source file "crates/store/src/lib.rs" containing:
      """
      pub fn put() {}
      """
    And a Rust package "other" at "crates/other"
    And a source file "crates/other/src/lib.rs" containing:
      """
      use store::put;
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "crates" is expanded
    Then the boundaries are "., crates, crates/app, crates/engine, crates/other, crates/store"
    When the picture is focused on "crates/engine"
    Then the boundaries are "crates/app, crates/engine, crates/store"
    And a connection goes from "crates/app" to "crates/engine"
    And a connection goes from "crates/engine" to "crates/store"

  Scenario: A partner stands as the largest box that holds it without holding the focused box
    Given an npm package "@acme/app" at "packages/app"
    And a source file "packages/app/src/index.ts" containing:
      """
      import { run } from "../../engine/src/run";
      """
    And an npm package "@acme/engine" at "packages/engine"
    And a source file "packages/engine/src/run.ts" containing:
      """
      export function run() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    And the picture is focused on "packages/app/src/index.ts"
    Then the boundaries are "packages/app/src/index.ts, packages/engine"
    And a connection goes from "packages/app/src/index.ts" to "packages/engine"

  Scenario: Dependencies between two partners leave a focused picture
    Given an npm package "@acme/app" at "packages/app"
    And a source file "packages/app/index.ts" containing:
      """
      import { run } from "../engine/index";
      import { put } from "../store/index";
      """
    And an npm package "@acme/engine" at "packages/engine"
    And a source file "packages/engine/index.ts" containing:
      """
      import { put } from "../store/index";

      export function run() {}
      """
    And an npm package "@acme/store" at "packages/store"
    And a source file "packages/store/index.ts" containing:
      """
      export function put() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "packages" is expanded
    Then a connection goes from "packages/engine" to "packages/store"
    When the picture is focused on "packages/app"
    Then the boundaries are "packages/app, packages/engine, packages/store"
    And a connection goes from "packages/app" to "packages/engine"
    And a connection goes from "packages/app" to "packages/store"
    And no connection goes from "packages/engine" to "packages/store"

  Scenario: A partner stands whole however it was opened
    Given a Rust package "app" at "crates/app"
    And a source file "crates/app/src/lib.rs" containing:
      """
      use engine::run;
      """
    And a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub mod physics;

      pub fn run() {}
      """
    And a source file "crates/engine/src/physics.rs" containing:
      """
      pub fn step() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "crates" is expanded
    And the boundary "crates/engine" is opened fully
    Then the boundaries include "crates/engine/src/physics.rs"
    When the picture is focused on "crates/app"
    Then the boundaries include "crates/engine"
    And the boundaries do not include "crates/engine/src"
    And the boundaries do not include "crates/engine/src/physics.rs"
    And the boundary "crates/engine" cannot be expanded

  Scenario: Focusing on a partner moves the picture to it
    Given a Go module "example.com/app" at "app"
    And a source file "app/main.go" containing:
      """
      package main

      import "example.com/engine"

      func main() { engine.Run() }
      """
    And a Go module "example.com/engine" at "engine"
    And a source file "engine/engine.go" containing:
      """
      package engine

      import "example.com/store"

      func Run() { store.Put() }
      """
    And a Go module "example.com/store" at "store"
    And a source file "store/store.go" containing:
      """
      package store

      func Put() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the picture is focused on "app"
    Then the boundaries are "app, engine"
    When the picture is focused on "engine"
    Then the boundaries are "app, engine, store"
    And a connection goes from "app" to "engine"
    And a connection goes from "engine" to "store"

  Scenario: Focusing on any directory of a folded chain focuses the folded box
    Given a Go module "example.com/api" at "services/api"
    And a source file "services/api/api.go" containing:
      """
      package api

      import "example.com/util"

      func Serve() { util.Help() }
      """
    And a Go module "example.com/util" at "lib/util"
    And a source file "lib/util/util.go" containing:
      """
      package util

      func Help() {}
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundaries are "., lib/util, services/api"
    When the picture is focused on "services"
    Then the boundaries are "lib/util, services/api"
    And the boundary "services/api" is drawn as "services/api"
    And a connection goes from "services/api" to "lib/util"

  Scenario: The focus stands through a fresh viewing of the picture
    Given a Rust package "app" at "crates/app"
    And a source file "crates/app/src/lib.rs" containing:
      """
      mod wiring;
      """
    And a source file "crates/app/src/wiring.rs" containing:
      """
      use engine::run;
      """
    And a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub mod physics;

      pub fn run() {}
      """
    And a source file "crates/engine/src/physics.rs" containing:
      """
      pub fn step() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "crates" is expanded
    And the picture is focused on "crates/app"
    Then the boundaries are "crates/app, crates/engine"
    When the boundaries are viewed
    Then the boundaries are "crates/app, crates/engine"
    When every boundary is opened
    Then the boundaries include "crates/app/src/wiring.rs"
    And the boundaries do not include "crates/engine/src"
    And a connection goes from "crates/app/src/wiring.rs" to "crates/engine"

  Scenario: Showing the whole picture again restores everything around the focus
    Given an npm package "@acme/app" at "packages/app"
    And a source file "packages/app/index.ts" containing:
      """
      import { run } from "../engine/index";
      """
    And an npm package "@acme/engine" at "packages/engine"
    And a source file "packages/engine/index.ts" containing:
      """
      export function run() {}
      """
    And an npm package "@acme/other" at "packages/other"
    When the project is inspected
    And the boundaries are viewed
    And the boundary "packages" is expanded
    And the picture is focused on "packages/app"
    Then the boundaries do not include "packages/other"
    When the whole picture is shown again
    Then the boundaries are "., packages, packages/app, packages/engine, packages/other"

  Scenario: A dependency onto the focused directory runs from the inner box to the focused frame
    Given a Go module "example.com/engine" at "engine"
    And a source file "engine/engine.go" containing:
      """
      package engine

      func Start() {}
      """
    And a source file "engine/cmd/main.go" containing:
      """
      package main

      import _ "example.com/engine"

      func main() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the picture is focused on "engine"
    And the boundary "engine" is expanded
    Then the boundaries are "engine, engine/cmd, engine/engine.go, engine/go.mod"
    And a connection goes from "engine/cmd" to "engine"

  Scenario: A dependency onto a directory around the focus draws nothing
    Given a Go module "example.com/engine" at "engine"
    And a source file "engine/engine.go" containing:
      """
      package engine

      func Start() {}
      """
    And a source file "engine/cmd/main.go" containing:
      """
      package main

      import _ "example.com/engine"

      func main() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "engine" is expanded
    Then a connection goes from "engine/cmd" to "engine"
    When the picture is focused on "engine/cmd"
    Then the boundaries are "engine/cmd"
    And no connection goes from "engine/cmd" to "engine"
