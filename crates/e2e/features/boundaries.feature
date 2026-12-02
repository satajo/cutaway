Feature: Boxes open one layer at a time and arrows attach to the nearest drawn box

  The picture starts as one open root box named after the repository, its
  first layer closed. Opening a box reveals exactly one layer of what it
  holds: a directory its directories and files, a file the declarations
  written in it, a type its methods. Closing a box keeps the openings made
  inside it, so opening it again shows them as they were.

  An arrow attaches to the nearest drawn box. The dependencies between the
  contents of two closed boxes show as one arrow between them, whatever
  their kinds, and opening an end moves the arrow onto the boxes the
  opening reveals. What passes between a box and its own contents stays inside it. A
  plan marks up the concrete dependencies behind an arrow, so what it says
  holds at every opening.

  Scenario: The picture starts as the open root box showing the first layer closed
    Given a Go module "example.com/shop" at "."
    And a source file "README.md" containing:
      """
      About the shop.
      """
    And a source file "cart/cart.go" containing:
      """
      package cart

      func Add() {}
      """
    And a source file "billing/billing.go" containing:
      """
      package billing

      func Charge() {}
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundaries are "., README.md, billing, cart, go.mod"
    And the boundary "." is drawn as "fixture"
    And the boundary "." contains "cart"
    And the boundary "." contains "README.md"

  Scenario: Opening a directory reveals exactly one layer of it
    Given a Rust package "engine" at "."
    And a source file "src/lib.rs" containing:
      """
      pub mod physics;
      """
    And a source file "src/physics/collision.rs" containing:
      """
      pub struct Contact;
      """
    And a source file "src/physics/gravity.rs" containing:
      """
      pub fn pull() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "src" is expanded
    Then the boundary "src" contains "src/lib.rs"
    And the boundary "src" contains "src/physics"
    And the boundaries do not include "src/physics/collision.rs"
    When the boundary "src/physics" is expanded
    Then the boundary "src/physics" contains "src/physics/collision.rs"
    And the boundaries do not include "Contact in src/physics/collision.rs"

  Scenario: A file opens to show the declarations written in it
    Given a Rust package "engine" at "."
    And a source file "src/lib.rs" containing:
      """
      pub struct Body;

      pub fn step() {}

      fn helper() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "src" is expanded
    Then the boundaries include "src/lib.rs"
    And the boundaries do not include "step in src/lib.rs"
    When the boundary "src/lib.rs" is expanded
    Then the boundary "src/lib.rs" contains "Body in src/lib.rs"
    And the boundary "src/lib.rs" contains "step in src/lib.rs"
    And the boundaries do not include "helper in src/lib.rs"

  Scenario: A type opens to show its methods
    Given a source file "src/widgets.ts" containing:
      """
      export class Panel {
        render() {}
      }
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "src" is expanded
    And the boundary "src/widgets.ts" is expanded
    Then the boundary "src/widgets.ts" contains "Panel in src/widgets.ts"
    And the boundaries do not include "Panel.render in src/widgets.ts"
    When the boundary "Panel in src/widgets.ts" is expanded
    Then the boundary "Panel in src/widgets.ts" contains "Panel.render in src/widgets.ts"

  Scenario: An open method draws the arrow it writes
    Given a Rust package "app" at "."
    And a source file "src/lib.rs" containing:
      """
      pub mod config;
      pub mod store;
      """
    And a source file "src/config.rs" containing:
      """
      pub struct Config;

      impl Config {
          pub fn load() {
              crate::store::read();
          }
      }
      """
    And a source file "src/store.rs" containing:
      """
      pub fn read() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "Config in src/config.rs" contains "Config::load in src/config.rs"
    And a connection goes from "Config::load in src/config.rs" to "read in src/store.rs"
    When the boundary "Config in src/config.rs" is collapsed
    Then a connection goes from "Config in src/config.rs" to "read in src/store.rs"

  Scenario: Closing a box keeps the openings made inside it
    Given a Rust package "engine" at "."
    And a source file "src/lib.rs" containing:
      """
      pub mod physics;
      """
    And a source file "src/physics.rs" containing:
      """
      pub fn step() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "src" is expanded
    And the boundary "src/physics.rs" is expanded
    Then the boundaries include "step in src/physics.rs"
    When the boundary "src" is collapsed
    Then the boundaries do not include "src/physics.rs"
    And the boundaries do not include "step in src/physics.rs"
    When the boundary "src" is expanded
    Then the boundaries include "step in src/physics.rs"

  Scenario: Opening a box fully opens everything beneath it
    Given an npm package "@acme/engine" at "."
    And a source file "src/physics/collision.ts" containing:
      """
      export class Contact {}
      """
    And a source file "src/physics/gravity.ts" containing:
      """
      export function pull() {}
      """
    And a source file "src/index.ts" containing:
      """
      export function start() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "src" is opened fully
    Then the boundaries include "src/physics/collision.ts"
    And the boundaries include "Contact in src/physics/collision.ts"
    And the boundaries include "start in src/index.ts"

  Scenario: A box holding nothing cannot be expanded
    Given a Rust package "engine" at "."
    And a source file "src/lib.rs" containing:
      """
      pub fn run() {}
      """
    And a source file "README.md" containing:
      """
      About the engine.
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "README.md" cannot be expanded
    And the boundary "run in src/lib.rs" cannot be expanded

  Scenario: The dependencies between two closed directories show as one arrow between them
    Given a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And a source file "crates/app/src/lib.rs" containing:
      """
      use engine::run;
      """
    And a source file "crates/app/src/wiring.rs" containing:
      """
      use engine::Body;
      """
    And a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub fn run() {}

      pub struct Body;
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "crates" is expanded
    Then a connection goes from "crates/app" to "crates/engine"
    And the connection from "crates/app" to "crates/engine" carries "declared, import" dependencies

  Scenario: Opening one end of an arrow reattaches it to the boxes the opening reveals
    Given an npm package "@acme/shop" at "."
    And a source file "src/app/main.ts" containing:
      """
      import { run } from "../engine/run";
      """
    And a source file "src/app/view.ts" containing:
      """
      import { Body } from "../engine/body";
      """
    And a source file "src/engine/run.ts" containing:
      """
      export function run() {}
      """
    And a source file "src/engine/body.ts" containing:
      """
      export class Body {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "src" is expanded
    Then a connection goes from "src/app" to "src/engine"
    When the boundary "src/app" is expanded
    Then a connection goes from "src/app/main.ts" to "src/engine"
    And a connection goes from "src/app/view.ts" to "src/engine"
    And no connection goes from "src/app" to "src/engine"
    And the boundaries do not include "src/engine/run.ts"
    When the boundary "src/engine" is opened fully
    Then a connection goes from "src/app/main.ts" to "run in src/engine/run.ts"
    And a connection goes from "src/app/view.ts" to "Body in src/engine/body.ts"

  Scenario: An arrow to a whole directory stays on its box as the box opens and closes
    Given a Go module "example.com/shop" at "."
    And a source file "cart/cart.go" containing:
      """
      package cart

      import _ "example.com/shop/billing"
      """
    And a source file "billing/billing.go" containing:
      """
      package billing

      func Charge() {}
      """
    And a source file "billing/tax.go" containing:
      """
      package billing

      func Levy() {}
      """
    When the project is inspected
    And the boundaries are viewed
    Then a connection goes from "cart" to "billing"
    When the boundary "billing" is opened fully
    Then the boundaries include "Charge in billing/billing.go"
    And a connection goes from "cart" to "billing"
    When the boundary "billing" is collapsed
    Then a connection goes from "cart" to "billing"

  Scenario: A file using a declaration of a sibling file draws nothing while their directory is closed
    Given an npm package "@acme/engine" at "."
    And a source file "src/engine/run.ts" containing:
      """
      import { Body } from "./body";

      export function run(body: Body) {}
      """
    And a source file "src/engine/body.ts" containing:
      """
      export class Body {}
      """
    And a source file "src/index.ts" containing:
      """
      export function start() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "src" is expanded
    Then the boundaries include "src/engine"
    And no connection goes from "src/engine" to "src/engine"
    When the boundary "src/engine" is expanded
    Then a connection goes from "src/engine/run.ts" to "src/engine/body.ts"

  Scenario: A function using a type of its own file draws nothing while the file is closed
    Given a Rust package "engine" at "."
    And a source file "src/lib.rs" containing:
      """
      pub struct Body;

      pub fn step(body: Body) {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "src" is expanded
    Then the boundaries include "src/lib.rs"
    And no connection goes from "src/lib.rs" to "src/lib.rs"
    When the boundary "src/lib.rs" is expanded
    Then a connection goes from "step in src/lib.rs" to "Body in src/lib.rs"

  Scenario: A file importing the package it lies inside runs to the frame while that is open
    Given a Go module "example.com/shop" at "shop"
    And a source file "shop/shop.go" containing:
      """
      package shop

      func Open() {}
      """
    And a source file "shop/cart/cart.go" containing:
      """
      package cart

      import _ "example.com/shop"
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "shop" is expanded
    Then a connection goes from "shop/cart" to "shop"
    When the boundary "shop" is collapsed
    Then no connection goes from "shop" to "shop"

  Scenario: Severing an arrow marks every dependency behind it, at every opening
    Given an npm package "@acme/shop" at "."
    And a source file "src/app/main.ts" containing:
      """
      import { run } from "../engine/run";
      import { log } from "../util/log";
      """
    And a source file "src/app/view.ts" containing:
      """
      import { Body } from "../engine/body";
      """
    And a source file "src/engine/run.ts" containing:
      """
      export function run() {}
      """
    And a source file "src/engine/body.ts" containing:
      """
      export class Body {}
      """
    And a source file "src/util/log.ts" containing:
      """
      export function log() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "src" is expanded
    And the connection from "src/app" to "src/engine" is severed
    Then the plan marks the connection from "src/app" to "src/engine" for removal
    And the plan leaves the connection from "src/app" to "src/util" alone
    And the saved plan equals the working plan
    When every boundary is opened
    Then the plan marks the connection from "src/app/main.ts" to "run in src/engine/run.ts" for removal
    And the plan marks the connection from "src/app/view.ts" to "Body in src/engine/body.ts" for removal
    And the plan leaves the connection from "src/app/main.ts" to "log in src/util/log.ts" alone

  Scenario: A drawn connection stands in the picture and the plan
    Given a Go module "example.com/shop" at "."
    And a source file "cart/cart.go" containing:
      """
      package cart

      func Add() {}
      """
    And a source file "billing/billing.go" containing:
      """
      package billing

      func Charge() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And a connection is drawn from "cart" to "billing"
    Then a connection goes from "cart" to "billing"
    And the plan proposes a connection from "cart" to "billing"
    And the saved plan equals the working plan
    When every boundary is opened
    Then a connection goes from "cart" to "billing"

  Scenario: A note on an arrow lands on every dependency behind it
    Given a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And a source file "crates/app/src/lib.rs" containing:
      """
      use engine::run;
      """
    And a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub fn run() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "crates" is expanded
    And the connection from "crates/app" to "crates/engine" is annotated with "the app drives the engine"
    Then the connection from "crates/app" to "crates/engine" carries the note "the app drives the engine"
    And the saved plan equals the working plan
    When every boundary is opened
    Then the connection from "crates/app/src/lib.rs" to "run in crates/engine/src/lib.rs" carries the note "the app drives the engine"
    And the connection from "crates/app/Cargo.toml" to "crates/engine" carries the note "the app drives the engine"
