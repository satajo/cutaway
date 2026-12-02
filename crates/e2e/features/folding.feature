Feature: A chain of single directories folds into one box

  A directory whose only content is one directory folds with it into a
  single box named by every segment of the chain, so a reader sees one box
  where the tree holds a corridor. A directory never folds into a file, and
  the root box never folds. The folded box stands for every directory in
  it: naming any of them names the box, and acting on the box addresses the
  deepest directory, whose contents the box holds.

  Scenario: A directory holding only one directory folds with it into one box
    Given a Rust package "app" at "crates/app"
    And a source file "crates/app/src/lib.rs" containing:
      """
      pub fn run() {}
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundaries are "., crates/app"
    And the boundary "crates/app" is drawn as "crates/app"
    And the boundary "crates/app" carries the marks "rust crate app"

  Scenario: A chain of three directories folds into one box
    Given a Go module "example.com/billing" at "services/billing/api"
    And a source file "services/billing/api/api.go" containing:
      """
      package api

      func Serve() {}
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundaries are "., services/billing/api"
    And the boundary "services/billing/api" is drawn as "services/billing/api"

  Scenario: A directory holding a single file is a box containing that file
    Given a source file "docs/guide.md" containing:
      """
      How to use it.
      """
    And a source file "README.md" containing:
      """
      About the project.
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundaries are "., README.md, docs"
    And the boundary "docs" is drawn as "docs"
    When the boundary "docs" is expanded
    Then the boundary "docs" contains "docs/guide.md"
    And the boundary "docs/guide.md" is drawn as "guide.md"

  Scenario: A chain ending in a directory of a single file folds down to that directory
    Given a source file "docs/en/guide.md" containing:
      """
      How to use it.
      """
    And a source file "README.md" containing:
      """
      About the project.
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundaries are "., README.md, docs/en"
    And the boundary "docs/en" is drawn as "docs/en"
    When the boundary "docs/en" is expanded
    Then the boundary "docs/en" contains "docs/en/guide.md"

  Scenario: The root box never folds into the one directory it holds
    Given a source file "src/main.ts" containing:
      """
      export function start() {}
      """
    And a source file "src/config.ts" containing:
      """
      export class Config {}
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundaries are "., src"
    And the boundary "." is drawn as "fixture"
    And the boundary "." contains "src"
    And the boundary "src" is drawn as "src"

  Scenario: A chain below the root folds while the root stays a box of its own
    Given a source file "src/app/main.ts" containing:
      """
      export function start() {}
      """
    And a source file "src/app/config.ts" containing:
      """
      export class Config {}
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundaries are "., src/app"
    And the boundary "." is drawn as "fixture"
    And the boundary "." contains "src/app"
    And the boundary "src/app" is drawn as "src/app"

  Scenario: Naming any directory of a chain names its folded box
    Given a Go module "example.com/billing" at "services/billing/api"
    And a source file "services/billing/api/api.go" containing:
      """
      package api

      func Serve() {}
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundary "services" is drawn as "services/billing/api"
    And the boundary "services/billing" is drawn as "services/billing/api"
    And the boundary "services/billing/api" is drawn as "services/billing/api"

  Scenario: Opening a folded box shows the contents of its deepest directory
    Given a Rust package "app" at "crates/app"
    And a source file "crates/app/src/lib.rs" containing:
      """
      pub fn run() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "crates" is expanded
    Then the boundary "crates/app" contains "crates/app/Cargo.toml"
    And the boundary "crates/app" contains "crates/app/src"

  Scenario: An arrow ending at a directory of a chain attaches to the folded box
    Given a Go module "example.com/shop" at "."
    And a source file "cart/cart.go" containing:
      """
      package cart

      import _ "example.com/shop/billing/v2"
      """
    And a source file "billing/v2/invoice.go" containing:
      """
      package v2

      func Issue() {}
      """
    And a source file "billing/v2/tax.go" containing:
      """
      package v2

      func Levy() {}
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundary "billing" is drawn as "billing/v2"
    And a connection goes from "cart" to "billing/v2"

  Scenario: A directory beside the inner directory unfolds the chain
    Given a Rust package "app" at "crates/app"
    And a Rust package "engine" at "crates/engine"
    When the project is inspected
    And the boundaries are viewed
    Then the boundaries are "., crates"
    And the boundary "crates" is drawn as "crates"
    When the boundary "crates" is expanded
    Then the boundary "crates" contains "crates/app"
    And the boundary "crates" contains "crates/engine"

  Scenario: A file beside the inner directory unfolds the chain
    Given a Rust package "app" at "crates/app"
    And a source file "crates/README.md" containing:
      """
      The crates of the workspace.
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundaries are "., crates"
    When the boundary "crates" is expanded
    Then the boundary "crates" contains "crates/app"
    And the boundary "crates" contains "crates/README.md"
    And the boundary "crates/app" is drawn as "app"

  Scenario: A file planned inside a folded box lands in its deepest directory
    Given a Rust package "app" at "crates/app"
    When the project is inspected
    And the boundaries are viewed
    And a "file" named "NOTES.md" is planned inside "crates"
    Then the boundary "crates" is drawn as "crates/app"
    And the saved plan equals the working plan
    When the boundary "crates/app" is expanded
    Then the boundary "crates/app" contains "crates/app/NOTES.md"
    And the plan proposes an element "crates/app/NOTES.md"

  Scenario: Planning on a folded box named by an upper directory lands on its deepest directory
    Given a Rust package "app" at "crates/app"
    And a Go module "example.com/billing" at "services/billing/api"
    And a source file "docs/en/guide.md" containing:
      """
      How to use it.
      """
    When the project is inspected
    And the boundaries are viewed
    And the removal of "crates" is planned
    And the element "services" is annotated with "billing moves out"
    And the rename of "docs" to "manual" is planned
    Then the plan marks "crates/app" for removal
    And the element "services/billing/api" carries the note "billing moves out"
    And the plan modifies "docs/en" by "rename to manual"
    And the saved plan equals the working plan

  Scenario: Closing boxes and switching results off leave a folded box its name
    Given a Rust package "app" at "crates/app"
    And a source file "crates/app/src/lib.rs" containing:
      """
      pub mod config;
      """
    And a source file "crates/app/src/config.rs" containing:
      """
      pub struct Config;
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "crates/app" is drawn as "crates/app"
    When the boundary "crates/app/src" is collapsed
    And the boundary "crates/app" is collapsed
    Then the boundary "crates/app" is drawn as "crates/app"
    When the analyzer "Rust" is switched off
    Then the boundary "crates/app" is drawn as "crates/app"
    When the boundary "crates/app" is expanded
    Then the boundary "crates/app" is drawn as "crates/app"
